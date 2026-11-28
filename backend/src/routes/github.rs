use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::post,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::{
    auth::extractor::{require_all_consented, require_member, AuthUser},
    collectors::github,
    error::{AppError, AppResult},
    repo::jobs as job_repo,
    state::AppState,
};

#[derive(Deserialize)]
struct SyncReq {
    repo: Option<String>,
    #[serde(default = "default_mode")]
    mode: String,
}

fn default_mode() -> String {
    "FULL".to_string()
}

#[derive(Serialize)]
struct SyncRes {
    job_id: i64,
    source_id: i64,
}

async fn sync_github(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
    Json(req): Json<SyncReq>,
) -> AppResult<(StatusCode, Json<SyncRes>)> {
    require_member(&state.pool, team_id, auth.user_id).await?;
    require_all_consented(&state.pool, team_id).await?;

    let mode = req.mode.to_uppercase();
    if mode != "FULL" && mode != "INCREMENTAL" {
        return Err(AppError::validation("mode는 FULL 또는 INCREMENTAL이어야 합니다"));
    }

    let (source_id, repo_name, last_cursor) = if let Some(ref raw_repo) = req.repo {
        let normalized = raw_repo
            .trim()
            .trim_start_matches("https://github.com/")
            .trim_start_matches("http://github.com/")
            .trim_start_matches("git@github.com:")
            .trim_end_matches('/')
            .trim_end_matches(".git");
        let parts: Vec<&str> = normalized.split('/').collect();
        if parts.len() < 2 || parts[0].is_empty() || parts[1].is_empty() {
            return Err(AppError::validation(
                "GitHub 링크(https://github.com/owner/repo) 또는 owner/repo 형식으로 입력해 주세요",
            ));
        }
        let repo = format!("{}/{}", parts[0], parts[1]);

        if let Some(row) = sqlx::query(
            "SELECT source_id, last_cursor FROM data_sources \
             WHERE team_id = ? AND provider = 'GITHUB' AND external_ref = ?",
        )
        .bind(team_id)
        .bind(&repo)
        .fetch_optional(&state.pool)
        .await?
        {
            (
                row.get::<i64, _>("source_id"),
                repo,
                row.get::<Option<String>, _>("last_cursor"),
            )
        } else {
            let sid = sqlx::query(
                "INSERT INTO data_sources (team_id, provider, external_ref, display_name) \
                 VALUES (?, 'GITHUB', ?, ?)",
            )
            .bind(team_id)
            .bind(&repo)
            .bind(&repo)
            .execute(&state.pool)
            .await?
            .last_insert_id() as i64;
            (sid, repo, None)
        }
    } else {
        let row = sqlx::query(
            "SELECT source_id, external_ref, last_cursor FROM data_sources \
             WHERE team_id = ? AND provider = 'GITHUB' \
             ORDER BY source_id DESC LIMIT 1",
        )
        .bind(team_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::validation("처음 수집 시 repo(owner/repo-name)를 입력해 주세요"))?;
        (
            row.get::<i64, _>("source_id"),
            row.get::<String, _>("external_ref"),
            row.get::<Option<String>, _>("last_cursor"),
        )
    };

    let job_id = job_repo::create_job_if_idle(&state.pool, source_id, &mode).await?;

    let state_bg = state.clone();
    tokio::spawn(async move {
        github::run_github_sync(
            state_bg,
            team_id,
            source_id,
            job_id,
            repo_name,
            mode,
            last_cursor,
        )
        .await;
    });

    Ok((StatusCode::ACCEPTED, Json(SyncRes { job_id, source_id })))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/teams/:id/github/sync", post(sync_github))
}
