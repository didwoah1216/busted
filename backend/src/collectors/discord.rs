use std::collections::HashMap;
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Deserialize;

use crate::{
    analysis::{chat_stats, scoring},
    dynamo::{self, RawMessage},
    llm,
    repo::jobs as job_repo,
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct DiscordChannel {
    pub id: String,
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub kind: u8,
}

#[derive(Debug, Deserialize)]
struct DiscordMessage {
    id: String,
    #[serde(rename = "type")]
    kind: u8,
    content: String,
    timestamp: DateTime<Utc>,
    author: DiscordUser,
    #[serde(default)]
    mentions: Vec<DiscordUser>,
    #[serde(default)]
    attachments: Vec<serde_json::Value>,
    message_reference: Option<MessageRef>,
}

#[derive(Debug, Deserialize)]
struct DiscordUser {
    id: String,
    username: String,
    #[serde(default)]
    bot: bool,
}

#[derive(Debug, Deserialize)]
struct MessageRef {
    message_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RetryAfter {
    retry_after: f64,
    #[serde(default)]
    #[allow(dead_code)]
    global: bool,
}

pub async fn list_guild_channels(
    http: &reqwest::Client,
    bot_token: &str,
    guild_id: &str,
) -> Result<Vec<DiscordChannel>> {
    let url = format!("https://discord.com/api/v10/guilds/{guild_id}/channels");
    let res = http
        .get(&url)
        .header("Authorization", format!("Bot {bot_token}"))
        .send()
        .await?;
    if !res.status().is_success() {
        anyhow::bail!("Discord 채널 조회 실패: HTTP {}", res.status());
    }
    let all: Vec<DiscordChannel> = res.json().await?;
    Ok(all
        .into_iter()
        .filter(|c| c.kind == 0 || c.kind == 5)
        .collect())
}

pub async fn run_channel_fetch(
    state: AppState,
    team_id: i64,
    source_id: i64,
    job_id: i64,
    channel_id: String,
    mode: String,
    last_cursor: Option<String>,
    since: Option<NaiveDate>,
    until: Option<NaiveDate>,
) {
    if let Err(e) = job_repo::mark_running(&state.pool, job_id).await {
        tracing::error!(error = %e, job_id, "Failed to mark discord job running");
        return;
    }

    match do_channel_fetch(
        &state,
        team_id,
        source_id,
        job_id,
        &channel_id,
        &mode,
        last_cursor.as_deref(),
        since,
        until,
    )
    .await
    {
        Ok((fetched, warning)) => {
            let _ = job_repo::mark_done(
                &state.pool,
                job_id,
                fetched,
                0,
                warning.as_deref(),
                Some(&serde_json::json!({ "channel_id": channel_id, "fetched_count": fetched })),
            )
            .await;
        }
        Err(e) => {
            tracing::error!(error = %e, job_id, "Discord fetch failed");
            let _ = job_repo::mark_failed(&state.pool, job_id, &e.to_string()).await;
        }
    }
}

fn date_end_to_snowflake(until: NaiveDate, kst: FixedOffset) -> Option<String> {
    let next_day = until.succ_opt()?.and_hms_opt(0, 0, 0)?;
    let dt_kst = kst.from_local_datetime(&next_day).single()?;
    let ms = dt_kst.timestamp_millis();
    const DISCORD_EPOCH: i64 = 1_420_070_400_000;
    if ms <= DISCORD_EPOCH {
        return None;
    }
    let sf = ((ms - DISCORD_EPOCH) as u64) << 22;
    Some(sf.to_string())
}

async fn do_channel_fetch(
    state: &AppState,
    team_id: i64,
    source_id: i64,
    job_id: i64,
    channel_id: &str,
    mode: &str,
    last_cursor: Option<&str>,
    since: Option<NaiveDate>,
    until: Option<NaiveDate>,
) -> Result<(i32, Option<String>)> {
    let bot_token = state
        .cfg
        .discord_bot_token
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("DISCORD_BOT_TOKEN 환경변수가 설정되지 않았습니다"))?;

    let room_id = format!("discord#{channel_id}");
    let kst = FixedOffset::east_opt(9 * 3600).unwrap();
    let ttl = (Utc::now() + chrono::Duration::days(state.cfg.raw_ttl_days)).timestamp();

    let incremental = mode == "INCREMENTAL" && last_cursor.is_some() && since.is_none() && until.is_none();
    let mut cursor: Option<String> = if incremental {
        last_cursor.map(ToString::to_string)
    } else if let Some(u) = until {
        // 종료일 이후 메시지는 아예 건너뛰도록 snowflake cursor로 시작
        date_end_to_snowflake(u, kst)
    } else {
        None
    };

    let mut newest_id: Option<String> = last_cursor.map(ToString::to_string);
    let mut total_fetched: i32 = 0;
    let mut first_page = true;
    let mut warning: Option<String> = None;
    let mut author_counts: HashMap<String, (String, usize)> = HashMap::new();

    loop {
        if job_repo::is_cancelled(&state.pool, job_id).await {
            anyhow::bail!("사용자가 작업을 중단했습니다");
        }

        let mut url = format!("https://discord.com/api/v10/channels/{channel_id}/messages?limit=100");
        if let Some(ref c) = cursor {
            if incremental {
                url.push_str(&format!("&after={c}"));
            } else {
                url.push_str(&format!("&before={c}"));
            }
        }

        let page = fetch_page_with_retry(&state.http, bot_token, &url).await?;
        if page.is_empty() {
            break;
        }

        // 첫 페이지 전체 content가 비어 있으면 Message Content Intent 꺼짐 경고
        if first_page {
            first_page = false;
            let non_bot: Vec<&DiscordMessage> = page.iter().filter(|m| !m.author.bot).collect();
            if !non_bot.is_empty()
                && non_bot
                    .iter()
                    .all(|m| m.content.trim().is_empty() && m.attachments.is_empty())
            {
                warning = Some(
                    "Message Content Intent가 꺼져 있어 메시지 내용이 비어 있습니다. Discord 개발자 포털에서 켜주세요."
                        .to_string(),
                );
            }
        }

        // 최신 snowflake id 추적
        for m in &page {
            if newest_id
                .as_deref()
                .map(|cur| is_snowflake_greater(&m.id, cur))
                .unwrap_or(true)
            {
                newest_id = Some(m.id.clone());
            }
        }

        let mut raw_batch = Vec::with_capacity(page.len());
        let mut reached_before_since = false;
        for m in &page {
            let ts_kst = m.timestamp.with_timezone(&kst);
            let msg_date = ts_kst.date_naive();
            if let Some(u) = until {
                if msg_date > u {
                    continue;
                }
            }
            if let Some(s) = since {
                if msg_date < s {
                    reached_before_since = true;
                    continue;
                }
            }
            if m.author.bot {
                continue;
            }
            let entry = author_counts
                .entry(m.author.id.clone())
                .or_insert_with(|| (m.author.username.clone(), 0));
            entry.1 += 1;

            let msg_type = if m.kind != 0 && m.kind != 19 {
                "SYSTEM"
            } else if m.content.trim().is_empty() && !m.attachments.is_empty() {
                "FILE"
            } else {
                "TEXT"
            };

            let ts_seq = format!("{}#{}", ts_kst.to_rfc3339(), m.id);
            let mentions: Vec<String> = m.mentions.iter().map(|u| u.id.clone()).collect();

            raw_batch.push(RawMessage {
                room_id: room_id.clone(),
                ts_seq,
                team_id,
                provider: "DISCORD".to_string(),
                author_key: m.author.id.clone(),
                text: m.content.clone(),
                msg_type: msg_type.to_string(),
                mentions,
                reply_to: m.message_reference.as_ref().and_then(|r| r.message_id.clone()),
                category: None,
                category_source: None,
                ttl,
            });
        }

        dynamo::batch_put_new_messages(&state.pool, &room_id, &raw_batch).await?;

        total_fetched += raw_batch.len() as i32;
        let _ = job_repo::update_progress(&state.pool, job_id, total_fetched).await;

        if reached_before_since {
            break;
        }

        if incremental {
            if page.len() < 100 {
                break;
            }
            cursor = page
                .iter()
                .map(|m| m.id.as_str())
                .max_by(|a, b| compare_snowflake(a, b))
                .map(ToString::to_string);
        } else {
            cursor = page.last().map(|m| m.id.clone());
            if page.len() < 100 {
                break;
            }
        }
    }

    // 증분 커서 갱신
    if let Some(ref cur) = newest_id {
        sqlx::query("UPDATE data_sources SET last_cursor = ? WHERE source_id = ?")
            .bind(cur)
            .bind(source_id)
            .execute(&state.pool)
            .await?;
    }

    // 미매핑 작성자 후보 등록
    for (author_id, (username, cnt)) in &author_counts {
        let hint = format!("메시지 {cnt}개");
        let _ = job_repo::upsert_candidate_if_unmapped(
            &state.pool,
            team_id,
            "DISCORD",
            author_id,
            Some(username),
            Some(&hint),
        )
        .await;
    }

    // 자동 LLM/규칙 분류 → 대화 집계 → 점수 재계산
    let _ = job_repo::update_stage(&state.pool, job_id, "메시지 분류 중...").await;
    if let Err(e) = llm::classify_room_messages(state, team_id, &room_id, false).await {
        tracing::warn!(error = %e, room_id, "LLM classification after Discord fetch failed");
        if warning.is_none() {
            warning = Some(format!("LLM 분류 일부 실패: {e}"));
        }
    }
    let _ = job_repo::update_stage(&state.pool, job_id, "집계 및 점수 계산 중...").await;
    let _ = chat_stats::reaggregate_team_chat_stats(state, team_id).await;
    let _ = scoring::recalc_team_scores(&state.pool, team_id).await;

    Ok((total_fetched, warning))
}

async fn fetch_page_with_retry(
    http: &reqwest::Client,
    bot_token: &str,
    url: &str,
) -> Result<Vec<DiscordMessage>> {
    let mut retries_5xx = 0u32;
    loop {
        let res = http
            .get(url)
            .header("Authorization", format!("Bot {bot_token}"))
            .send()
            .await?;

        let status = res.status();
        if status.as_u16() == 429 {
            let wait: RetryAfter = res.json().await.unwrap_or(RetryAfter {
                retry_after: 1.0,
                global: false,
            });
            tokio::time::sleep(Duration::from_secs_f64(wait.retry_after.max(0.1))).await;
            continue;
        }
        if status.is_server_error() && retries_5xx < 3 {
            let backoff = 1u64 << retries_5xx;
            retries_5xx += 1;
            tokio::time::sleep(Duration::from_secs(backoff)).await;
            continue;
        }
        if status.as_u16() == 401 {
            anyhow::bail!("Discord 봇 토큰 인증 실패 (401)");
        }
        if status.as_u16() == 403 {
            anyhow::bail!("Discord 채널 읽기 권한 없음 (403)");
        }
        if !status.is_success() {
            anyhow::bail!("Discord API 오류: HTTP {status}");
        }

        // X-RateLimit-Remaining == 0이면 Reset-After 대기
        let remaining = res
            .headers()
            .get("x-ratelimit-remaining")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<i32>().ok());
        let reset_after = res
            .headers()
            .get("x-ratelimit-reset-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<f64>().ok());

        let page: Vec<DiscordMessage> = res.json().await?;
        if remaining == Some(0) {
            if let Some(secs) = reset_after {
                tokio::time::sleep(Duration::from_secs_f64(secs.max(0.1))).await;
            }
        }
        return Ok(page);
    }
}

fn compare_snowflake(a: &str, b: &str) -> std::cmp::Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

fn is_snowflake_greater(a: &str, b: &str) -> bool {
    compare_snowflake(a, b) == std::cmp::Ordering::Greater
}

// 디스코드 웹/앱 드래그 복붙 파서
// 예1: "자크 [ZTMY],  — 2026-11-16 오후 9:18"
// 예2: "상 — 2026-11-19 오후 10:06"
// 예3: "홍길동 — 오늘 오후 2:10" / "홍길동 — 어제 오전 9:05"
// 예4: "NEE6\n앱\n — 오전 4:04" (봇 메시지는 자동 제외)
static DC_PASTE_HEADER: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"^(.*?)\s*[—–]\s*(?:(\d{4})[-.]\s*(\d{1,2})[-.]\s*(\d{1,2})\.?\s+|(오늘|어제)\s+)?(오전|오후)\s+(\d{1,2}):(\d{2})\s*$",
    )
    .unwrap()
});
static DC_MENTION_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"@([^\s@]{1,32})").unwrap());

#[derive(Debug, Clone)]
pub struct PastedDiscordMsg {
    pub at: DateTime<FixedOffset>,
    pub author: String,
    pub text: String,
    pub mentions: Vec<String>,
}

pub fn parse_discord_paste(input: &str) -> Vec<PastedDiscordMsg> {
    let kst = FixedOffset::east_opt(9 * 3600).unwrap();
    let today = Utc::now().with_timezone(&kst).date_naive();
    let normalized = input
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let lines: Vec<&str> = normalized.lines().collect();

    let mut out: Vec<PastedDiscordMsg> = Vec::new();
    let mut current: Option<(DateTime<FixedOffset>, String, Vec<String>, bool)> = None; // (at, author, lines, is_bot)

    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];

        if let Some(cap) = DC_PASTE_HEADER.captures(line) {
            let mut raw_author = cap[1].trim().trim_end_matches(',').trim().to_string();
            let mut is_bot = false;

            // " — 오전 4:04"처럼 작성자가 윗줄에 분리된 경우 (예: NEE6 / 앱 /  — 오전 4:04)
            if raw_author.is_empty() {
                if let Some((_, _, ref mut prev_lines, _)) = current {
                    if let Some(last_l) = prev_lines.last() {
                        let t = last_l.trim();
                        if matches!(t, "앱" | "APP" | "BOT" | "봇") {
                            is_bot = true;
                            prev_lines.pop();
                        }
                    }
                    if let Some(name_l) = prev_lines.pop() {
                        raw_author = name_l.trim().trim_end_matches(',').trim().to_string();
                    }
                } else if i >= 1 {
                    let prev1 = lines[i - 1].trim();
                    if matches!(prev1, "앱" | "APP" | "BOT" | "봇") {
                        is_bot = true;
                        if i >= 2 {
                            raw_author = lines[i - 2].trim().trim_end_matches(',').trim().to_string();
                        }
                    } else {
                        raw_author = prev1.trim_end_matches(',').trim().to_string();
                    }
                }
            }

            // 이전 메시지 확정
            if let Some((prev_at, prev_author, prev_lines, prev_bot)) = current.take() {
                let text = prev_lines.join("\n").trim().to_string();
                if !prev_bot && !prev_author.is_empty() && !text.is_empty() {
                    let mentions = DC_MENTION_RE
                        .captures_iter(&text)
                        .map(|c| c[1].to_string())
                        .collect();
                    out.push(PastedDiscordMsg {
                        at: prev_at,
                        author: prev_author,
                        text,
                        mentions,
                    });
                }
            }

            let date = if let (Some(y), Some(m), Some(d)) = (cap.get(2), cap.get(3), cap.get(4)) {
                NaiveDate::from_ymd_opt(
                    y.as_str().parse().unwrap_or(2026),
                    m.as_str().parse().unwrap_or(1),
                    d.as_str().parse().unwrap_or(1),
                )
                .unwrap_or(today)
            } else if let Some(rel) = cap.get(5) {
                if rel.as_str() == "어제" {
                    today - chrono::Duration::days(1)
                } else {
                    today
                }
            } else {
                today
            };

            let ampm = &cap[6];
            let h12: u32 = cap[7].parse().unwrap_or(0);
            let min: u32 = cap[8].parse().unwrap_or(0);
            let h24 = match (ampm, h12) {
                ("오전", 12) => 0,
                ("오전", h) if h <= 11 => h,
                ("오후", 12) => 12,
                ("오후", h) if h <= 11 => h + 12,
                _ => 0,
            };
            let naive = NaiveDateTime::new(date, NaiveTime::from_hms_opt(h24, min, 0).unwrap());
            let at = kst.from_local_datetime(&naive).single().unwrap();

            current = Some((at, raw_author, Vec::new(), is_bot));
            i += 1;
            continue;
        }

        if let Some((_, _, ref mut body_lines, _)) = current {
            body_lines.push(line.to_string());
        }
        i += 1;
    }

    if let Some((prev_at, prev_author, prev_lines, prev_bot)) = current.take() {
        let text = prev_lines.join("\n").trim().to_string();
        if !prev_bot && !prev_author.is_empty() && !text.is_empty() {
            let mentions = DC_MENTION_RE
                .captures_iter(&text)
                .map(|c| c[1].to_string())
                .collect();
            out.push(PastedDiscordMsg {
                at: prev_at,
                author: prev_author,
                text,
                mentions,
            });
        }
    }

    out
}
