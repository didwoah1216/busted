pub mod prompt;

use std::collections::HashMap;

use anyhow::Result;
use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::{
    dynamo::{self, RawMessage},
    llm::prompt::{classify_by_rule, mask_for_llm, SYSTEM_PROMPT},
    repo::jobs as job_repo,
    state::AppState,
};

#[derive(Serialize)]
struct LlmInputPayload {
    messages: Vec<LlmInputMsg>,
}

#[derive(Serialize)]
struct LlmInputMsg {
    i: usize,
    a: String,
    t: String,
    text: String,
}

#[derive(Deserialize)]
struct ChatCompletionRes {
    choices: Vec<ChatChoice>,
    usage: Option<TokenUsage>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatMessage,
}

#[derive(Deserialize)]
struct ChatMessage {
    content: Option<String>,
}

#[derive(Deserialize)]
struct TokenUsage {
    total_tokens: Option<i64>,
}

#[derive(Deserialize)]
struct LlmOutput {
    #[serde(default)]
    labels: Vec<LlmLabel>,
    #[serde(default)]
    summary: Vec<LlmSummary>,
}

#[derive(Deserialize)]
struct LlmLabel {
    i: usize,
    category: String,
    #[allow(dead_code)]
    reply_to: Option<usize>,
}

#[derive(Deserialize)]
struct LlmSummary {
    a: String,
    text: String,
}

fn valid_category(cat: &str) -> &'static str {
    match cat.trim() {
        "업무" => "업무",
        "일정" => "일정",
        "질문" => "질문",
        "답변" => "답변",
        "잡담" => "잡담",
        _ => "기타",
    }
}

fn parse_ts_from_ts_seq(ts_seq: &str) -> Option<DateTime<FixedOffset>> {
    let ts_part = ts_seq.split('#').next()?;
    DateTime::parse_from_rfc3339(ts_part).ok()
}

fn week_monday(date: NaiveDate) -> NaiveDate {
    let days_from_mon = date.weekday().num_days_from_monday() as i64;
    date - Duration::days(days_from_mon)
}

/// 방 내 미분류 TEXT 메시지를 배치 분류 (LLM 또는 상한/키 부재 시 규칙 기반)
/// `retry_failed_or_rule = false`: 아직 category가 없는 메시지만
/// `retry_failed_or_rule = true`: category가 없거나 category_source가 FAILED/RULE인 메시지만
pub async fn classify_room_messages(
    state: &AppState,
    team_id: i64,
    room_id: &str,
    retry_failed_or_rule: bool,
) -> Result<usize> {
    let all_msgs = dynamo::query_room_messages(&state.pool, room_id).await?;
    let targets: Vec<&RawMessage> = all_msgs
        .iter()
        .filter(|m| {
            if m.msg_type != "TEXT" || m.text.trim().is_empty() {
                return false;
            }
            if m.category.is_none() {
                return true;
            }
            if retry_failed_or_rule {
                matches!(
                    m.category_source.as_deref(),
                    Some("FAILED") | Some("RULE") | None
                )
            } else {
                false
            }
        })
        .collect();

    if targets.is_empty() {
        return Ok(0);
    }

    let provider = targets[0].provider.as_str();
    let member_map = job_repo::get_member_map(&state.pool, team_id, provider)
        .await
        .unwrap_or_default();

    let batch_size = state.cfg.llm_batch_size.max(1);
    let kst = FixedOffset::east_opt(9 * 3600).unwrap();
    let ym = Utc::now().with_timezone(&kst).format("%Y-%m").to_string();

    let mut classified_total = 0usize;

    for chunk in targets.chunks(batch_size) {
        // 월 상한 확인
        let current_usage: i32 = sqlx::query("SELECT msg_count FROM llm_usage WHERE ym = ?")
            .bind(&ym)
            .fetch_optional(&state.pool)
            .await?
            .map(|r| r.get("msg_count"))
            .unwrap_or(0);

        let can_use_llm = state.cfg.llm_api_key.is_some()
            && state.cfg.llm_model.is_some()
            && (current_usage + chunk.len() as i32) <= state.cfg.llm_monthly_msg_limit;

        if !can_use_llm {
            // 규칙 기반 대체 분류 (메모리에서 일괄 계산 후 벌크 UPDATE)
            let mut prev_author: Option<&str> = None;
            let mut prev_was_q = false;
            let mut prev_ts: Option<DateTime<FixedOffset>> = None;
            let mut batch_updates: Vec<(String, &str, &str)> = Vec::with_capacity(chunk.len());

            for msg in chunk {
                let cur_ts = parse_ts_from_ts_seq(&msg.ts_seq);
                let within_30m = match (prev_ts, cur_ts) {
                    (Some(p), Some(c)) => (c - p).num_minutes().abs() <= 30,
                    _ => false,
                };
                let is_reply_ctx =
                    prev_was_q && within_30m && prev_author != Some(msg.author_key.as_str());
                let cat = classify_by_rule(&msg.text, is_reply_ctx);
                batch_updates.push((msg.ts_seq.clone(), cat, "RULE"));

                prev_author = Some(msg.author_key.as_str());
                prev_was_q = cat == "질문";
                prev_ts = cur_ts;
                classified_total += 1;
            }
            dynamo::update_message_categories_batch(&state.pool, room_id, &batch_updates).await?;
            continue;
        }

        // 별칭 매핑 (M1, M2, ...)
        let mut author_to_alias: HashMap<String, String> = HashMap::new();
        let mut alias_to_author: HashMap<String, String> = HashMap::new();
        let mut input_msgs = Vec::with_capacity(chunk.len());

        for (idx, msg) in chunk.iter().enumerate() {
            let next_id = author_to_alias.len() + 1;
            let alias = author_to_alias
                .entry(msg.author_key.clone())
                .or_insert_with(|| {
                    let a = format!("M{next_id}");
                    alias_to_author.insert(a.clone(), msg.author_key.clone());
                    a
                })
                .clone();

            let t_str = parse_ts_from_ts_seq(&msg.ts_seq)
                .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_default();

            input_msgs.push(LlmInputMsg {
                i: idx,
                a: alias,
                t: t_str,
                text: mask_for_llm(&msg.text),
            });
        }

        let payload = serde_json::to_string(&LlmInputPayload {
            messages: input_msgs,
        })?;

        // 1회 재시도 포함 LLM 호출
        let llm_res = match call_llm_once(state, &payload).await {
            Ok(v) => Ok(v),
            Err(_) => call_llm_once(state, &payload).await,
        };

        match llm_res {
            Ok((output, tokens)) => {
                let mut label_map: HashMap<usize, &'static str> = HashMap::new();
                for l in output.labels {
                    label_map.insert(l.i, valid_category(&l.category));
                }

                let mut batch_updates: Vec<(String, &str, &str)> = Vec::with_capacity(chunk.len());
                for (idx, msg) in chunk.iter().enumerate() {
                    let cat = label_map.get(&idx).copied().unwrap_or("기타");
                    batch_updates.push((msg.ts_seq.clone(), cat, "LLM"));
                    classified_total += 1;
                }
                dynamo::update_message_categories_batch(&state.pool, room_id, &batch_updates).await?;

                // 월 사용량 누적
                sqlx::query(
                    "INSERT INTO llm_usage (ym, msg_count, token_count) VALUES (?, ?, ?) \
                     ON DUPLICATE KEY UPDATE msg_count = msg_count + VALUES(msg_count), \
                                             token_count = token_count + VALUES(token_count)",
                )
                .bind(&ym)
                .bind(chunk.len() as i32)
                .bind(tokens)
                .execute(&state.pool)
                .await?;

                // 주간 요약 저장 (매핑된 팀원)
                let week_start = chunk
                    .first()
                    .and_then(|m| parse_ts_from_ts_seq(&m.ts_seq))
                    .map(|dt| week_monday(dt.date_naive()))
                    .unwrap_or_else(|| week_monday(Utc::now().with_timezone(&kst).date_naive()));

                for sum_item in output.summary {
                    if let Some(author_key) = alias_to_author.get(&sum_item.a) {
                        if let Some(&member_id) = member_map.get(author_key) {
                            let clean_text = sum_item.text.trim();
                            if clean_text.is_empty() {
                                continue;
                            }
                            let existing: Option<String> = sqlx::query(
                                "SELECT summary FROM chat_summaries WHERE member_id = ? AND week_start = ?",
                            )
                            .bind(member_id)
                            .bind(week_start)
                            .fetch_optional(&state.pool)
                            .await?
                            .map(|r| r.get("summary"));

                            let combined = match existing {
                                Some(prev) if !prev.contains(clean_text) => {
                                    format!("{prev} / {clean_text}")
                                }
                                Some(prev) => prev,
                                None => clean_text.to_string(),
                            };
                            let truncated: String = combined.chars().take(1000).collect();

                            sqlx::query(
                                "INSERT INTO chat_summaries (member_id, week_start, summary) \
                                 VALUES (?, ?, ?) \
                                 ON DUPLICATE KEY UPDATE summary = VALUES(summary)",
                            )
                            .bind(member_id)
                            .bind(week_start)
                            .bind(&truncated)
                            .execute(&state.pool)
                            .await?;
                        }
                    }
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, room_id, "LLM batch failed twice, marking FAILED");
                let batch_updates: Vec<(String, &str, &str)> = chunk
                    .iter()
                    .map(|msg| (msg.ts_seq.clone(), "기타", "FAILED"))
                    .collect();
                dynamo::update_message_categories_batch(&state.pool, room_id, &batch_updates).await?;
            }
        }
    }

    Ok(classified_total)
}

async fn call_llm_once(state: &AppState, user_json: &str) -> Result<(LlmOutput, i64)> {
    let api_key = state
        .cfg
        .llm_api_key
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("LLM_API_KEY missing"))?;
    let model = state
        .cfg
        .llm_model
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("LLM_MODEL missing"))?;
    let url = format!(
        "{}/chat/completions",
        state.cfg.llm_base_url.trim_end_matches('/')
    );

    let req_body = serde_json::json!({
        "model": model,
        "temperature": 0,
        "response_format": { "type": "json_object" },
        "messages": [
            { "role": "system", "content": SYSTEM_PROMPT },
            { "role": "user", "content": user_json }
        ]
    });

    let res = state
        .http
        .post(&url)
        .bearer_auth(api_key)
        .json(&req_body)
        .send()
        .await?;

    if !res.status().is_success() {
        anyhow::bail!("LLM API HTTP {}", res.status());
    }

    let body: ChatCompletionRes = res.json().await?;
    let content = body
        .choices
        .first()
        .and_then(|c| c.message.content.as_deref())
        .ok_or_else(|| anyhow::anyhow!("LLM empty response"))?;
    let parsed: LlmOutput = serde_json::from_str(content)?;
    let tokens = body
        .usage
        .and_then(|u| u.total_tokens)
        .unwrap_or(0);
    Ok((parsed, tokens))
}
