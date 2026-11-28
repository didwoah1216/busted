use serde_json::Value;
use sqlx::{MySqlPool, Row};

use crate::error::{AppError, AppResult};

/// 같은 source_id에 QUEUED/RUNNING 작업이 있으면 409 JOB_RUNNING 반환, 없으면 QUEUED 행 생성
pub async fn create_job_if_idle(
    pool: &MySqlPool,
    source_id: i64,
    mode: &str,
) -> AppResult<i64> {
    let running = sqlx::query(
        "SELECT job_id FROM collection_jobs \
         WHERE source_id = ? AND status IN ('QUEUED', 'RUNNING') LIMIT 1",
    )
    .bind(source_id)
    .fetch_optional(pool)
    .await?;

    if running.is_some() {
        return Err(AppError::conflict(
            "JOB_RUNNING",
            "이미 이 데이터 소스에서 수집 작업이 실행 중입니다",
        ));
    }

    let job_id = sqlx::query(
        "INSERT INTO collection_jobs (source_id, mode, status) VALUES (?, ?, 'QUEUED')",
    )
    .bind(source_id)
    .bind(mode)
    .execute(pool)
    .await?
    .last_insert_id() as i64;

    Ok(job_id)
}

pub async fn mark_running(pool: &MySqlPool, job_id: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE collection_jobs SET status = 'RUNNING', started_at = NOW() WHERE job_id = ?",
    )
    .bind(job_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn update_progress(
    pool: &MySqlPool,
    job_id: i64,
    fetched_count: i32,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE collection_jobs SET fetched_count = ? WHERE job_id = ?")
        .bind(fetched_count)
        .bind(job_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn update_stage(
    pool: &MySqlPool,
    job_id: i64,
    message: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE collection_jobs SET message = ? WHERE job_id = ? AND status = 'RUNNING'")
        .bind(message)
        .bind(job_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn is_cancelled(pool: &MySqlPool, job_id: i64) -> bool {
    sqlx::query("SELECT status FROM collection_jobs WHERE job_id = ?")
        .bind(job_id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .map(|r| r.get::<String, _>("status") != "RUNNING")
        .unwrap_or(false)
}

pub async fn mark_done(
    pool: &MySqlPool,
    job_id: i64,
    fetched_count: i32,
    failed_lines: i32,
    message: Option<&str>,
    result_json: Option<&Value>,
) -> Result<(), sqlx::Error> {
    let result_str = result_json.map(|v| v.to_string());
    sqlx::query(
        "UPDATE collection_jobs \
         SET status = 'DONE', fetched_count = ?, failed_lines = ?, message = ?, \
             result_json = ?, finished_at = NOW() \
         WHERE job_id = ?",
    )
    .bind(fetched_count)
    .bind(failed_lines)
    .bind(message)
    .bind(result_str)
    .bind(job_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn mark_failed(
    pool: &MySqlPool,
    job_id: i64,
    message: &str,
) -> Result<(), sqlx::Error> {
    let truncated: String = message.chars().take(480).collect();
    sqlx::query(
        "UPDATE collection_jobs \
         SET status = 'FAILED', message = ?, finished_at = NOW() \
         WHERE job_id = ?",
    )
    .bind(truncated)
    .bind(job_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// 매핑 대기 후보 등록 (이미 external_accounts에 연결되어 있으면 건너뜀)
pub async fn upsert_candidate_if_unmapped(
    pool: &MySqlPool,
    team_id: i64,
    provider: &str,
    external_key: &str,
    external_name: Option<&str>,
    hint: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let mapped = sqlx::query(
        "SELECT ea.account_id \
         FROM external_accounts ea \
         JOIN team_members tm ON tm.user_id = ea.user_id \
         WHERE tm.team_id = ? AND ea.provider = ? AND ea.external_key = ? LIMIT 1",
    )
    .bind(team_id)
    .bind(provider)
    .bind(external_key)
    .fetch_optional(pool)
    .await?;

    if mapped.is_some() {
        return Ok(false);
    }

    sqlx::query(
        "INSERT INTO identity_candidates (team_id, provider, external_key, external_name, hint) \
         VALUES (?, ?, ?, ?, ?) \
         ON DUPLICATE KEY UPDATE \
           external_name = COALESCE(VALUES(external_name), external_name), \
           hint = COALESCE(VALUES(hint), hint)",
    )
    .bind(team_id)
    .bind(provider)
    .bind(external_key)
    .bind(external_name)
    .bind(hint)
    .execute(pool)
    .await?;
    Ok(true)
}

/// 팀 내 provider별 external_key → member_id 매핑 조회
pub async fn get_member_map(
    pool: &MySqlPool,
    team_id: i64,
    provider: &str,
) -> Result<std::collections::HashMap<String, i64>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT ea.external_key, tm.member_id \
         FROM external_accounts ea \
         JOIN team_members tm ON tm.user_id = ea.user_id \
         WHERE tm.team_id = ? AND ea.provider = ?",
    )
    .bind(team_id)
    .bind(provider)
    .fetch_all(pool)
    .await?;

    let mut map = std::collections::HashMap::new();
    for r in rows {
        let key: String = r.get("external_key");
        let mid: i64 = r.get("member_id");
        map.insert(key, mid);
    }
    Ok(map)
}
