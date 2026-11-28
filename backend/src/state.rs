use std::sync::Arc;

use sqlx::MySqlPool;

use crate::config::Config;

#[derive(Clone)]
#[allow(dead_code)]
pub struct AppState {
    pub pool: MySqlPool,
    pub http: reqwest::Client,
    pub cfg: Arc<Config>,
}

impl AppState {
    pub fn new(pool: MySqlPool, http: reqwest::Client, cfg: Config) -> Self {
        Self {
            pool,
            http,
            cfg: Arc::new(cfg),
        }
    }
}
