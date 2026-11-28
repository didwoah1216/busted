use std::collections::HashMap;

use anyhow::Result;
use chrono::{DateTime, FixedOffset, NaiveDate};

use crate::{
    dynamo::{self, RawMessage},
    llm::prompt::category_name_to_id,
    repo::jobs as job_repo,
    state::AppState,
};

#[derive(Default)]
struct ChatStatBucket {
    msg_count: i32,
    char_count: i32,
    reply_sec_sum: i64,
    reply_count: i32,
    mentioned_questions: i32,
    unanswered: i32,
}

fn parse_ts(ts_seq: &str) -> Option<DateTime<FixedOffset>> {
    let ts_part = ts_seq.split('#').next()?;
    DateTime::parse_from_rfc3339(ts_part).ok()
}

fn parse_discord_msg_id(ts_seq: &str) -> Option<&str> {
    ts_seq.split('#').nth(1)
}

/// DynamoDB 원문(분류 결과 포함) + RDS external_accounts 매핑 → chat_message_stats 재집계 (LLM 재호출 0건)
pub async fn reaggregate_team_chat_stats(state: &AppState, team_id: i64) -> Result<()> {
    let kakao_map = job_repo::get_member_map(&state.pool, team_id, "KAKAO").await?;
    let discord_map = job_repo::get_member_map(&state.pool, team_id, "DISCORD").await?;

    let all_msgs = dynamo::query_team_messages(&state.pool, team_id).await?;

    // room_id별로 묶고 ts_seq 오름차순 정렬
    let mut by_room: HashMap<String, Vec<RawMessage>> = HashMap::new();
    for m in all_msgs {
        by_room.entry(m.room_id.clone()).or_default().push(m);
    }

    let mut buckets: HashMap<(i64, NaiveDate, String, i8), ChatStatBucket> = HashMap::new();

    for (_room_id, mut msgs) in by_room {
        msgs.sort_by(|a, b| a.ts_seq.cmp(&b.ts_seq));

        // Discord reply_to 조회용 인덱스: message_id -> (author_key, ts)
        let mut msg_by_id: HashMap<String, (String, DateTime<FixedOffset>)> = HashMap::new();
        for m in &msgs {
            if m.provider == "DISCORD" {
                if let (Some(id), Some(ts)) = (parse_discord_msg_id(&m.ts_seq), parse_ts(&m.ts_seq))
                {
                    msg_by_id.insert(id.to_string(), (m.author_key.clone(), ts));
                }
            }
        }

        let mut prev_author: Option<String> = None;
        let mut prev_ts: Option<DateTime<FixedOffset>> = None;

        for (idx, m) in msgs.iter().enumerate() {
            if m.msg_type == "SYSTEM" || m.msg_type == "DELETED" {
                continue;
            }
            let Some(ts) = parse_ts(&m.ts_seq) else {
                continue;
            };
            let stat_date = ts.date_naive();

            let member_map = if m.provider == "DISCORD" {
                &discord_map
            } else {
                &kakao_map
            };

            let cat_id: i8 = if m.msg_type == "EMOTICON" {
                5 // 잡담
            } else if let Some(ref cat) = m.category {
                category_name_to_id(cat)
            } else {
                6 // 기타
            };

            if let Some(&member_id) = member_map.get(&m.author_key) {
                let bucket = buckets
                    .entry((member_id, stat_date, m.provider.clone(), cat_id))
                    .or_default();
                bucket.msg_count += 1;
                bucket.char_count += m.text.chars().count() as i32;

                // 응답 시간 계산 (디스코드 reply_to 우선, 아니면 2시간 이내 타인 메시지 뒤 첫 응답, 최소 30초 보정)
                let reply_ref_ts = m
                    .reply_to
                    .as_deref()
                    .and_then(|rid| msg_by_id.get(rid))
                    .filter(|(auth, _)| auth != &m.author_key)
                    .map(|(_, t)| *t)
                    .or_else(|| {
                        if prev_author.as_deref() != Some(m.author_key.as_str()) {
                            prev_ts
                        } else {
                            None
                        }
                    });

                if let Some(ref_ts) = reply_ref_ts {
                    let diff = (ts - ref_ts).num_seconds();
                    if (0..=7200).contains(&diff) {
                        bucket.reply_sec_sum += diff.max(30);
                        bucket.reply_count += 1;
                    }
                }
            }

            // 멘션 질문 & 6시간 미응답 계산 (category_id = 3 행에 누적)
            if cat_id == 3 && !m.mentions.is_empty() {
                for target_key in &m.mentions {
                    if target_key == &m.author_key {
                        continue;
                    }
                    let Some(&target_mid) = member_map.get(target_key) else {
                        continue;
                    };
                    let mut answered = false;
                    for later in &msgs[(idx + 1)..] {
                        if later.msg_type == "SYSTEM" || later.msg_type == "DELETED" {
                            continue;
                        }
                        let Some(later_ts) = parse_ts(&later.ts_seq) else {
                            continue;
                        };
                        if (later_ts - ts).num_seconds() > 6 * 3600 {
                            break;
                        }
                        if &later.author_key == target_key {
                            answered = true;
                            break;
                        }
                    }

                    let q_bucket = buckets
                        .entry((target_mid, stat_date, m.provider.clone(), 3))
                        .or_default();
                    q_bucket.mentioned_questions += 1;
                    if !answered {
                        q_bucket.unanswered += 1;
                    }
                }
            }

            prev_author = Some(m.author_key.clone());
            prev_ts = Some(ts);
        }
    }

    // 팀원 chat_message_stats 교체
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "DELETE c FROM chat_message_stats c \
         JOIN team_members tm ON tm.member_id = c.member_id \
         WHERE tm.team_id = ?",
    )
    .bind(team_id)
    .execute(&mut *tx)
    .await?;

    for ((member_id, stat_date, provider, category_id), b) in buckets {
        sqlx::query(
            "INSERT INTO chat_message_stats \
             (member_id, stat_date, provider, category_id, msg_count, char_count, \
              reply_sec_sum, reply_count, mentioned_questions, unanswered) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(member_id)
        .bind(stat_date)
        .bind(provider)
        .bind(category_id)
        .bind(b.msg_count)
        .bind(b.char_count)
        .bind(b.reply_sec_sum)
        .bind(b.reply_count)
        .bind(b.mentioned_questions)
        .bind(b.unanswered)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(())
}
