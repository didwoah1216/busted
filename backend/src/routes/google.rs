use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Redirect,
    routing::{get, post},
    Json, Router,
};
use chrono::{FixedOffset, Utc};
use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::{
    auth::{
        extractor::{require_all_consented, require_member, AuthUser},
        jwt::{encrypt_token, sign_oauth_state, verify_oauth_state},
    },
    collectors::drive,
    error::{AppError, AppResult},
    repo::jobs as job_repo,
    state::AppState,
};

#[derive(Deserialize)]
struct AuthQuery {
    team: i64,
}

#[derive(Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct GoogleTokenRes {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
}

#[derive(Deserialize)]
struct GoogleUserInfo {
    sub: String,
    email: Option<String>,
    name: Option<String>,
}

#[derive(Deserialize)]
struct DriveSyncReq {
    folder_id: String,
    #[serde(default = "default_mode")]
    mode: String,
}

fn default_mode() -> String {
    "FULL".to_string()
}

#[derive(Serialize)]
struct DriveSyncRes {
    job_id: i64,
    source_id: i64,
}

async fn google_auth(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<AuthQuery>,
) -> AppResult<Redirect> {
    require_member(&state.pool, q.team, auth.user_id).await?;
    let client_id = state
        .cfg
        .google_client_id
        .as_deref()
        .ok_or_else(|| AppError::upstream("GOOGLE_CLIENT_ID가 설정되지 않았습니다"))?;
    let signed_state = sign_oauth_state(q.team, auth.user_id, &state.cfg.state_secret)?;
    let url = reqwest::Url::parse_with_params(
        "https://accounts.google.com/o/oauth2/v2/auth",
        &[
            ("client_id", client_id),
            ("redirect_uri", state.cfg.google_redirect_uri.as_str()),
            ("response_type", "code"),
            (
                "scope",
                "openid email https://www.googleapis.com/auth/drive.activity.readonly",
            ),
            ("access_type", "offline"),
            ("prompt", "consent"),
            ("state", signed_state.as_str()),
        ],
    )
    .map_err(|e| AppError::internal(format!("URL 생성 실패: {e}")))?;

    Ok(Redirect::temporary(url.as_str()))
}

async fn google_link(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<AuthQuery>,
) -> AppResult<Redirect> {
    require_member(&state.pool, q.team, auth.user_id).await?;
    let client_id = state
        .cfg
        .google_client_id
        .as_deref()
        .ok_or_else(|| AppError::upstream("GOOGLE_CLIENT_ID가 설정되지 않았습니다"))?;
    let signed_state = sign_oauth_state(q.team, auth.user_id, &state.cfg.state_secret)?;
    let url = reqwest::Url::parse_with_params(
        "https://accounts.google.com/o/oauth2/v2/auth",
        &[
            ("client_id", client_id),
            ("redirect_uri", state.cfg.google_redirect_uri.as_str()),
            ("response_type", "code"),
            ("scope", "openid email"),
            ("state", signed_state.as_str()),
        ],
    )
    .map_err(|e| AppError::internal(format!("URL 생성 실패: {e}")))?;

    Ok(Redirect::temporary(url.as_str()))
}

async fn google_callback(
    State(state): State<AppState>,
    Query(q): Query<CallbackQuery>,
) -> Redirect {
    let fe = state.cfg.frontend_url.trim_end_matches('/');
    let Some(state_str) = q.state.as_deref() else {
        return Redirect::temporary(&format!("{fe}/teams?google=error&reason=state"));
    };
    let Ok((team_id, user_id)) = verify_oauth_state(state_str, &state.cfg.state_secret) else {
        return Redirect::temporary(&format!("{fe}/teams?google=error&reason=state"));
    };
    if q.error.is_some() {
        return Redirect::temporary(&format!(
            "{fe}/teams/{team_id}/connect?google=error&reason=denied"
        ));
    }
    let Some(code) = q.code.as_deref() else {
        return Redirect::temporary(&format!(
            "{fe}/teams/{team_id}/connect?google=error&reason=code"
        ));
    };

    let (Some(client_id), Some(client_secret)) = (
        state.cfg.google_client_id.as_deref(),
        state.cfg.google_client_secret.as_deref(),
    ) else {
        return Redirect::temporary(&format!(
            "{fe}/teams/{team_id}/connect?google=error&reason=config"
        ));
    };

    let token_res = state
        .http
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("code", code),
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("redirect_uri", state.cfg.google_redirect_uri.as_str()),
            ("grant_type", "authorization_code"),
        ])
        .send()
        .await;

    let Ok(res) = token_res else {
        return Redirect::temporary(&format!(
            "{fe}/teams/{team_id}/connect?google=error&reason=token"
        ));
    };
    let Ok(tok) = res.json::<GoogleTokenRes>().await else {
        return Redirect::temporary(&format!(
            "{fe}/teams/{team_id}/connect?google=error&reason=token"
        ));
    };

    // 본인 people/<sub> 자동 매핑 시도
    if let Ok(uinfo_res) = state
        .http
        .get("https://openidconnect.googleapis.com/v1/userinfo")
        .bearer_auth(&tok.access_token)
        .send()
        .await
    {
        if let Ok(uinfo) = uinfo_res.json::<GoogleUserInfo>().await {
            let ext_key = format!("people/{}", uinfo.sub);
            let ext_name = uinfo.name.or(uinfo.email);
            let _ = sqlx::query(
                "INSERT INTO external_accounts (user_id, provider, external_key, external_name) \
                 VALUES (?, 'GOOGLE', ?, ?) \
                 ON DUPLICATE KEY UPDATE external_name = COALESCE(VALUES(external_name), external_name)",
            )
            .bind(user_id)
            .bind(&ext_key)
            .bind(&ext_name)
            .execute(&state.pool)
            .await;
        }
    }

    // refresh_token이 있으면 암호화해 oauth_tokens 저장
    if let Some(ref rt) = tok.refresh_token {
        let Ok(rt_enc) = encrypt_token(&state.cfg.token_enc_key, rt) else {
            return Redirect::temporary(&format!(
                "{fe}/teams/{team_id}/connect?google=error&reason=encrypt"
            ));
        };
        let at_enc = encrypt_token(&state.cfg.token_enc_key, &tok.access_token).ok();
        let kst = FixedOffset::east_opt(9 * 3600).unwrap();
        let expires_at = (Utc::now() + chrono::Duration::seconds(tok.expires_in.unwrap_or(3500)))
            .with_timezone(&kst)
            .naive_local();

        let _ = sqlx::query(
            "INSERT INTO oauth_tokens (team_id, provider, granted_by, refresh_token_enc, access_token_enc, expires_at) \
             VALUES (?, 'GOOGLE', ?, ?, ?, ?) \
             ON DUPLICATE KEY UPDATE \
               granted_by = VALUES(granted_by), \
               refresh_token_enc = VALUES(refresh_token_enc), \
               access_token_enc = VALUES(access_token_enc), \
               expires_at = VALUES(expires_at)",
        )
        .bind(team_id)
        .bind(user_id)
        .bind(rt_enc)
        .bind(at_enc)
        .bind(expires_at)
        .execute(&state.pool)
        .await;
    }

    Redirect::temporary(&format!("{fe}/teams/{team_id}/connect?google=ok"))
}

async fn sync_drive(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
    Json(req): Json<DriveSyncReq>,
) -> AppResult<(StatusCode, Json<DriveSyncRes>)> {
    require_member(&state.pool, team_id, auth.user_id).await?;
    require_all_consented(&state.pool, team_id).await?;

    let raw_folder = req.folder_id.trim();
    let folder_id = if let Some(pos) = raw_folder.find("/folders/") {
        let after = &raw_folder[(pos + "/folders/".len())..];
        after
            .split(&['?', '/', '#'][..])
            .next()
            .unwrap_or("")
            .trim()
            .to_string()
    } else {
        raw_folder.to_string()
    };
    if folder_id.is_empty() {
        return Err(AppError::validation("구글 드라이브 폴더 링크 또는 폴더 ID를 입력해 주세요"));
    }
    let mode = req.mode.to_uppercase();
    if mode != "FULL" && mode != "INCREMENTAL" {
        return Err(AppError::validation("mode는 FULL 또는 INCREMENTAL이어야 합니다"));
    }

    let has_token = sqlx::query(
        "SELECT team_id FROM oauth_tokens WHERE team_id = ? AND provider = 'GOOGLE'",
    )
    .bind(team_id)
    .fetch_optional(&state.pool)
    .await?;
    if has_token.is_none() {
        return Err(AppError::conflict(
            "GOOGLE_NOT_CONNECTED",
            "구글 계정이 연결되어 있지 않습니다. 먼저 구글 로그인을 진행해 주세요.",
        ));
    }

    let (source_id, last_cursor) = if let Some(row) = sqlx::query(
        "SELECT source_id, last_cursor FROM data_sources \
         WHERE team_id = ? AND provider = 'GOOGLE_DRIVE' AND external_ref = ?",
    )
    .bind(team_id)
    .bind(&folder_id)
    .fetch_optional(&state.pool)
    .await?
    {
        (
            row.get::<i64, _>("source_id"),
            row.get::<Option<String>, _>("last_cursor"),
        )
    } else {
        let sid = sqlx::query(
            "INSERT INTO data_sources (team_id, provider, external_ref, display_name) \
             VALUES (?, 'GOOGLE_DRIVE', ?, ?)",
        )
        .bind(team_id)
        .bind(&folder_id)
        .bind(format!("Drive/{folder_id}"))
        .execute(&state.pool)
        .await?
        .last_insert_id() as i64;
        (sid, None)
    };

    let job_id = job_repo::create_job_if_idle(&state.pool, source_id, &mode).await?;

    let state_bg = state.clone();
    tokio::spawn(async move {
        drive::run_drive_sync(
            state_bg,
            team_id,
            source_id,
            job_id,
            folder_id,
            mode,
            last_cursor,
        )
        .await;
    });

    Ok((
        StatusCode::ACCEPTED,
        Json(DriveSyncRes { job_id, source_id }),
    ))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/google/auth", get(google_auth))
        .route("/google/link", get(google_link))
        .route("/google/callback", get(google_callback))
        .route("/teams/:id/drive/sync", post(sync_drive))
}
