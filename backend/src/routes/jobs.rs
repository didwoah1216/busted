use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::Row;

use crate::{
    auth::extractor::{require_member, AuthUser},
    error::{AppError, AppResult},
    state::AppState,
};

#[derive(Serialize)]
struct JobRes {
    job_id: i64,
    source_id: i64,
    provider: String,
    mode: String,
    status: String,
    fetched_count: i32,
    failed_lines: i32,
    message: Option<String>,
    started_at: Option<String>,
    finished_at: Option<String>,
    result: Option<Value>,
}

#[derive(Deserialize)]
struct ListJobsQuery {
    limit: Option<i64>,
}

fn fmt_kst(dt: Option<NaiveDateTime>) -> Option<String> {
    dt.map(|d| format!("{}+09:00", d.format("%Y-%m-%dT%H:%M:%S")))
}

async fn get_job(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(job_id): Path<i64>,
) -> AppResult<Json<JobRes>> {
    let row = sqlx::query(
        "SELECT j.job_id, j.source_id, ds.team_id, ds.provider, j.mode, j.status, \
                j.fetched_count, j.failed_lines, j.message, CAST(j.result_json AS CHAR) AS result_json, \
                j.started_at, j.finished_at \
         FROM collection_jobs j \
         JOIN data_sources ds ON ds.source_id = j.source_id \
         WHERE j.job_id = ?",
    )
    .bind(job_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("작업을 찾을 수 없습니다"))?;

    let team_id: i64 = row.get("team_id");
    require_member(&state.pool, team_id, auth.user_id).await?;

    let result_json: Option<String> = row.get("result_json");
    let result = result_json.and_then(|s| serde_json::from_str(&s).ok());

    Ok(Json(JobRes {
        job_id: row.get("job_id"),
        source_id: row.get("source_id"),
        provider: row.get("provider"),
        mode: row.get("mode"),
        status: row.get("status"),
        fetched_count: row.get("fetched_count"),
        failed_lines: row.get("failed_lines"),
        message: row.get("message"),
        started_at: fmt_kst(row.get("started_at")),
        finished_at: fmt_kst(row.get("finished_at")),
        result,
    }))
}

async fn list_team_jobs(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
    Query(q): Query<ListJobsQuery>,
) -> AppResult<Json<Vec<JobRes>>> {
    require_member(&state.pool, team_id, auth.user_id).await?;
    let limit = q.limit.unwrap_or(20).clamp(1, 100);

    let rows = sqlx::query(
        "SELECT j.job_id, j.source_id, ds.provider, j.mode, j.status, \
                j.fetched_count, j.failed_lines, j.message, CAST(j.result_json AS CHAR) AS result_json, \
                j.started_at, j.finished_at \
         FROM collection_jobs j \
         JOIN data_sources ds ON ds.source_id = j.source_id \
         WHERE ds.team_id = ? \
         ORDER BY j.job_id DESC \
         LIMIT ?",
    )
    .bind(team_id)
    .bind(limit)
    .fetch_all(&state.pool)
    .await?;

    let items = rows
        .into_iter()
        .map(|row| {
            let result_json: Option<String> = row.get("result_json");
            let result = result_json.and_then(|s| serde_json::from_str(&s).ok());
            JobRes {
                job_id: row.get("job_id"),
                source_id: row.get("source_id"),
                provider: row.get("provider"),
                mode: row.get("mode"),
                status: row.get("status"),
                fetched_count: row.get("fetched_count"),
                failed_lines: row.get("failed_lines"),
                message: row.get("message"),
                started_at: fmt_kst(row.get("started_at")),
                finished_at: fmt_kst(row.get("finished_at")),
                result,
            }
        })
        .collect();

    Ok(Json(items))
}

async fn cancel_job(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(job_id): Path<i64>,
) -> AppResult<StatusCode> {
    let row = sqlx::query(
        "SELECT ds.team_id FROM collection_jobs j \
         JOIN data_sources ds ON ds.source_id = j.source_id \
         WHERE j.job_id = ?",
    )
    .bind(job_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("작업을 찾을 수 없습니다"))?;

    let team_id: i64 = row.get("team_id");
    require_member(&state.pool, team_id, auth.user_id).await?;

    sqlx::query(
        "UPDATE collection_jobs \
         SET status = 'FAILED', message = '사용자가 작업을 중단했습니다', finished_at = NOW() \
         WHERE job_id = ? AND status IN ('QUEUED', 'RUNNING')",
    )
    .bind(job_id)
    .execute(&state.pool)
    .await?;

    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/jobs/:jobId", get(get_job))
        .route("/jobs/:jobId/cancel", post(cancel_job))
        .route("/teams/:id/jobs", get(list_team_jobs))
}
