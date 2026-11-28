use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use chrono::{Datelike, Duration, FixedOffset, NaiveDate, NaiveDateTime, Utc};
use rand::seq::SliceRandom;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::{
    analysis::{chat_stats, scoring},
    auth::{
        extractor::{require_leader, require_member, AuthUser},
        jwt::mask_name,
    },
    error::{AppError, AppResult},
    llm,
    repo::jobs as job_repo,
    state::AppState,
};

#[derive(Serialize)]
struct RecalcRes {
    calc_date: NaiveDate,
    members: usize,
}

#[derive(Deserialize)]
struct DashboardQuery {
    #[serde(default = "default_true")]
    mask: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Serialize)]
struct WeightsDto {
    chat: f64,
    deliverable: f64,
}

#[derive(Serialize)]
struct AreaScoresDto {
    chat: f64,
    deliverable: f64,
}

#[derive(Serialize)]
struct DashboardMemberDto {
    member_id: i64,
    display_name: String,
    total: f64,
    ratio_to_avg: f64,
    rank: usize,
    label: String,
    areas: AreaScoresDto,
}

#[derive(Serialize)]
struct WeeklyPointDto {
    week_start: NaiveDate,
    member_id: i64,
    activity: i64,
}

#[derive(Serialize)]
struct DashboardRes {
    calc_date: NaiveDate,
    team_avg: f64,
    weights: WeightsDto,
    members: Vec<DashboardMemberDto>,
    weekly: Vec<WeeklyPointDto>,
    disclaimer: &'static str,
}

#[derive(Deserialize)]
struct EvidenceQuery {
    area: Option<String>,
    #[serde(default = "default_page")]
    page: i64,
    #[serde(default = "default_true")]
    mask: bool,
}

fn default_page() -> i64 {
    1
}

#[derive(Serialize)]
struct CommitEvidenceDto {
    sha: String,
    at: String,
    message: String,
    added: i32,
    deleted: i32,
    excluded: bool,
    exclude_reason: Option<String>,
}

#[derive(Serialize)]
struct GitEvidenceDto {
    commits: Vec<CommitEvidenceDto>,
}

#[derive(Serialize)]
struct SummaryDto {
    week_start: NaiveDate,
    text: String,
}

#[derive(Serialize)]
struct ChatEvidenceDto {
    by_category: HashMap<String, i64>,
    avg_reply_min: Option<f64>,
    unanswered: i64,
    summaries: Vec<SummaryDto>,
}

#[derive(Serialize)]
struct DriveActDto {
    at: String,
    action: String,
    title: String,
}

#[derive(Serialize)]
struct DriveEvidenceDto {
    activities: Vec<DriveActDto>,
}

#[derive(Serialize)]
struct PeerEvidenceDto {
    received: i64,
    avg: Option<f64>,
    comments: Vec<String>,
}

#[derive(Serialize)]
struct EvidenceRes {
    member_id: i64,
    display_name: String,
    areas: AreaScoresDto,
    git: GitEvidenceDto,
    chat: ChatEvidenceDto,
    drive: DriveEvidenceDto,
    peer: PeerEvidenceDto,
}

#[derive(Serialize)]
struct AnalyzeRes {
    job_id: i64,
}

fn dec_f64(d: Option<Decimal>) -> f64 {
    d.and_then(|v| v.to_string().parse().ok()).unwrap_or(0.0)
}

fn fmt_kst(dt: NaiveDateTime) -> String {
    format!("{}+09:00", dt.format("%Y-%m-%dT%H:%M:%S"))
}

fn week_monday(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

async fn recalc_scores(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
) -> AppResult<Json<RecalcRes>> {
    require_member(&state.pool, team_id, auth.user_id).await?;
    let (calc_date, members) = scoring::recalc_team_scores(&state.pool, team_id).await?;
    Ok(Json(RecalcRes { calc_date, members }))
}

async fn analyze_chat(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
) -> AppResult<(StatusCode, Json<AnalyzeRes>)> {
    require_leader(&state.pool, team_id, auth.user_id).await?;

    let sources = sqlx::query(
        "SELECT source_id, provider, external_ref FROM data_sources \
         WHERE team_id = ? AND provider IN ('KAKAO', 'DISCORD')",
    )
    .bind(team_id)
    .fetch_all(&state.pool)
    .await?;

    if sources.is_empty() {
        return Err(AppError::not_found("연결된 대화 데이터 소스가 없습니다"));
    }

    let first_source_id: i64 = sources[0].get("source_id");
    let job_id = job_repo::create_job_if_idle(&state.pool, first_source_id, "INCREMENTAL").await?;

    let room_ids: Vec<String> = sources
        .into_iter()
        .filter_map(|r| {
            let sid: i64 = r.get("source_id");
            let prov: String = r.get("provider");
            let ext: String = r.get("external_ref");
            match prov.as_str() {
                "KAKAO" => Some(format!("kakao#{team_id}#{sid}")),
                "DISCORD" => ext.split_once('/').map(|(_, ch)| format!("discord#{ch}")),
                _ => None,
            }
        })
        .collect();

    let state_bg = state.clone();
    tokio::spawn(async move {
        let _ = job_repo::mark_running(&state_bg.pool, job_id).await;
        let mut total_classified = 0i32;
        for rid in room_ids {
            match llm::classify_room_messages(&state_bg, team_id, &rid, true).await {
                Ok(n) => total_classified += n as i32,
                Err(e) => {
                    tracing::warn!(error = %e, room_id = %rid, "Chat re-analyze failed");
                }
            }
        }
        let _ = chat_stats::reaggregate_team_chat_stats(&state_bg, team_id).await;
        let _ = scoring::recalc_team_scores(&state_bg.pool, team_id).await;
        let _ = job_repo::mark_done(
            &state_bg.pool,
            job_id,
            total_classified,
            0,
            None,
            Some(&serde_json::json!({ "reclassified": total_classified })),
        )
        .await;
    });

    Ok((StatusCode::ACCEPTED, Json(AnalyzeRes { job_id })))
}

async fn get_dashboard(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
    Query(q): Query<DashboardQuery>,
) -> AppResult<Json<DashboardRes>> {
    require_member(&state.pool, team_id, auth.user_id).await?;

    let s = sqlx::query(
        "SELECT w_chat, w_git, w_drive, w_consistency, w_peer \
         FROM team_settings WHERE team_id = ?",
    )
    .bind(team_id)
    .fetch_one(&state.pool)
    .await?;

    let weights = WeightsDto {
        chat: 0.40,
        deliverable: 0.60,
    };
    let _ = s;

    // 최신 calc_date 조회, 없으면 즉시 계산
    let latest_date: Option<NaiveDate> = sqlx::query(
        "SELECT MAX(cs.calc_date) AS d \
         FROM contribution_scores cs \
         JOIN team_members tm ON tm.member_id = cs.member_id \
         WHERE tm.team_id = ?",
    )
    .bind(team_id)
    .fetch_one(&state.pool)
    .await?
    .get("d");

    let calc_date = match latest_date {
        Some(d) => d,
        None => scoring::recalc_team_scores(&state.pool, team_id).await?.0,
    };

    let score_rows = sqlx::query(
        "SELECT cs.member_id, u.display_name, cs.chat_score, cs.git_score, cs.drive_score, \
                cs.consistency_score, cs.peer_score, cs.total_score, cs.ratio_to_avg, cs.label \
         FROM contribution_scores cs \
         JOIN team_members tm ON tm.member_id = cs.member_id \
         JOIN users u ON u.user_id = tm.user_id \
         WHERE tm.team_id = ? AND cs.calc_date = ? \
         ORDER BY cs.total_score DESC, cs.member_id ASC",
    )
    .bind(team_id)
    .bind(calc_date)
    .fetch_all(&state.pool)
    .await?;

    let mut members: Vec<DashboardMemberDto> = Vec::with_capacity(score_rows.len());
    let mut total_sum = 0.0;
    for (idx, r) in score_rows.iter().enumerate() {
        let total = dec_f64(Some(r.get("total_score")));
        total_sum += total;
        let raw_name: String = r.get("display_name");
        members.push(DashboardMemberDto {
            member_id: r.get("member_id"),
            display_name: if q.mask { mask_name(&raw_name) } else { raw_name },
            total,
            ratio_to_avg: dec_f64(Some(r.get("ratio_to_avg"))),
            rank: idx + 1,
            label: r.get("label"),
            areas: AreaScoresDto {
                chat: dec_f64(r.get("chat_score")),
                deliverable: dec_f64(r.get("git_score")),
            },
        });
    }
    let team_avg = if members.is_empty() {
        0.0
    } else {
        ((total_sum / members.len() as f64) * 100.0).round() / 100.0
    };

    // 주차별 활동 추이 (전체 기간: 실질 메시지 + 커밋 + 드라이브 활동)
    let mut weekly_map: HashMap<(NaiveDate, i64), i64> = HashMap::new();

    let chat_w = sqlx::query(
        "SELECT c.member_id, c.stat_date, SUM(c.msg_count) AS cnt \
         FROM chat_message_stats c \
         JOIN team_members tm ON tm.member_id = c.member_id \
         JOIN message_categories mc ON mc.category_id = c.category_id \
         WHERE tm.team_id = ? AND mc.substantive = TRUE \
         GROUP BY c.member_id, c.stat_date",
    )
    .bind(team_id)
    .fetch_all(&state.pool)
    .await?;
    for r in chat_w {
        let mid: i64 = r.get("member_id");
        let d: NaiveDate = r.get("stat_date");
        let cnt: i64 = dec_f64(Some(r.get("cnt"))) as i64;
        *weekly_map.entry((week_monday(d), mid)).or_insert(0) += cnt;
    }

    let git_w = sqlx::query(
        "SELECT g.member_id, g.stat_date, SUM(g.commits) AS cnt \
         FROM git_daily_stats g \
         JOIN team_members tm ON tm.member_id = g.member_id \
         WHERE tm.team_id = ? \
         GROUP BY g.member_id, g.stat_date",
    )
    .bind(team_id)
    .fetch_all(&state.pool)
    .await?;
    for r in git_w {
        let mid: i64 = r.get("member_id");
        let d: NaiveDate = r.get("stat_date");
        let cnt: i64 = dec_f64(Some(r.get("cnt"))) as i64;
        *weekly_map.entry((week_monday(d), mid)).or_insert(0) += cnt;
    }

    let drive_w = sqlx::query(
        "SELECT d.member_id, DATE(d.occurred_at) AS dt, COUNT(*) AS cnt \
         FROM drive_activities d \
         JOIN team_members tm ON tm.member_id = d.member_id \
         WHERE tm.team_id = ? AND d.member_id IS NOT NULL \
         GROUP BY d.member_id, DATE(d.occurred_at)",
    )
    .bind(team_id)
    .fetch_all(&state.pool)
    .await?;
    for r in drive_w {
        let mid: i64 = r.get("member_id");
        let d: NaiveDate = r.get("dt");
        let cnt: i64 = r.get("cnt");
        *weekly_map.entry((week_monday(d), mid)).or_insert(0) += cnt;
    }

    let mut weekly: Vec<WeeklyPointDto> = weekly_map
        .into_iter()
        .map(|((week_start, member_id), activity)| WeeklyPointDto {
            week_start,
            member_id,
            activity,
        })
        .collect();
    weekly.sort_by_key(|w| (w.week_start, w.member_id));

    Ok(Json(DashboardRes {
        calc_date,
        team_avg,
        weights,
        members,
        weekly,
        disclaimer: "점수는 판정이 아니라 근거 자료입니다.",
    }))
}

async fn get_member_evidence(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((team_id, target_mid)): Path<(i64, i64)>,
    Query(q): Query<EvidenceQuery>,
) -> AppResult<Json<EvidenceRes>> {
    let me = require_member(&state.pool, team_id, auth.user_id).await?;
    let page = q.page.max(1);
    let offset = (page - 1) * 20;
    let _area = q.area.as_deref();

    let target_row = sqlx::query(
        "SELECT tm.member_id, u.display_name \
         FROM team_members tm JOIN users u ON u.user_id = tm.user_id \
         WHERE tm.team_id = ? AND tm.member_id = ?",
    )
    .bind(team_id)
    .bind(target_mid)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("팀원을 찾을 수 없습니다"))?;

    let raw_name: String = target_row.get("display_name");
    let display_name = if q.mask { mask_name(&raw_name) } else { raw_name };

    // 영역 점수 (최신 calc_date)
    let areas = if let Some(s) = sqlx::query(
        "SELECT chat_score, git_score \
         FROM contribution_scores WHERE member_id = ? ORDER BY calc_date DESC LIMIT 1",
    )
    .bind(target_mid)
    .fetch_optional(&state.pool)
    .await?
    {
        AreaScoresDto {
            chat: dec_f64(s.get("chat_score")),
            deliverable: dec_f64(s.get("git_score")),
        }
    } else {
        AreaScoresDto {
            chat: 0.0,
            deliverable: 0.0,
        }
    };

    // Git 커밋 목록 (최근 20건)
    let commit_rows = sqlx::query(
        "SELECT sha, committed_at, message, lines_added, lines_deleted, excluded, exclude_reason \
         FROM git_commits WHERE member_id = ? \
         ORDER BY committed_at DESC LIMIT 20 OFFSET ?",
    )
    .bind(target_mid)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;

    let commits = commit_rows
        .into_iter()
        .map(|r| {
            let sha: String = r.get("sha");
            let short_sha: String = sha.chars().take(7).collect();
            CommitEvidenceDto {
                sha: short_sha,
                at: fmt_kst(r.get("committed_at")),
                message: r.get("message"),
                added: r.get("lines_added"),
                deleted: r.get("lines_deleted"),
                excluded: r.get("excluded"),
                exclude_reason: r.get("exclude_reason"),
            }
        })
        .collect();

    // Chat 집계 + LLM 주간 요약 (원문 미반환!)
    let cat_rows = sqlx::query(
        "SELECT mc.name, SUM(c.msg_count) AS msgs, SUM(c.reply_sec_sum) AS rsec, \
                SUM(c.reply_count) AS rcnt, SUM(c.unanswered) AS unans \
         FROM chat_message_stats c \
         JOIN message_categories mc ON mc.category_id = c.category_id \
         WHERE c.member_id = ? \
         GROUP BY mc.name",
    )
    .bind(target_mid)
    .fetch_all(&state.pool)
    .await?;

    let mut by_category: HashMap<String, i64> = [
        ("업무", 0),
        ("일정", 0),
        ("질문", 0),
        ("답변", 0),
        ("잡담", 0),
        ("기타", 0),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    let mut total_rsec = 0.0;
    let mut total_rcnt = 0.0;
    let mut unanswered = 0i64;

    for r in cat_rows {
        let name: String = r.get("name");
        let msgs = dec_f64(Some(r.get("msgs"))) as i64;
        by_category.insert(name, msgs);
        total_rsec += dec_f64(Some(r.get("rsec")));
        total_rcnt += dec_f64(Some(r.get("rcnt")));
        unanswered += dec_f64(Some(r.get("unans"))) as i64;
    }
    let avg_reply_min = if total_rcnt > 0.0 {
        Some(((total_rsec / total_rcnt / 60.0) * 10.0).round() / 10.0)
    } else {
        None
    };

    let sum_rows = sqlx::query(
        "SELECT week_start, summary FROM chat_summaries \
         WHERE member_id = ? ORDER BY week_start DESC LIMIT 20 OFFSET ?",
    )
    .bind(target_mid)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;
    let summaries = sum_rows
        .into_iter()
        .map(|r| SummaryDto {
            week_start: r.get("week_start"),
            text: r.get("summary"),
        })
        .collect();

    // Drive 활동
    let drive_rows = sqlx::query(
        "SELECT occurred_at, action, file_title, file_id FROM drive_activities \
         WHERE member_id = ? ORDER BY occurred_at DESC LIMIT 20 OFFSET ?",
    )
    .bind(target_mid)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;
    let activities = drive_rows
        .into_iter()
        .map(|r| {
            let title: Option<String> = r.get("file_title");
            let file_id: String = r.get("file_id");
            DriveActDto {
                at: fmt_kst(r.get("occurred_at")),
                action: r.get("action"),
                title: title.unwrap_or(file_id),
            }
        })
        .collect();

    // 동료평가 + 사유 공개 3조건 검사 (본인 화면 + 전원 평가 완료/마감 후 + 유효 평가 3건 이상)
    let team_size: i64 = sqlx::query("SELECT COUNT(*) AS cnt FROM team_members WHERE team_id = ?")
        .bind(team_id)
        .fetch_one(&state.pool)
        .await?
        .get("cnt");
    let required = team_size - 1;

    let valid_eval_rows = sqlx::query(
        "SELECT evaluator_id FROM peer_evaluations \
         WHERE team_id = ? \
         GROUP BY evaluator_id \
         HAVING COUNT(*) = ? AND COUNT(DISTINCT grade) >= 2",
    )
    .bind(team_id)
    .bind(required)
    .fetch_all(&state.pool)
    .await?;
    let valid_evaluator_count = valid_eval_rows.len() as i64;

    let received_rows = sqlx::query(
        "SELECT pe.grade, pe.comment \
         FROM peer_evaluations pe \
         WHERE pe.team_id = ? AND pe.evaluatee_id = ? \
           AND pe.evaluator_id IN ( \
               SELECT evaluator_id FROM peer_evaluations \
               WHERE team_id = ? \
               GROUP BY evaluator_id \
               HAVING COUNT(*) = ? AND COUNT(DISTINCT grade) >= 2 \
           )",
    )
    .bind(team_id)
    .bind(target_mid)
    .bind(team_id)
    .bind(required)
    .fetch_all(&state.pool)
    .await?;

    let received = received_rows.len() as i64;
    let avg = if received > 0 {
        let sum: f64 = received_rows
            .iter()
            .map(|r| match r.get::<String, _>("grade").as_str() {
                "A" => 3.0,
                "B" => 2.0,
                _ => 1.0,
            })
            .sum();
        Some(((sum / received as f64) * 100.0).round() / 100.0)
    } else {
        None
    };

    let project_end: NaiveDate =
        sqlx::query("SELECT project_end FROM team_settings WHERE team_id = ?")
            .bind(team_id)
            .fetch_one(&state.pool)
            .await?
            .get("project_end");
    let kst = FixedOffset::east_opt(9 * 3600).unwrap();
    let today = Utc::now().with_timezone(&kst).date_naive();

    let is_self = target_mid == me.member_id;
    let all_done_or_closed = valid_evaluator_count >= team_size || today > project_end;
    let enough_evals = received >= 3;

    let mut comments = if is_self && all_done_or_closed && enough_evals {
        received_rows
            .into_iter()
            .filter_map(|r| r.get::<Option<String>, _>("comment"))
            .filter(|c| !c.trim().is_empty())
            .collect::<Vec<String>>()
    } else {
        Vec::new()
    };
    comments.shuffle(&mut rand::thread_rng());

    Ok(Json(EvidenceRes {
        member_id: target_mid,
        display_name,
        areas,
        git: GitEvidenceDto { commits },
        chat: ChatEvidenceDto {
            by_category,
            avg_reply_min,
            unanswered,
            summaries,
        },
        drive: DriveEvidenceDto { activities },
        peer: PeerEvidenceDto {
            received,
            avg,
            comments,
        },
    }))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/teams/:id/chat/analyze", post(analyze_chat))
        .route("/teams/:id/scores/recalc", post(recalc_scores))
        .route("/teams/:id/dashboard", get(get_dashboard))
        .route("/teams/:id/members/:mid/evidence", get(get_member_evidence))
}
