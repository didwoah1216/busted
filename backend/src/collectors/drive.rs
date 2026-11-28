use std::collections::HashMap;

use anyhow::Result;
use chrono::{DateTime, FixedOffset, NaiveDateTime, Utc};
use serde::Deserialize;
use serde_json::Value;
use sqlx::Row;

use crate::{
    analysis::scoring,
    auth::jwt::{decrypt_token, encrypt_token},
    repo::jobs as job_repo,
    state::AppState,
};

#[derive(Deserialize)]
struct TokenRefreshRes {
    access_token: String,
    expires_in: Option<i64>,
}

#[derive(Deserialize)]
struct DriveActivityResponse {
    #[serde(default)]
    activities: Vec<DriveActivityItem>,
    #[serde(rename = "nextPageToken")]
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
struct DriveActivityItem {
    #[serde(rename = "primaryActionDetail")]
    primary_action_detail: Option<Value>,
    #[serde(default)]
    actors: Vec<Value>,
    #[serde(default)]
    targets: Vec<Value>,
    timestamp: Option<DateTime<Utc>>,
    #[serde(rename = "timeRange")]
    time_range: Option<TimeRange>,
}

#[derive(Deserialize)]
struct TimeRange {
    #[serde(rename = "endTime")]
    end_time: Option<DateTime<Utc>>,
}

async fn get_valid_access_token(state: &AppState, team_id: i64) -> Result<(String, i64)> {
    let row = sqlx::query(
        "SELECT granted_by, refresh_token_enc, access_token_enc, expires_at \
         FROM oauth_tokens WHERE team_id = ? AND provider = 'GOOGLE'",
    )
    .bind(team_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| anyhow::anyhow!("구글 계정이 연결되어 있지 않습니다"))?;

    let granted_by: i64 = row.get("granted_by");
    let refresh_enc: Vec<u8> = row.get("refresh_token_enc");
    let access_enc: Option<Vec<u8>> = row.get("access_token_enc");
    let expires_at: Option<NaiveDateTime> = row.get("expires_at");

    let kst = FixedOffset::east_opt(9 * 3600).unwrap();
    let now_kst = Utc::now().with_timezone(&kst).naive_local();

    if let (Some(enc), Some(exp)) = (access_enc, expires_at) {
        if exp > now_kst + chrono::Duration::seconds(60) {
            if let Ok(tok) = decrypt_token(&state.cfg.token_enc_key, &enc) {
                return Ok((tok, granted_by));
            }
        }
    }

    let refresh_token = decrypt_token(&state.cfg.token_enc_key, &refresh_enc)
        .map_err(|e| anyhow::anyhow!(e.message))?;
    let client_id = state
        .cfg
        .google_client_id
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("GOOGLE_CLIENT_ID가 설정되지 않았습니다"))?;
    let client_secret = state
        .cfg
        .google_client_secret
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("GOOGLE_CLIENT_SECRET가 설정되지 않았습니다"))?;

    let res = state
        .http
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("refresh_token", refresh_token.as_str()),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .await?;

    if !res.status().is_success() {
        anyhow::bail!("구글 토큰 갱신 실패 (HTTP {}). 다시 연결해 주세요.", res.status());
    }
    let refreshed: TokenRefreshRes = res.json().await?;
    let new_enc = encrypt_token(&state.cfg.token_enc_key, &refreshed.access_token)
        .map_err(|e| anyhow::anyhow!(e.message))?;
    let exp_secs = refreshed.expires_in.unwrap_or(3500);
    let new_exp = (Utc::now() + chrono::Duration::seconds(exp_secs))
        .with_timezone(&kst)
        .naive_local();

    sqlx::query(
        "UPDATE oauth_tokens SET access_token_enc = ?, expires_at = ? \
         WHERE team_id = ? AND provider = 'GOOGLE'",
    )
    .bind(new_enc)
    .bind(new_exp)
    .bind(team_id)
    .execute(&state.pool)
    .await?;

    Ok((refreshed.access_token, granted_by))
}

fn map_action(detail: &Value) -> Option<&'static str> {
    let obj = detail.as_object()?;
    if obj.contains_key("create") {
        Some("CREATE")
    } else if obj.contains_key("edit") {
        Some("EDIT")
    } else if obj.contains_key("rename") {
        Some("RENAME")
    } else if obj.contains_key("move") {
        Some("MOVE")
    } else if obj.contains_key("delete") {
        Some("DELETE")
    } else if obj.contains_key("comment") {
        Some("COMMENT")
    } else {
        None
    }
}

pub async fn run_drive_sync(
    state: AppState,
    team_id: i64,
    source_id: i64,
    job_id: i64,
    folder_id: String,
    mode: String,
    last_cursor: Option<String>,
) {
    if let Err(e) = job_repo::mark_running(&state.pool, job_id).await {
        tracing::error!(error = %e, job_id, "Failed to mark drive job running");
        return;
    }

    match do_drive_sync(
        &state,
        team_id,
        source_id,
        job_id,
        &folder_id,
        &mode,
        last_cursor.as_deref(),
    )
    .await
    {
        Ok(fetched) => {
            let _ = job_repo::mark_done(
                &state.pool,
                job_id,
                fetched,
                0,
                None,
                Some(&serde_json::json!({ "folder_id": folder_id, "activities": fetched })),
            )
            .await;
        }
        Err(e) => {
            tracing::error!(error = %e, job_id, "Drive sync failed");
            let _ = job_repo::mark_failed(&state.pool, job_id, &e.to_string()).await;
        }
    }
}

async fn do_drive_sync(
    state: &AppState,
    team_id: i64,
    source_id: i64,
    job_id: i64,
    folder_id: &str,
    mode: &str,
    last_cursor: Option<&str>,
) -> Result<i32> {
    let (access_token, granted_by_user_id) = get_valid_access_token(state, team_id).await?;
    let kst = FixedOffset::east_opt(9 * 3600).unwrap();

    if mode == "FULL" {
        sqlx::query("DELETE FROM drive_activities WHERE source_id = ?")
            .bind(source_id)
            .execute(&state.pool)
            .await?;
    }

    let mut member_map = job_repo::get_member_map(&state.pool, team_id, "GOOGLE").await?;
    let granted_member_id: Option<i64> = sqlx::query(
        "SELECT member_id FROM team_members WHERE team_id = ? AND user_id = ?",
    )
    .bind(team_id)
    .bind(granted_by_user_id)
    .fetch_optional(&state.pool)
    .await?
    .map(|r| r.get("member_id"));

    let mut page_token: Option<String> = None;
    let mut fetched = 0i32;
    let mut newest_ts: Option<DateTime<Utc>> = None;
    // 같은 (actor_key, file_id)의 1분 이내 EDIT 병합용
    let mut last_edit_by_key: HashMap<(String, String), DateTime<Utc>> = HashMap::new();

    loop {
        let mut body = serde_json::json!({
            "ancestorName": format!("items/{folder_id}"),
            "pageSize": 100,
            "consolidationStrategy": { "none": {} }
        });
        if mode == "INCREMENTAL" {
            if let Some(cur) = last_cursor {
                body["filter"] = serde_json::json!(format!("time >= \"{cur}\""));
            }
        }
        if let Some(ref pt) = page_token {
            body["pageToken"] = serde_json::json!(pt);
        }

        let res = state
            .http
            .post("https://driveactivity.googleapis.com/v2/activity:query")
            .bearer_auth(&access_token)
            .json(&body)
            .send()
            .await?;
        if !res.status().is_success() {
            anyhow::bail!("Drive Activity API 오류: HTTP {}", res.status());
        }

        let resp: DriveActivityResponse = res.json().await?;
        for act in resp.activities {
            let Some(detail) = act.primary_action_detail.as_ref() else {
                continue;
            };
            let Some(action) = map_action(detail) else {
                continue;
            };
            let Some(ts_utc) = act
                .timestamp
                .or_else(|| act.time_range.and_then(|tr| tr.end_time))
            else {
                continue;
            };

            if newest_ts.map(|cur| ts_utc > cur).unwrap_or(true) {
                newest_ts = Some(ts_utc);
            }

            let target = act.targets.first().and_then(|t| t.get("driveItem"));
            let file_id = target
                .and_then(|d| d.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .trim_start_matches("items/")
                .to_string();
            let file_title = target
                .and_then(|d| d.get("title"))
                .and_then(|v| v.as_str())
                .map(|s| s.chars().take(255).collect::<String>());

            let actor = act
                .actors
                .first()
                .and_then(|a| a.get("user"))
                .and_then(|u| u.get("knownUser"));
            let Some(actor_key) = actor
                .and_then(|ku| ku.get("personName"))
                .and_then(|v| v.as_str())
            else {
                continue;
            };
            let is_current_user = actor
                .and_then(|ku| ku.get("isCurrentUser"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            // 1분 이내 동일 파일 EDIT 병합
            if action == "EDIT" {
                let k = (actor_key.to_string(), file_id.clone());
                if let Some(prev) = last_edit_by_key.get(&k) {
                    if (ts_utc - *prev).num_seconds().abs() < 60 {
                        continue;
                    }
                }
                last_edit_by_key.insert(k, ts_utc);
            }

            let mut member_id = member_map.get(actor_key).copied();
            if member_id.is_none() && is_current_user {
                if let Some(gm_id) = granted_member_id {
                    let _ = sqlx::query(
                        "INSERT IGNORE INTO external_accounts (user_id, provider, external_key) \
                         VALUES (?, 'GOOGLE', ?)",
                    )
                    .bind(granted_by_user_id)
                    .bind(actor_key)
                    .execute(&state.pool)
                    .await;
                    member_map.insert(actor_key.to_string(), gm_id);
                    member_id = Some(gm_id);
                }
            }

            if member_id.is_none() {
                let _ = job_repo::upsert_candidate_if_unmapped(
                    &state.pool,
                    team_id,
                    "GOOGLE",
                    actor_key,
                    None,
                    file_title.as_deref(),
                )
                .await;
            }

            let occurred_kst = ts_utc.with_timezone(&kst).naive_local();
            sqlx::query(
                "INSERT IGNORE INTO drive_activities \
                 (source_id, member_id, actor_key, file_id, file_title, action, occurred_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(source_id)
            .bind(member_id)
            .bind(actor_key)
            .bind(&file_id)
            .bind(&file_title)
            .bind(action)
            .bind(occurred_kst)
            .execute(&state.pool)
            .await?;

            fetched += 1;
        }

        let _ = job_repo::update_progress(&state.pool, job_id, fetched).await;
        match resp.next_page_token {
            Some(pt) if !pt.is_empty() => page_token = Some(pt),
            _ => break,
        }
    }

    if let Some(ts) = newest_ts {
        let cur = ts.with_timezone(&kst).to_rfc3339();
        sqlx::query("UPDATE data_sources SET last_cursor = ? WHERE source_id = ?")
            .bind(cur)
            .bind(source_id)
            .execute(&state.pool)
            .await?;
    }

    let _ = scoring::recalc_team_scores(&state.pool, team_id).await;
    Ok(fetched)
}
