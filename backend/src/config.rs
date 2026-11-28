use std::env;

use anyhow::{Context, Result};

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Config {
    // 서버
    pub bind_addr: String,
    pub public_base_url: String,
    pub frontend_url: String,
    pub static_dir: String,

    // 보안
    pub jwt_secret: String,
    pub state_secret: String,
    pub name_hash_secret: String,
    pub token_enc_key: String,

    // RDS MySQL
    pub database_url: String,

    // DynamoDB
    pub aws_region: String,
    pub dynamo_table: String,
    pub raw_ttl_days: i64,

    // Discord
    pub discord_client_id: Option<String>,
    pub discord_bot_token: Option<String>,
    pub discord_redirect_uri: String,

    // GitHub
    pub github_token: Option<String>,

    // Google
    pub google_client_id: Option<String>,
    pub google_client_secret: Option<String>,
    pub google_redirect_uri: String,

    // LLM
    pub llm_base_url: String,
    pub llm_api_key: Option<String>,
    pub llm_model: Option<String>,
    pub llm_batch_size: usize,
    pub llm_monthly_msg_limit: i32,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let database_url =
            env::var("DATABASE_URL").context("DATABASE_URL 환경변수가 필요합니다")?;

        Ok(Self {
            bind_addr: env_or("BIND_ADDR", "0.0.0.0:8080"),
            public_base_url: env_or("PUBLIC_BASE_URL", "http://localhost:8080"),
            frontend_url: env_or("FRONTEND_URL", "http://localhost:5173"),
            static_dir: env_or("STATIC_DIR", "../frontend/dist"),

            jwt_secret: env::var("JWT_SECRET").unwrap_or_default(),
            state_secret: env::var("STATE_SECRET").unwrap_or_default(),
            name_hash_secret: env::var("NAME_HASH_SECRET").unwrap_or_default(),
            token_enc_key: env::var("TOKEN_ENC_KEY").unwrap_or_default(),

            database_url,

            aws_region: env_or("AWS_REGION", "ap-northeast-2"),
            dynamo_table: env_or("DYNAMO_TABLE", "raw_messages"),
            raw_ttl_days: env_parse_or("RAW_TTL_DAYS", 120),

            discord_client_id: env_opt("DISCORD_CLIENT_ID"),
            discord_bot_token: env_opt("DISCORD_BOT_TOKEN"),
            discord_redirect_uri: env_or(
                "DISCORD_REDIRECT_URI",
                "http://localhost:8080/api/discord/callback",
            ),

            github_token: env_opt("GITHUB_TOKEN"),

            google_client_id: env_opt("GOOGLE_CLIENT_ID"),
            google_client_secret: env_opt("GOOGLE_CLIENT_SECRET"),
            google_redirect_uri: env_or(
                "GOOGLE_REDIRECT_URI",
                "http://localhost:8080/api/google/callback",
            ),

            llm_base_url: env_or("LLM_BASE_URL", "https://api.openai.com/v1"),
            llm_api_key: env_opt("LLM_API_KEY"),
            llm_model: env_opt("LLM_MODEL"),
            llm_batch_size: env_parse_or("LLM_BATCH_SIZE", 80),
            llm_monthly_msg_limit: env_parse_or("LLM_MONTHLY_MSG_LIMIT", 20000),
        })
    }
}

fn env_or(key: &str, default: &str) -> String {
    env::var(key)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| default.to_string())
}

fn env_opt(key: &str) -> Option<String> {
    env::var(key).ok().filter(|v| !v.trim().is_empty())
}

fn env_parse_or<T: std::str::FromStr>(key: &str, default: T) -> T {
    env::var(key)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}
