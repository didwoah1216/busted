use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post, put},
    Json, Router,
};
use chrono::NaiveDate;
use rand::{distributions::Alphanumeric, Rng};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::{
    auth::extractor::{require_leader, require_member, AuthUser},
    dynamo,
    error::{AppError, AppResult},
    state::AppState,
};

#[derive(Deserialize)]
struct CreateTeamReq {
    name: String,
    course_code: Option<String>,
}

#[derive(Serialize)]
struct CreateTeamRes {
    team_id: i64,
    name: String,
    role: &'static str,
}

#[derive(Serialize)]
struct TeamListItem {
    team_id: i64,
    name: String,
    course_code: Option<String>,
    role: String,
    member_count: i64,
}

#[derive(Serialize)]
struct TeamMemberInfo {
    member_id: i64,
    user_id: i64,
    display_name: String,
    role: String,
    consented: bool,
}

#[derive(Serialize)]
struct TeamSettingsInfo {
    w_chat: f64,
    w_git: f64,
    w_drive: f64,
    w_consistency: f64,
    w_peer: f64,
    project_start: NaiveDate,
    project_end: NaiveDate,
    invite_code: Option<String>,
    discord_guild_id: Option<String>,
}

#[derive(Serialize)]
struct TeamDetailRes {
    team_id: i64,
    name: String,
    course_code: Option<String>,
    my_member_id: i64,
    my_role: String,
    members: Vec<TeamMemberInfo>,
    settings: TeamSettingsInfo,
}

#[derive(Serialize)]
struct InviteRes {
    invite_code: String,
}

#[derive(Deserialize)]
struct JoinReq {
    invite_code: String,
}

#[derive(Serialize)]
struct JoinRes {
    team_id: i64,
    member_id: i64,
    role: &'static str,
}

#[derive(Serialize)]
struct ConsentRes {
    consented: bool,
    all_consented: bool,
}

#[derive(Deserialize)]
struct UpdateSettingsReq {
    w_chat: f64,
    w_git: f64,
    w_drive: f64,
    w_consistency: f64,
    #[serde(default)]
    w_peer: f64,
}

#[derive(Deserialize)]
struct AddMemberReq {
    display_name: String,
}

#[derive(Serialize)]
struct AddMemberRes {
    member_id: i64,
    user_id: i64,
    display_name: String,
    role: &'static str,
}

async fn create_team(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateTeamReq>,
) -> AppResult<(StatusCode, Json<CreateTeamRes>)> {
    let name = req.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(AppError::validation("팀 이름은 1~100자로 입력해 주세요"));
    }

    let default_start = NaiveDate::from_ymd_opt(2000, 1, 1).unwrap();
    let default_end = NaiveDate::from_ymd_opt(2099, 12, 31).unwrap();

    let mut tx = state.pool.begin().await?;
    let team_id = sqlx::query(
        "INSERT INTO teams (name, course_code, leader_user_id) VALUES (?, ?, ?)",
    )
    .bind(&name)
    .bind(req.course_code.as_deref().map(str::trim))
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await?
    .last_insert_id() as i64;

    sqlx::query(
        "INSERT INTO team_settings \
         (team_id, w_chat, w_git, w_drive, w_consistency, w_peer, project_start, project_end) \
         VALUES (?, 0.40, 0.60, 0.00, 0.00, 0.00, ?, ?)",
    )
    .bind(team_id)
    .bind(default_start)
    .bind(default_end)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO team_members (team_id, user_id, role, consent_at) \
         VALUES (?, ?, 'LEADER', NOW())",
    )
    .bind(team_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(CreateTeamRes {
            team_id,
            name,
            role: "LEADER",
        }),
    ))
}

async fn list_teams(
    State(state): State<AppState>,
    auth: AuthUser,
) -> AppResult<Json<Vec<TeamListItem>>> {
    let rows = sqlx::query(
        "SELECT t.team_id, t.name, t.course_code, tm.role, \
                (SELECT COUNT(*) FROM team_members tm2 WHERE tm2.team_id = t.team_id) AS member_count \
         FROM team_members tm \
         JOIN teams t ON t.team_id = tm.team_id \
         WHERE tm.user_id = ? \
         ORDER BY t.created_at DESC",
    )
    .bind(auth.user_id)
    .fetch_all(&state.pool)
    .await?;

    let items = rows
        .into_iter()
        .map(|r| TeamListItem {
            team_id: r.get("team_id"),
            name: r.get("name"),
            course_code: r.get("course_code"),
            role: r.get("role"),
            member_count: r.get("member_count"),
        })
        .collect();
    Ok(Json(items))
}

async fn get_team(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
) -> AppResult<Json<TeamDetailRes>> {
    let me = require_member(&state.pool, team_id, auth.user_id).await?;

    let t = sqlx::query("SELECT team_id, name, course_code FROM teams WHERE team_id = ?")
        .bind(team_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::not_found("팀을 찾을 수 없습니다"))?;

    let member_rows = sqlx::query(
        "SELECT tm.member_id, tm.user_id, u.display_name, tm.role, tm.consent_at \
         FROM team_members tm \
         JOIN users u ON u.user_id = tm.user_id \
         WHERE tm.team_id = ? \
         ORDER BY tm.role ASC, tm.member_id ASC",
    )
    .bind(team_id)
    .fetch_all(&state.pool)
    .await?;

    let members = member_rows
        .into_iter()
        .map(|r| {
            let consent_at: Option<chrono::NaiveDateTime> = r.get("consent_at");
            TeamMemberInfo {
                member_id: r.get("member_id"),
                user_id: r.get("user_id"),
                display_name: r.get("display_name"),
                role: r.get("role"),
                consented: consent_at.is_some(),
            }
        })
        .collect();

    let s = sqlx::query(
        "SELECT w_chat, w_git, w_drive, w_consistency, w_peer, \
                project_start, project_end, invite_code, discord_guild_id \
         FROM team_settings WHERE team_id = ?",
    )
    .bind(team_id)
    .fetch_one(&state.pool)
    .await?;

    let dec = |col: &str| -> f64 {
        let d: Decimal = s.get(col);
        d.to_string().parse().unwrap_or(0.0)
    };

    Ok(Json(TeamDetailRes {
        team_id: t.get("team_id"),
        name: t.get("name"),
        course_code: t.get("course_code"),
        my_member_id: me.member_id,
        my_role: me.role,
        members,
        settings: TeamSettingsInfo {
            w_chat: dec("w_chat"),
            w_git: dec("w_git"),
            w_drive: dec("w_drive"),
            w_consistency: dec("w_consistency"),
            w_peer: dec("w_peer"),
            project_start: s.get("project_start"),
            project_end: s.get("project_end"),
            invite_code: s.get("invite_code"),
            discord_guild_id: s.get("discord_guild_id"),
        },
    }))
}

async fn create_invite(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
) -> AppResult<Json<InviteRes>> {
    require_leader(&state.pool, team_id, auth.user_id).await?;

    let code: String = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(8)
        .map(char::from)
        .collect::<String>()
        .to_uppercase();

    sqlx::query("UPDATE team_settings SET invite_code = ? WHERE team_id = ?")
        .bind(&code)
        .bind(team_id)
        .execute(&state.pool)
        .await?;

    Ok(Json(InviteRes { invite_code: code }))
}

async fn join_by_code(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<JoinReq>,
) -> AppResult<Json<JoinRes>> {
    let code = req.invite_code.trim().to_uppercase();
    let row = sqlx::query("SELECT team_id FROM team_settings WHERE invite_code = ?")
        .bind(&code)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::not_found("유효하지 않은 초대 코드입니다"))?;

    let team_id: i64 = row.get("team_id");

    // 이미 팀원인지 확인
    let exists = sqlx::query(
        "SELECT member_id FROM team_members WHERE team_id = ? AND user_id = ?",
    )
    .bind(team_id)
    .bind(auth.user_id)
    .fetch_optional(&state.pool)
    .await?;
    if exists.is_some() {
        return Err(AppError::conflict("CONFLICT", "이미 이 팀의 팀원입니다"));
    }

    // 열람코드 공유 포함 최대 20명까지 참여 허용
    let count_row = sqlx::query("SELECT COUNT(*) AS cnt FROM team_members WHERE team_id = ?")
        .bind(team_id)
        .fetch_one(&state.pool)
        .await?;
    let cnt: i64 = count_row.get("cnt");
    if cnt >= 20 {
        return Err(AppError::conflict(
            "CONFLICT",
            "프로젝트 최대 참여 인원(20명)을 초과할 수 없습니다",
        ));
    }

    let member_id = sqlx::query(
        "INSERT INTO team_members (team_id, user_id, role) VALUES (?, ?, 'MEMBER')",
    )
    .bind(team_id)
    .bind(auth.user_id)
    .execute(&state.pool)
    .await?
    .last_insert_id() as i64;

    Ok(Json(JoinRes {
        team_id,
        member_id,
        role: "MEMBER",
    }))
}

async fn join_by_code_with_team_path(
    state: State<AppState>,
    auth: AuthUser,
    Path(_team_id): Path<i64>,
    body: Json<JoinReq>,
) -> AppResult<Json<JoinRes>> {
    join_by_code(state, auth, body).await
}

async fn give_consent(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
) -> AppResult<Json<ConsentRes>> {
    let me = require_member(&state.pool, team_id, auth.user_id).await?;
    sqlx::query("UPDATE team_members SET consent_at = NOW() WHERE member_id = ?")
        .bind(me.member_id)
        .execute(&state.pool)
        .await?;

    let row = sqlx::query(
        "SELECT COUNT(*) AS unconsented FROM team_members WHERE team_id = ? AND consent_at IS NULL",
    )
    .bind(team_id)
    .fetch_one(&state.pool)
    .await?;
    let unconsented: i64 = row.get("unconsented");

    Ok(Json(ConsentRes {
        consented: true,
        all_consented: unconsented == 0,
    }))
}

async fn revoke_consent(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
) -> AppResult<StatusCode> {
    let me = require_member(&state.pool, team_id, auth.user_id).await?;

    // 1) 본인 외부 계정(KAKAO, DISCORD) author_key 조회 후 DynamoDB GSI1에서 본인 원문 삭제
    let acct_rows = sqlx::query(
        "SELECT external_key FROM external_accounts \
         WHERE user_id = ? AND provider IN ('KAKAO', 'DISCORD')",
    )
    .bind(auth.user_id)
    .fetch_all(&state.pool)
    .await?;
    let author_keys: Vec<String> = acct_rows.into_iter().map(|r| r.get("external_key")).collect();

    if !author_keys.is_empty() {
        if let Err(e) = dynamo::delete_member_messages_by_team(
            &state.pool,
            team_id,
            &author_keys,
        )
        .await
        {
            tracing::error!(error = %e, team_id, "Failed to delete raw messages on consent revoke");
        }
    }

    // 2) RDS 본인 집계·요약·활동·점수 삭제 및 동의 철회
    let mut tx = state.pool.begin().await?;
    sqlx::query("UPDATE team_members SET consent_at = NULL WHERE member_id = ?")
        .bind(me.member_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM chat_message_stats WHERE member_id = ?")
        .bind(me.member_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM chat_summaries WHERE member_id = ?")
        .bind(me.member_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM git_daily_stats WHERE member_id = ?")
        .bind(me.member_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM drive_activities WHERE member_id = ?")
        .bind(me.member_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM contribution_scores WHERE member_id = ?")
        .bind(me.member_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

async fn update_settings(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
    Json(req): Json<UpdateSettingsReq>,
) -> AppResult<Json<TeamSettingsInfo>> {
    require_leader(&state.pool, team_id, auth.user_id).await?;

    let weights = [
        req.w_chat,
        req.w_git,
        req.w_drive,
        req.w_consistency,
        req.w_peer,
    ];
    if weights.iter().any(|w| *w < 0.0 || !w.is_finite()) {
        return Err(AppError::validation("가중치는 0 이상이어야 합니다"));
    }
    let sum: f64 = weights.iter().sum();
    if (sum - 1.0).abs() > 0.001 {
        return Err(AppError::validation("가중치의 합은 1.00이어야 합니다"));
    }

    let w_chat = format!("{:.2}", req.w_chat);
    let w_git = format!("{:.2}", req.w_git);
    let w_drive = format!("{:.2}", req.w_drive);
    let w_consistency = format!("{:.2}", req.w_consistency);
    let w_peer = format!("{:.2}", req.w_peer);

    sqlx::query(
        "UPDATE team_settings \
         SET w_chat = ?, w_git = ?, w_drive = ?, w_consistency = ?, w_peer = ? \
         WHERE team_id = ?",
    )
    .bind(&w_chat)
    .bind(&w_git)
    .bind(&w_drive)
    .bind(&w_consistency)
    .bind(&w_peer)
    .bind(team_id)
    .execute(&state.pool)
    .await?;

    let s = sqlx::query(
        "SELECT w_chat, w_git, w_drive, w_consistency, w_peer, \
                project_start, project_end, invite_code, discord_guild_id \
         FROM team_settings WHERE team_id = ?",
    )
    .bind(team_id)
    .fetch_one(&state.pool)
    .await?;

    let dec = |col: &str| -> f64 {
        let d: Decimal = s.get(col);
        d.to_string().parse().unwrap_or(0.0)
    };

    Ok(Json(TeamSettingsInfo {
        w_chat: dec("w_chat"),
        w_git: dec("w_git"),
        w_drive: dec("w_drive"),
        w_consistency: dec("w_consistency"),
        w_peer: dec("w_peer"),
        project_start: s.get("project_start"),
        project_end: s.get("project_end"),
        invite_code: s.get("invite_code"),
        discord_guild_id: s.get("discord_guild_id"),
    }))
}

async fn delete_team(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
) -> AppResult<StatusCode> {
    require_leader(&state.pool, team_id, auth.user_id).await?;

    // 프로젝트에 속한 가상 팀원 user_id 조회 (삭제 후 고아 users / external_accounts 방지)
    let virtual_rows = sqlx::query(
        "SELECT u.user_id FROM team_members tm \
         JOIN users u ON u.user_id = tm.user_id \
         WHERE tm.team_id = ? AND u.email LIKE 'virtual-%@local.busted'",
    )
    .bind(team_id)
    .fetch_all(&state.pool)
    .await?;
    let virtual_user_ids: Vec<i64> = virtual_rows.into_iter().map(|r| r.get("user_id")).collect();

    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM peer_evaluations WHERE team_id = ?")
        .bind(team_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM teams WHERE team_id = ?")
        .bind(team_id)
        .execute(&mut *tx)
        .await?;
    for uid in virtual_user_ids {
        sqlx::query("DELETE FROM users WHERE user_id = ?")
            .bind(uid)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

async fn add_member(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
    Json(req): Json<AddMemberReq>,
) -> AppResult<(StatusCode, Json<AddMemberRes>)> {
    require_leader(&state.pool, team_id, auth.user_id).await?;

    let display_name = req.display_name.trim().to_string();
    if display_name.is_empty() || display_name.chars().count() > 50 {
        return Err(AppError::validation("팀원 이름은 1~50자로 입력해 주세요"));
    }

    let virtual_email = format!("virtual-{}@local.busted", uuid::Uuid::new_v4());
    let mut tx = state.pool.begin().await?;
    let user_id = sqlx::query(
        "INSERT INTO users (email, display_name, password_hash) VALUES (?, ?, 'VIRTUAL')",
    )
    .bind(&virtual_email)
    .bind(&display_name)
    .execute(&mut *tx)
    .await?
    .last_insert_id() as i64;

    let member_id = sqlx::query(
        "INSERT INTO team_members (team_id, user_id, role, consent_at) \
         VALUES (?, ?, 'MEMBER', NOW())",
    )
    .bind(team_id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?
    .last_insert_id() as i64;

    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(AddMemberRes {
            member_id,
            user_id,
            display_name,
            role: "MEMBER",
        }),
    ))
}

async fn delete_member(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((team_id, member_id)): Path<(i64, i64)>,
) -> AppResult<StatusCode> {
    let me = require_leader(&state.pool, team_id, auth.user_id).await?;
    if me.member_id == member_id {
        return Err(AppError::validation("프로젝트 소유자는 삭제할 수 없습니다"));
    }

    let row = sqlx::query(
        "SELECT tm.user_id, u.email FROM team_members tm \
         JOIN users u ON u.user_id = tm.user_id \
         WHERE tm.team_id = ? AND tm.member_id = ?",
    )
    .bind(team_id)
    .bind(member_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("팀원을 찾을 수 없습니다"))?;

    let user_id: i64 = row.get("user_id");
    let email: String = row.get("email");

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "DELETE FROM peer_evaluations WHERE team_id = ? AND (evaluator_id = ? OR evaluatee_id = ?)",
    )
    .bind(team_id)
    .bind(member_id)
    .bind(member_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM team_members WHERE team_id = ? AND member_id = ?")
        .bind(team_id)
        .bind(member_id)
        .execute(&mut *tx)
        .await?;
    if email.ends_with("@local.busted") {
        sqlx::query("DELETE FROM users WHERE user_id = ?")
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", post(create_team).get(list_teams))
        .route("/join", post(join_by_code))
        .route("/:id", get(get_team).delete(delete_team))
        .route("/:id/members", post(add_member))
        .route("/:id/members/:mid", axum::routing::delete(delete_member))
        .route("/:id/invite", post(create_invite))
        .route("/:id/join", post(join_by_code_with_team_path))
        .route("/:id/consent", post(give_consent).delete(revoke_consent))
        .route("/:id/settings", put(update_settings))
}
