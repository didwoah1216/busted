use std::collections::{HashMap, HashSet};

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Redirect,
    routing::{get, post},
    Json, Router,
};
use chrono::{NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::{
    analysis::{chat_stats, scoring},
    auth::{
        extractor::{require_all_consented, require_leader, require_member, AuthUser},
        jwt::{hmac_kakao_name, sign_oauth_state, verify_oauth_state},
    },
    collectors::discord,
    dynamo::{self, RawMessage},
    error::{AppError, AppResult},
    llm,
    repo::jobs as job_repo,
    state::AppState,
};

#[derive(Deserialize)]
struct InviteUrlQuery {
    team: i64,
}

#[derive(Serialize)]
struct InviteUrlRes {
    url: String,
}

#[derive(Deserialize)]
struct CallbackQuery {
    guild_id: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

#[derive(Serialize)]
struct ChannelItem {
    channel_id: String,
    name: String,
    selected: bool,
}

#[derive(Deserialize)]
struct FetchReq {
    channel_ids: Vec<String>,
    #[serde(default = "default_mode")]
    mode: String,
    since: Option<chrono::NaiveDate>,
    until: Option<chrono::NaiveDate>,
}

fn default_mode() -> String {
    "FULL".to_string()
}

#[derive(Serialize)]
struct FetchRes {
    job_ids: Vec<i64>,
}

async fn invite_url(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<InviteUrlQuery>,
) -> AppResult<Json<InviteUrlRes>> {
    require_leader(&state.pool, q.team, auth.user_id).await?;
    let client_id = state
        .cfg
        .discord_client_id
        .as_deref()
        .ok_or_else(|| AppError::upstream("DISCORD_CLIENT_ID가 설정되지 않았습니다"))?;
    let signed_state = sign_oauth_state(q.team, auth.user_id, &state.cfg.state_secret)?;
    let url = reqwest::Url::parse_with_params(
        "https://discord.com/oauth2/authorize",
        &[
            ("client_id", client_id),
            ("scope", "bot"),
            ("permissions", "66560"),
            ("response_type", "code"),
            ("redirect_uri", state.cfg.discord_redirect_uri.as_str()),
            ("state", signed_state.as_str()),
        ],
    )
    .map_err(|e| AppError::internal(format!("URL 생성 실패: {e}")))?
    .to_string();
    Ok(Json(InviteUrlRes { url }))
}

async fn callback(
    State(state): State<AppState>,
    Query(q): Query<CallbackQuery>,
) -> Redirect {
    let fe = state.cfg.frontend_url.trim_end_matches('/');
    let Some(state_str) = q.state.as_deref() else {
        return Redirect::temporary(&format!("{fe}/teams?discord=error&reason=state"));
    };
    let Ok((team_id, _user_id)) = verify_oauth_state(state_str, &state.cfg.state_secret) else {
        return Redirect::temporary(&format!("{fe}/teams?discord=error&reason=state"));
    };
    if q.error.is_some() {
        return Redirect::temporary(&format!(
            "{fe}/teams/{team_id}/connect?discord=error&reason=denied"
        ));
    }
    let Some(guild_id) = q.guild_id.as_deref() else {
        return Redirect::temporary(&format!(
            "{fe}/teams/{team_id}/connect?discord=error&reason=state"
        ));
    };

    if let Err(e) =
        sqlx::query("UPDATE team_settings SET discord_guild_id = ? WHERE team_id = ?")
            .bind(guild_id)
            .bind(team_id)
            .execute(&state.pool)
            .await
    {
        tracing::error!(error = %e, team_id, "Failed to save discord_guild_id");
        return Redirect::temporary(&format!(
            "{fe}/teams/{team_id}/connect?discord=error&reason=db"
        ));
    }

    // 봇이 연결되면 이전에 직접 붙여넣기했던 디스코드 대화는 중복 방지를 위해 제거
    if let Ok(Some(paste_src)) = sqlx::query(
        "SELECT source_id FROM data_sources \
         WHERE team_id = ? AND provider = 'DISCORD' AND external_ref = 'paste/default'",
    )
    .bind(team_id)
    .fetch_optional(&state.pool)
    .await
    {
        let sid: i64 = paste_src.get("source_id");
        let rid = format!("discord#paste-{sid}");
        let _ = dynamo::delete_room_messages(&state.pool, &rid).await;
        let _ = sqlx::query("DELETE FROM data_sources WHERE source_id = ?")
            .bind(sid)
            .execute(&state.pool)
            .await;
        let _ = chat_stats::reaggregate_team_chat_stats(&state, team_id).await;
        let _ = scoring::recalc_team_scores(&state.pool, team_id).await;
    }

    Redirect::temporary(&format!("{fe}/teams/{team_id}/connect?discord=ok"))
}

async fn list_channels(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
) -> AppResult<Json<Vec<ChannelItem>>> {
    require_member(&state.pool, team_id, auth.user_id).await?;
    let row = sqlx::query("SELECT discord_guild_id FROM team_settings WHERE team_id = ?")
        .bind(team_id)
        .fetch_one(&state.pool)
        .await?;
    let guild_id: String = row
        .get::<Option<String>, _>("discord_guild_id")
        .ok_or_else(|| AppError::not_found("디스코드 봇이 아직 초대되지 않았습니다"))?;

    let bot_token = state
        .cfg
        .discord_bot_token
        .as_deref()
        .ok_or_else(|| AppError::upstream("DISCORD_BOT_TOKEN이 설정되지 않았습니다"))?;

    let channels = discord::list_guild_channels(&state.http, bot_token, &guild_id)
        .await
        .map_err(|e| AppError::upstream(e.to_string()))?;

    let selected_rows = sqlx::query(
        "SELECT external_ref FROM data_sources WHERE team_id = ? AND provider = 'DISCORD'",
    )
    .bind(team_id)
    .fetch_all(&state.pool)
    .await?;
    let selected_ids: HashSet<String> = selected_rows
        .into_iter()
        .filter_map(|r| {
            let ext: String = r.get("external_ref");
            ext.split_once('/').map(|(_, ch)| ch.to_string())
        })
        .collect();

    let items = channels
        .into_iter()
        .map(|c| ChannelItem {
            selected: selected_ids.contains(&c.id),
            name: c.name.unwrap_or_else(|| c.id.clone()),
            channel_id: c.id,
        })
        .collect();
    Ok(Json(items))
}

async fn fetch_discord(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
    Json(req): Json<FetchReq>,
) -> AppResult<(StatusCode, Json<FetchRes>)> {
    require_member(&state.pool, team_id, auth.user_id).await?;
    require_all_consented(&state.pool, team_id).await?;

    if req.channel_ids.is_empty() {
        return Err(AppError::validation("수집할 채널을 1개 이상 선택해 주세요"));
    }
    let mode = req.mode.to_uppercase();
    if mode != "FULL" && mode != "INCREMENTAL" {
        return Err(AppError::validation("mode는 FULL 또는 INCREMENTAL이어야 합니다"));
    }

    let row = sqlx::query("SELECT discord_guild_id FROM team_settings WHERE team_id = ?")
        .bind(team_id)
        .fetch_one(&state.pool)
        .await?;
    let guild_id: String = row
        .get::<Option<String>, _>("discord_guild_id")
        .ok_or_else(|| AppError::not_found("디스코드 봇이 아직 초대되지 않았습니다"))?;

    let mut job_ids = Vec::with_capacity(req.channel_ids.len());
    for ch_id in req.channel_ids {
        let ext_ref = format!("{guild_id}/{ch_id}");
        let (source_id, last_cursor) = if let Some(srow) = sqlx::query(
            "SELECT source_id, last_cursor FROM data_sources \
             WHERE team_id = ? AND provider = 'DISCORD' AND external_ref = ?",
        )
        .bind(team_id)
        .bind(&ext_ref)
        .fetch_optional(&state.pool)
        .await?
        {
            (
                srow.get::<i64, _>("source_id"),
                srow.get::<Option<String>, _>("last_cursor"),
            )
        } else {
            let sid = sqlx::query(
                "INSERT INTO data_sources (team_id, provider, external_ref, display_name) \
                 VALUES (?, 'DISCORD', ?, ?)",
            )
            .bind(team_id)
            .bind(&ext_ref)
            .bind(format!("#{ch_id}"))
            .execute(&state.pool)
            .await?
            .last_insert_id() as i64;
            (sid, None)
        };

        let job_id = job_repo::create_job_if_idle(&state.pool, source_id, &mode).await?;
        job_ids.push(job_id);

        let state_bg = state.clone();
        let mode_bg = mode.clone();
        let since_bg = req.since;
        let until_bg = req.until;
        tokio::spawn(async move {
            discord::run_channel_fetch(
                state_bg,
                team_id,
                source_id,
                job_id,
                ch_id,
                mode_bg,
                last_cursor,
                since_bg,
                until_bg,
            )
            .await;
        });
    }

    Ok((StatusCode::ACCEPTED, Json(FetchRes { job_ids })))
}

#[derive(Deserialize)]
struct PasteReq {
    text: String,
    since: Option<NaiveDate>,
    until: Option<NaiveDate>,
}

#[derive(Serialize)]
struct PasteRes {
    job_id: i64,
    source_id: i64,
    parsed_count: usize,
}

async fn paste_discord(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
    Json(req): Json<PasteReq>,
) -> AppResult<(StatusCode, Json<PasteRes>)> {
    require_member(&state.pool, team_id, auth.user_id).await?;
    require_all_consented(&state.pool, team_id).await?;

    let guild_row = sqlx::query("SELECT discord_guild_id FROM team_settings WHERE team_id = ?")
        .bind(team_id)
        .fetch_one(&state.pool)
        .await?;
    if guild_row
        .get::<Option<String>, _>("discord_guild_id")
        .is_some()
    {
        return Err(AppError::conflict(
            "CONFLICT",
            "디스코드 봇이 이미 연결되어 있어 대화 직접 붙여넣기를 사용할 수 없습니다",
        ));
    }

    let mut parsed = discord::parse_discord_paste(&req.text);
    if req.since.is_some() || req.until.is_some() {
        parsed.retain(|m| {
            let d = m.at.date_naive();
            let ok_s = req.since.map(|s| d >= s).unwrap_or(true);
            let ok_u = req.until.map(|u| d <= u).unwrap_or(true);
            ok_s && ok_u
        });
    }
    if parsed.is_empty() {
        return Err(AppError::unprocessable(
            "PARSE_FAILED",
            "인식된 디스코드 메시지가 0개입니다. 디스코드에서 작성자·시간이 포함된 대화를 복사해 붙여넣어 주세요.",
        ));
    }

    let ext_ref = "paste/default";
    let source_id = if let Some(row) = sqlx::query(
        "SELECT source_id FROM data_sources \
         WHERE team_id = ? AND provider = 'DISCORD' AND external_ref = ?",
    )
    .bind(team_id)
    .bind(ext_ref)
    .fetch_optional(&state.pool)
    .await?
    {
        row.get::<i64, _>("source_id")
    } else {
        sqlx::query(
            "INSERT INTO data_sources (team_id, provider, external_ref, display_name) \
             VALUES (?, 'DISCORD', ?, '디스코드 복붙 대화')",
        )
        .bind(team_id)
        .bind(ext_ref)
        .execute(&state.pool)
        .await?
        .last_insert_id() as i64
    };

    let job_id = job_repo::create_job_if_idle(&state.pool, source_id, "FULL").await?;
    let parsed_count = parsed.len();

    let state_bg = state.clone();
    tokio::spawn(async move {
        let _ = job_repo::mark_running(&state_bg.pool, job_id).await;
        let room_id = format!("discord#paste-{source_id}");
        let ttl = (Utc::now() + chrono::Duration::days(state_bg.cfg.raw_ttl_days)).timestamp();

        let mut minute_seq: HashMap<String, usize> = HashMap::new();
        let mut author_counts: HashMap<String, (String, usize)> = HashMap::new();
        let mut raw_messages = Vec::with_capacity(parsed.len());

        for msg in &parsed {
            let ts_str = msg.at.to_rfc3339();
            let seq = minute_seq.entry(ts_str.clone()).or_insert(0);
            let ts_seq = format!("{ts_str}#{:04}", *seq);
            *seq += 1;

            let author_key = format!(
                "paste:{}",
                hmac_kakao_name(&state_bg.cfg.name_hash_secret, team_id, &msg.author)
            );
            let entry = author_counts
                .entry(author_key.clone())
                .or_insert_with(|| (msg.author.clone(), 0));
            entry.1 += 1;

            let mentions: Vec<String> = msg
                .mentions
                .iter()
                .map(|m| format!("paste:{}", hmac_kakao_name(&state_bg.cfg.name_hash_secret, team_id, m)))
                .collect();

            raw_messages.push(RawMessage {
                room_id: room_id.clone(),
                ts_seq,
                team_id,
                provider: "DISCORD".to_string(),
                author_key,
                text: msg.text.clone(),
                msg_type: "TEXT".to_string(),
                mentions,
                reply_to: None,
                category: None,
                category_source: None,
                ttl,
            });
        }

        if let Err(e) = dynamo::batch_put_new_messages(&state_bg.pool, &room_id, &raw_messages).await {
            let _ = job_repo::mark_failed(&state_bg.pool, job_id, &format!("원문 저장 실패: {e}")).await;
            return;
        }
        let _ = job_repo::update_progress(&state_bg.pool, job_id, parsed_count as i32).await;

        for (author_key, (orig_name, cnt)) in &author_counts {
            let hint = format!("디스코드 복붙 {cnt}개");
            let _ = job_repo::upsert_candidate_if_unmapped(
                &state_bg.pool,
                team_id,
                "DISCORD",
                author_key,
                Some(orig_name),
                Some(&hint),
            )
            .await;
        }

        let _ = job_repo::update_stage(&state_bg.pool, job_id, "메시지 분류 중...").await;
        let _ = llm::classify_room_messages(&state_bg, team_id, &room_id, false).await;
        let _ = job_repo::update_stage(&state_bg.pool, job_id, "집계 및 점수 계산 중...").await;
        let _ = chat_stats::reaggregate_team_chat_stats(&state_bg, team_id).await;
        let _ = scoring::recalc_team_scores(&state_bg.pool, team_id).await;
        let _ = job_repo::mark_done(
            &state_bg.pool,
            job_id,
            parsed_count as i32,
            0,
            None,
            Some(&serde_json::json!({ "parsed_count": parsed_count })),
        )
        .await;
    });

    Ok((
        StatusCode::ACCEPTED,
        Json(PasteRes {
            job_id,
            source_id,
            parsed_count,
        }),
    ))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/discord/invite-url", get(invite_url))
        .route("/discord/callback", get(callback))
        .route("/teams/:id/discord/channels", get(list_channels))
        .route("/teams/:id/discord/fetch", post(fetch_discord))
        .route("/teams/:id/discord/paste", post(paste_discord))
}
