pub mod accounts;
pub mod discord;
pub mod github;
pub mod google;
pub mod jobs;
pub mod kakao;
pub mod peer;
pub mod scores;
pub mod sources;
pub mod teams;

use axum::{extract::State, routing::get, Json, Router};
use serde::Serialize;

use crate::{auth, error::AppResult, state::AppState};

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    db: &'static str,
}

async fn health(State(state): State<AppState>) -> AppResult<Json<HealthResponse>> {
    sqlx::query("SELECT 1").execute(&state.pool).await?;
    Ok(Json(HealthResponse {
        status: "ok",
        db: "ok",
    }))
}

pub fn router() -> Router<AppState> {
    let team_routes = teams::router()
        .merge(accounts::router())
        .merge(sources::router());

    Router::new()
        .route("/health", get(health))
        .nest("/auth", auth::router())
        .nest("/teams", team_routes)
        .merge(kakao::router())
        .merge(discord::router())
        .merge(github::router())
        .merge(google::router())
        .merge(jobs::router())
        .merge(scores::router())
}
