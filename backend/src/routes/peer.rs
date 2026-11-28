use std::collections::HashSet;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use chrono::{FixedOffset, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::{
    analysis::scoring,
    auth::{
        extractor::{require_leader, require_member, AuthUser},
        jwt::mask_name,
    },
    error::{AppError, AppResult},
    state::AppState,
};

#[derive(Debug, Deserialize, Clone)]
pub struct EvalInput {
    pub evaluatee_id: i64,
    pub grade: String,
    pub comment: Option<String>,
}

#[derive(Deserialize)]
struct SubmitPeerReq {
    evaluations: Vec<EvalInput>,
}

#[derive(Serialize)]
struct TargetMember {
    member_id: i64,
    display_name: String,
}

#[derive(Serialize)]
struct ExistingEval {
    evaluatee_id: i64,
    grade: String,
    comment: Option<String>,
}

#[derive(Serialize)]
struct PeerMeRes {
    targets: Vec<TargetMember>,
    submitted: bool,
    existing: Vec<ExistingEval>,
    team_member_count: usize,
}

#[derive(Serialize)]
struct SavedRes {
    saved: usize,
}

#[derive(Serialize)]
struct PeerStatusItem {
    evaluator_id: i64,
    display_name: String,
    status: &'static str,
}

/// 동료평가 5가지 규칙 검사 (단위 테스트 가능)
pub fn validate_peer_submission(
    my_member_id: i64,
    team_member_ids: &[i64],
    items: &[EvalInput],
) -> Result<(), AppError> {
    if team_member_ids.len() < 3 {
        return Err(AppError::unprocessable(
            "PEER_RULE_VIOLATION",
            "동료평가는 팀원이 3명 이상일 때만 제출할 수 있습니다",
        )
        .with_details(serde_json::json!({ "rule": "MIN_MEMBERS_REQUIRED" })));
    }

    let team_set: HashSet<i64> = team_member_ids.iter().copied().collect();
    let mut seen = HashSet::new();
    let mut grades = HashSet::new();

    for item in items {
        if item.evaluatee_id == my_member_id {
            return Err(AppError::unprocessable(
                "PEER_RULE_VIOLATION",
                "자기 자신은 평가할 수 없습니다",
            )
            .with_details(serde_json::json!({ "rule": "SELF_EVAL" })));
        }
        if !team_set.contains(&item.evaluatee_id) {
            return Err(AppError::unprocessable(
                "PEER_RULE_VIOLATION",
                "팀원이 아닌 대상이 포함되어 있습니다",
            )
            .with_details(serde_json::json!({ "rule": "MISSING_MEMBER" })));
        }
        if !seen.insert(item.evaluatee_id) {
            return Err(AppError::unprocessable(
                "PEER_RULE_VIOLATION",
                "같은 팀원을 중복 평가할 수 없습니다",
            )
            .with_details(serde_json::json!({ "rule": "DUPLICATE" })));
        }
        let g = item.grade.trim().to_uppercase();
        if !matches!(g.as_str(), "A" | "B" | "C") {
            return Err(
                AppError::validation("등급은 A, B, C 중 하나여야 합니다")
                    .with_details(serde_json::json!({ "field": "grade" })),
            );
        }
        if let Some(ref c) = item.comment {
            if c.chars().count() > 300 {
                return Err(AppError::validation("사유는 300자 이내로 입력해 주세요"));
            }
        }
        grades.insert(g);
    }

    let expected_count = team_member_ids.len() - 1;
    if seen.len() != expected_count {
        return Err(AppError::unprocessable(
            "PEER_RULE_VIOLATION",
            "자기를 제외한 팀원 전원을 평가해야 합니다",
        )
        .with_details(serde_json::json!({ "rule": "MISSING_MEMBER" })));
    }

    if grades.len() < 2 {
        return Err(AppError::unprocessable(
            "PEER_RULE_VIOLATION",
            "서로 다른 등급을 2개 이상 부여해야 합니다",
        )
        .with_details(serde_json::json!({ "rule": "SINGLE_GRADE" })));
    }

    Ok(())
}

async fn get_peer_me(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
) -> AppResult<Json<PeerMeRes>> {
    let me = require_member(&state.pool, team_id, auth.user_id).await?;

    let member_rows = sqlx::query(
        "SELECT tm.member_id, u.display_name \
         FROM team_members tm \
         JOIN users u ON u.user_id = tm.user_id \
         WHERE tm.team_id = ? \
         ORDER BY tm.member_id ASC",
    )
    .bind(team_id)
    .fetch_all(&state.pool)
    .await?;

    let team_member_count = member_rows.len();
    let targets: Vec<TargetMember> = member_rows
        .into_iter()
        .filter(|r| r.get::<i64, _>("member_id") != me.member_id)
        .map(|r| {
            let name: String = r.get("display_name");
            TargetMember {
                member_id: r.get("member_id"),
                display_name: mask_name(&name),
            }
        })
        .collect();

    let existing_rows = sqlx::query(
        "SELECT evaluatee_id, grade, comment FROM peer_evaluations \
         WHERE team_id = ? AND evaluator_id = ?",
    )
    .bind(team_id)
    .bind(me.member_id)
    .fetch_all(&state.pool)
    .await?;

    let existing: Vec<ExistingEval> = existing_rows
        .into_iter()
        .map(|r| ExistingEval {
            evaluatee_id: r.get("evaluatee_id"),
            grade: r.get("grade"),
            comment: r.get("comment"),
        })
        .collect();

    Ok(Json(PeerMeRes {
        targets,
        submitted: !existing.is_empty(),
        existing,
        team_member_count,
    }))
}

async fn submit_peer(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
    Json(req): Json<SubmitPeerReq>,
) -> AppResult<(StatusCode, Json<SavedRes>)> {
    let me = require_member(&state.pool, team_id, auth.user_id).await?;

    let already = sqlx::query(
        "SELECT eval_id FROM peer_evaluations WHERE team_id = ? AND evaluator_id = ? LIMIT 1",
    )
    .bind(team_id)
    .bind(me.member_id)
    .fetch_optional(&state.pool)
    .await?;
    if already.is_some() {
        return Err(AppError::conflict(
            "ALREADY_SUBMITTED",
            "이미 동료평가를 제출했습니다. 수정은 PUT을 이용해 주세요.",
        ));
    }

    let member_rows = sqlx::query("SELECT member_id FROM team_members WHERE team_id = ?")
        .bind(team_id)
        .fetch_all(&state.pool)
        .await?;
    let team_member_ids: Vec<i64> = member_rows.into_iter().map(|r| r.get("member_id")).collect();

    validate_peer_submission(me.member_id, &team_member_ids, &req.evaluations)?;

    let mut tx = state.pool.begin().await?;
    for item in &req.evaluations {
        let g = item.grade.trim().to_uppercase();
        let comment = item
            .comment
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        sqlx::query(
            "INSERT INTO peer_evaluations (team_id, evaluator_id, evaluatee_id, grade, comment) \
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(team_id)
        .bind(me.member_id)
        .bind(item.evaluatee_id)
        .bind(g)
        .bind(comment)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    let _ = scoring::recalc_team_scores(&state.pool, team_id).await;
    Ok((
        StatusCode::CREATED,
        Json(SavedRes {
            saved: req.evaluations.len(),
        }),
    ))
}

async fn update_peer(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
    Json(req): Json<SubmitPeerReq>,
) -> AppResult<Json<SavedRes>> {
    let me = require_member(&state.pool, team_id, auth.user_id).await?;

    // 마감 전 수정만 허용
    let s = sqlx::query("SELECT project_end FROM team_settings WHERE team_id = ?")
        .bind(team_id)
        .fetch_one(&state.pool)
        .await?;
    let project_end: NaiveDate = s.get("project_end");
    let kst = FixedOffset::east_opt(9 * 3600).unwrap();
    let today = Utc::now().with_timezone(&kst).date_naive();
    if today > project_end {
        return Err(AppError::conflict(
            "ALREADY_SUBMITTED",
            "마감일이 지나 동료평가를 수정할 수 없습니다",
        ));
    }

    let member_rows = sqlx::query("SELECT member_id FROM team_members WHERE team_id = ?")
        .bind(team_id)
        .fetch_all(&state.pool)
        .await?;
    let team_member_ids: Vec<i64> = member_rows.into_iter().map(|r| r.get("member_id")).collect();

    validate_peer_submission(me.member_id, &team_member_ids, &req.evaluations)?;

    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM peer_evaluations WHERE team_id = ? AND evaluator_id = ?")
        .bind(team_id)
        .bind(me.member_id)
        .execute(&mut *tx)
        .await?;

    for item in &req.evaluations {
        let g = item.grade.trim().to_uppercase();
        let comment = item
            .comment
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        sqlx::query(
            "INSERT INTO peer_evaluations (team_id, evaluator_id, evaluatee_id, grade, comment) \
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(team_id)
        .bind(me.member_id)
        .bind(item.evaluatee_id)
        .bind(g)
        .bind(comment)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    let _ = scoring::recalc_team_scores(&state.pool, team_id).await;
    Ok(Json(SavedRes {
        saved: req.evaluations.len(),
    }))
}

async fn get_peer_status(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
) -> AppResult<Json<Vec<PeerStatusItem>>> {
    require_leader(&state.pool, team_id, auth.user_id).await?;

    let members = sqlx::query(
        "SELECT tm.member_id, u.display_name \
         FROM team_members tm JOIN users u ON u.user_id = tm.user_id \
         WHERE tm.team_id = ? ORDER BY tm.member_id ASC",
    )
    .bind(team_id)
    .fetch_all(&state.pool)
    .await?;

    let required = (members.len() as i64) - 1;

    let eval_rows = sqlx::query(
        "SELECT evaluator_id, COUNT(*) AS evaluated, COUNT(DISTINCT grade) AS distinct_grades \
         FROM peer_evaluations WHERE team_id = ? GROUP BY evaluator_id",
    )
    .bind(team_id)
    .fetch_all(&state.pool)
    .await?;

    let mut eval_map = std::collections::HashMap::new();
    for r in eval_rows {
        let eid: i64 = r.get("evaluator_id");
        let cnt: i64 = r.get("evaluated");
        let dist: i64 = r.get("distinct_grades");
        eval_map.insert(eid, (cnt, dist));
    }

    let items = members
        .into_iter()
        .map(|m| {
            let mid: i64 = m.get("member_id");
            let name: String = m.get("display_name");
            let status = match eval_map.get(&mid) {
                Some(&(cnt, dist)) if cnt == required && dist >= 2 => "OK",
                Some(_) => "INVALID",
                None => "PENDING",
            };
            PeerStatusItem {
                evaluator_id: mid,
                display_name: name,
                status,
            }
        })
        .collect();

    Ok(Json(items))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/:id/peer-evaluations/me", get(get_peer_me))
        .route(
            "/:id/peer-evaluations",
            post(submit_peer).put(update_peer),
        )
        .route("/:id/peer-evaluations/status", get(get_peer_status))
}
