use axum::{async_trait, extract::FromRequestParts, http::request::Parts};
use axum_extra::extract::CookieJar;
use chrono::NaiveDateTime;
use sqlx::{MySqlPool, Row};

use crate::{
    auth::jwt::verify_token,
    error::{AppError, AppResult},
    state::AppState,
};

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub user_id: i64,
}

#[async_trait]
impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let jar = CookieJar::from_headers(&parts.headers);
        let token = jar
            .get("token")
            .map(|c| c.value())
            .ok_or_else(|| AppError::unauthorized("로그인이 필요합니다"))?;
        let claims = verify_token(token, &state.cfg.jwt_secret)?;
        Ok(AuthUser {
            user_id: claims.sub,
        })
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct TeamMemberCtx {
    pub member_id: i64,
    pub team_id: i64,
    pub user_id: i64,
    pub role: String,
    pub consent_at: Option<NaiveDateTime>,
}

pub async fn require_member(
    pool: &MySqlPool,
    team_id: i64,
    user_id: i64,
) -> AppResult<TeamMemberCtx> {
    let row = sqlx::query(
        "SELECT member_id, team_id, user_id, role, consent_at \
         FROM team_members WHERE team_id = ? AND user_id = ?",
    )
    .bind(team_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::forbidden("이 팀의 팀원이 아닙니다"))?;

    Ok(TeamMemberCtx {
        member_id: row.get("member_id"),
        team_id: row.get("team_id"),
        user_id: row.get("user_id"),
        role: row.get("role"),
        consent_at: row.get("consent_at"),
    })
}

pub async fn require_leader(
    pool: &MySqlPool,
    team_id: i64,
    user_id: i64,
) -> AppResult<TeamMemberCtx> {
    let ctx = require_member(pool, team_id, user_id).await?;
    if ctx.role != "LEADER" {
        return Err(AppError::forbidden("팀장만 수행할 수 있는 작업입니다"));
    }
    Ok(ctx)
}

pub async fn require_all_consented(pool: &MySqlPool, team_id: i64) -> AppResult<()> {
    // 1인 대표 수집 지원: 팀 내 최소 1명(팀장 등)이 동의했으면 수집 허용
    let row = sqlx::query(
        "SELECT COUNT(*) AS consented \
         FROM team_members WHERE team_id = ? AND consent_at IS NOT NULL",
    )
    .bind(team_id)
    .fetch_one(pool)
    .await?;
    let consented: i64 = row.get("consented");
    if consented == 0 {
        return Err(AppError::conflict(
            "CONSENT_REQUIRED",
            "데이터 수집을 시작하려면 먼저 수집 동의가 필요합니다",
        ));
    }
    Ok(())
}
