use contrib_backend::{config, routes, state};
use sqlx::mysql::MySqlPoolOptions;
use tower_http::{
    limit::RequestBodyLimitLayer,
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cfg = config::Config::from_env()?;

    let pool = MySqlPoolOptions::new()
        .max_connections(10)
        .connect(&cfg.database_url)
        .await?;

    sqlx::migrate!("./migrations").run(&pool).await?;

    // 이전 실행에서 비정상 종료·재시작으로 고착된 작업을 FAILED로 정리 (409 JOB_RUNNING 영구 잠금 방지)
    let recovered = sqlx::query(
        "UPDATE collection_jobs \
         SET status = 'FAILED', message = '서버 재시작으로 중단됨', finished_at = NOW() \
         WHERE status IN ('QUEUED', 'RUNNING')",
    )
    .execute(&pool)
    .await?
    .rows_affected();
    if recovered > 0 {
        tracing::warn!(recovered, "Recovered stuck collection jobs on startup");
    }

    // TTL 만료된 원문 메시지 자동 정리
    if let Ok(purged) = contrib_backend::dynamo::purge_expired_messages(&pool).await {
        if purged > 0 {
            tracing::info!(purged, "Purged expired raw messages on startup");
        }
    }

    let http = reqwest::Client::builder()
        .user_agent("contrib-eval/0.1")
        .build()?;
    let state = state::AppState::new(pool, http, cfg.clone());

    let app = axum::Router::new()
        .nest("/api", routes::router())
        .fallback_service(
            ServeDir::new(&cfg.static_dir)
                .fallback(ServeFile::new(format!("{}/index.html", cfg.static_dir))),
        )
        .layer(RequestBodyLimitLayer::new(30 * 1024 * 1024)) // 카톡 파일 최대 30MB
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&cfg.bind_addr).await?;
    tracing::info!(bind_addr = %cfg.bind_addr, "Listening");
    axum::serve(listener, app).await?;
    Ok(())
}
