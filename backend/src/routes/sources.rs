use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get},
    Json, Router,
};
use serde::Serialize;
use sqlx::Row;

use crate::{
    auth::extractor::{require_leader, require_member, AuthUser},
    dynamo,
    error::{AppError, AppResult},
    state::AppState,
};

#[derive(Serialize)]
struct LastJobInfo {
    job_id: i64,
    status: String,
    fetched_count: i32,
}

#[derive(Serialize)]
struct SourceItem {
    source_id: i64,
    provider: String,
    external_ref: String,
    display_name: Option<String>,
    last_cursor: Option<String>,
    last_job: Option<LastJobInfo>,
}

async fn list_sources(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
) -> AppResult<Json<Vec<SourceItem>>> {
    require_member(&state.pool, team_id, auth.user_id).await?;

    let rows = sqlx::query(
        "SELECT ds.source_id, ds.provider, ds.external_ref, ds.display_name, ds.last_cursor, \
                j.job_id, j.status, j.fetched_count \
         FROM data_sources ds \
         LEFT JOIN collection_jobs j ON j.job_id = ( \
             SELECT cj.job_id FROM collection_jobs cj \
             WHERE cj.source_id = ds.source_id \
             ORDER BY cj.job_id DESC LIMIT 1 \
         ) \
         WHERE ds.team_id = ? \
         ORDER BY ds.created_at DESC",
    )
    .bind(team_id)
    .fetch_all(&state.pool)
    .await?;

    let items = rows
        .into_iter()
        .map(|r| {
            let job_id: Option<i64> = r.get("job_id");
            let last_job = job_id.map(|jid| LastJobInfo {
                job_id: jid,
                status: r.get::<Option<String>, _>("status").unwrap_or_default(),
                fetched_count: r.get::<Option<i32>, _>("fetched_count").unwrap_or(0),
            });
            SourceItem {
                source_id: r.get("source_id"),
                provider: r.get("provider"),
                external_ref: r.get("external_ref"),
                display_name: r.get("display_name"),
                last_cursor: r.get("last_cursor"),
                last_job,
            }
        })
        .collect();

    Ok(Json(items))
}

async fn delete_source(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((team_id, source_id)): Path<(i64, i64)>,
) -> AppResult<StatusCode> {
    require_leader(&state.pool, team_id, auth.user_id).await?;

    let row = sqlx::query(
        "SELECT provider, external_ref FROM data_sources WHERE source_id = ? AND team_id = ?",
    )
    .bind(source_id)
    .bind(team_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("데이터 소스를 찾을 수 없습니다"))?;

    let provider: String = row.get("provider");
    let external_ref: String = row.get("external_ref");

    let room_id = match provider.as_str() {
        "KAKAO" => Some(format!("kakao#{team_id}#{source_id}")),
        "DISCORD" => external_ref
            .split_once('/')
            .map(|(_, ch)| format!("discord#{ch}")),
        _ => None,
    };

    if let Some(rid) = room_id {
        if let Err(e) = dynamo::delete_room_messages(&state.pool, &rid).await {
            tracing::warn!(error = %e, room_id = %rid, "Failed to delete room raw messages");
        }
    }

    sqlx::query("DELETE FROM data_sources WHERE source_id = ? AND team_id = ?")
        .bind(source_id)
        .bind(team_id)
        .execute(&state.pool)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/:id/sources", get(list_sources))
        .route("/:id/sources/:sid", delete(delete_source))
}
