use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::{
    analysis::{chat_stats, scoring},
    auth::extractor::{require_member, AuthUser},
    error::{AppError, AppResult},
    state::AppState,
};

#[derive(Serialize)]
struct MappedAccount {
    account_id: i64,
    member_id: i64,
    provider: String,
    external_key: String,
    external_name: Option<String>,
}

#[derive(Serialize)]
struct CandidateAccount {
    provider: String,
    external_key: String,
    external_name: Option<String>,
    hint: Option<String>,
}

#[derive(Serialize)]
struct AccountsRes {
    mapped: Vec<MappedAccount>,
    candidates: Vec<CandidateAccount>,
}

#[derive(Deserialize)]
struct LinkItem {
    provider: String,
    external_key: String,
    external_name: Option<String>,
    member_id: i64,
}

#[derive(Deserialize)]
struct UpdateAccountsReq {
    links: Vec<LinkItem>,
}

#[derive(Serialize)]
struct UpdateAccountsRes {
    updated: usize,
}

async fn get_accounts(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
) -> AppResult<Json<AccountsRes>> {
    require_member(&state.pool, team_id, auth.user_id).await?;

    let mapped_rows = sqlx::query(
        "SELECT ea.account_id, tm.member_id, ea.provider, ea.external_key, ea.external_name \
         FROM external_accounts ea \
         JOIN team_members tm ON tm.user_id = ea.user_id \
         WHERE tm.team_id = ? \
         ORDER BY ea.provider, tm.member_id",
    )
    .bind(team_id)
    .fetch_all(&state.pool)
    .await?;

    let mapped = mapped_rows
        .into_iter()
        .map(|r| MappedAccount {
            account_id: r.get("account_id"),
            member_id: r.get("member_id"),
            provider: r.get("provider"),
            external_key: r.get("external_key"),
            external_name: r.get("external_name"),
        })
        .collect();

    let cand_rows = sqlx::query(
        "SELECT provider, external_key, external_name, hint \
         FROM identity_candidates \
         WHERE team_id = ? \
         ORDER BY first_seen DESC",
    )
    .bind(team_id)
    .fetch_all(&state.pool)
    .await?;

    let candidates = cand_rows
        .into_iter()
        .map(|r| CandidateAccount {
            provider: r.get("provider"),
            external_key: r.get("external_key"),
            external_name: r.get("external_name"),
            hint: r.get("hint"),
        })
        .collect();

    Ok(Json(AccountsRes { mapped, candidates }))
}

async fn update_accounts(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
    Json(req): Json<UpdateAccountsReq>,
) -> AppResult<Json<UpdateAccountsRes>> {
    let me = require_member(&state.pool, team_id, auth.user_id).await?;

    let mut tx = state.pool.begin().await?;
    let mut updated = 0usize;

    for link in &req.links {
        let provider = link.provider.trim().to_uppercase();
        if !matches!(
            provider.as_str(),
            "KAKAO" | "DISCORD" | "GITHUB" | "GOOGLE"
        ) {
            return Err(AppError::validation("지원하지 않는 provider입니다"));
        }

        // 팀장이 아니면 본인 member_id만 매핑 가능
        if me.role != "LEADER" && link.member_id != me.member_id {
            return Err(AppError::forbidden(
                "팀원 본인의 계정만 연결할 수 있습니다",
            ));
        }

        let member_row = sqlx::query(
            "SELECT user_id FROM team_members WHERE member_id = ? AND team_id = ?",
        )
        .bind(link.member_id)
        .bind(team_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::not_found("대상 팀원을 찾을 수 없습니다"))?;
        let target_user_id: i64 = member_row.get("user_id");

        // 이미 다른 사용자에 연결되어 있는지 확인
        if let Some(existing) = sqlx::query(
            "SELECT user_id FROM external_accounts WHERE provider = ? AND external_key = ?",
        )
        .bind(&provider)
        .bind(&link.external_key)
        .fetch_optional(&mut *tx)
        .await?
        {
            let existing_uid: i64 = existing.get("user_id");
            if existing_uid != target_user_id {
                return Err(AppError::conflict(
                    "CONFLICT",
                    "해당 외부 계정이 이미 다른 팀원에 연결되어 있습니다",
                ));
            }
        }

        // candidate에서 external_name 가져오기 (요청에 없을 경우)
        let ext_name = match &link.external_name {
            Some(n) => Some(n.clone()),
            None => sqlx::query(
                "SELECT external_name FROM identity_candidates \
                 WHERE team_id = ? AND provider = ? AND external_key = ?",
            )
            .bind(team_id)
            .bind(&provider)
            .bind(&link.external_key)
            .fetch_optional(&mut *tx)
            .await?
            .and_then(|r| r.get::<Option<String>, _>("external_name")),
        };

        sqlx::query(
            "INSERT INTO external_accounts (user_id, provider, external_key, external_name) \
             VALUES (?, ?, ?, ?) \
             ON DUPLICATE KEY UPDATE external_name = COALESCE(VALUES(external_name), external_name)",
        )
        .bind(target_user_id)
        .bind(&provider)
        .bind(&link.external_key)
        .bind(&ext_name)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "DELETE FROM identity_candidates \
             WHERE team_id = ? AND provider = ? AND external_key = ?",
        )
        .bind(team_id)
        .bind(&provider)
        .bind(&link.external_key)
        .execute(&mut *tx)
        .await?;

        // 원천 데이터 member_id 백필 (팀 source_id 범위 한정)
        if provider == "GITHUB" {
            sqlx::query(
                "UPDATE git_commits gc \
                 JOIN data_sources ds ON ds.source_id = gc.source_id \
                 SET gc.member_id = ? \
                 WHERE ds.team_id = ? AND gc.author_key = ?",
            )
            .bind(link.member_id)
            .bind(team_id)
            .bind(&link.external_key)
            .execute(&mut *tx)
            .await?;
        } else if provider == "GOOGLE" {
            sqlx::query(
                "UPDATE drive_activities da \
                 JOIN data_sources ds ON ds.source_id = da.source_id \
                 SET da.member_id = ? \
                 WHERE ds.team_id = ? AND da.actor_key = ?",
            )
            .bind(link.member_id)
            .bind(team_id)
            .bind(&link.external_key)
            .execute(&mut *tx)
            .await?;
        }

        updated += 1;
    }

    tx.commit().await?;

    // GitHub 매핑 변경 시 git_commits 기준으로 git_daily_stats 즉시 재집계
    if req.links.iter().any(|l| l.provider.eq_ignore_ascii_case("GITHUB")) {
        if let Err(e) = rebuild_team_git_daily_stats(&state.pool, team_id).await {
            tracing::warn!(error = %e, team_id, "Git daily stats rebuild after mapping failed");
        }
    }

    // LLM 재호출 없이 분류 결과로 chat_message_stats 재집계 + 점수 재계산
    if let Err(e) = chat_stats::reaggregate_team_chat_stats(&state, team_id).await {
        tracing::warn!(error = %e, team_id, "Chat stats reaggregation after mapping failed");
    }
    if let Err(e) = scoring::recalc_team_scores(&state.pool, team_id).await {
        tracing::warn!(error = %e, team_id, "Score recalculation after mapping failed");
    }

    Ok(Json(UpdateAccountsRes { updated }))
}

async fn rebuild_team_git_daily_stats(
    pool: &sqlx::MySqlPool,
    team_id: i64,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "DELETE g FROM git_daily_stats g \
         JOIN data_sources ds ON ds.source_id = g.source_id \
         WHERE ds.team_id = ?",
    )
    .bind(team_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO git_daily_stats (source_id, member_id, stat_date, commits, lines_added, lines_deleted, prs, issues, reviews) \
         SELECT gc.source_id, gc.member_id, DATE(gc.committed_at), \
                COUNT(*), SUM(gc.lines_added), SUM(gc.lines_deleted), 0, 0, 0 \
         FROM git_commits gc \
         JOIN data_sources ds ON ds.source_id = gc.source_id \
         WHERE ds.team_id = ? AND gc.excluded = FALSE AND gc.member_id IS NOT NULL \
         GROUP BY gc.source_id, gc.member_id, DATE(gc.committed_at)",
    )
    .bind(team_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn unlink_account(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((team_id, account_id)): Path<(i64, i64)>,
) -> AppResult<StatusCode> {
    let me = require_member(&state.pool, team_id, auth.user_id).await?;

    let row = sqlx::query(
        "SELECT ea.account_id, ea.provider, ea.external_key, ea.external_name, tm.member_id \
         FROM external_accounts ea \
         JOIN team_members tm ON tm.user_id = ea.user_id \
         WHERE tm.team_id = ? AND ea.account_id = ?",
    )
    .bind(team_id)
    .bind(account_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("연결된 외부 계정을 찾을 수 없습니다"))?;

    let member_id: i64 = row.get("member_id");
    if me.role != "LEADER" && member_id != me.member_id {
        return Err(AppError::forbidden("본인의 계정 연결만 해제할 수 있습니다"));
    }

    let provider: String = row.get("provider");
    let external_key: String = row.get("external_key");
    let external_name: Option<String> = row.get("external_name");

    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM external_accounts WHERE account_id = ?")
        .bind(account_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query(
        "INSERT IGNORE INTO identity_candidates (team_id, provider, external_key, external_name, hint) \
         VALUES (?, ?, ?, ?, '연결 해제됨')",
    )
    .bind(team_id)
    .bind(&provider)
    .bind(&external_key)
    .bind(&external_name)
    .execute(&mut *tx)
    .await?;

    if provider == "GITHUB" {
        sqlx::query(
            "UPDATE git_commits gc \
             JOIN data_sources ds ON ds.source_id = gc.source_id \
             SET gc.member_id = NULL \
             WHERE ds.team_id = ? AND gc.author_key = ?",
        )
        .bind(team_id)
        .bind(&external_key)
        .execute(&mut *tx)
        .await?;
    } else if provider == "GOOGLE" {
        sqlx::query(
            "UPDATE drive_activities da \
             JOIN data_sources ds ON ds.source_id = da.source_id \
             SET da.member_id = NULL \
             WHERE ds.team_id = ? AND da.actor_key = ?",
        )
        .bind(team_id)
        .bind(&external_key)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;

    if provider == "GITHUB" {
        let _ = rebuild_team_git_daily_stats(&state.pool, team_id).await;
    }
    let _ = chat_stats::reaggregate_team_chat_stats(&state, team_id).await;
    let _ = scoring::recalc_team_scores(&state.pool, team_id).await;

    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/:id/accounts", get(get_accounts).put(update_accounts))
        .route("/:id/accounts/:aid", delete(unlink_account))
}
