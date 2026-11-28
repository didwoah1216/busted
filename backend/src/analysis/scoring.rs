use std::collections::{HashMap, HashSet};

use anyhow::Result;
use chrono::{Datelike, Duration, FixedOffset, NaiveDate, Utc};
use rust_decimal::Decimal;
use sqlx::{MySqlPool, Row};

#[derive(Debug, Clone, Copy)]
pub struct ScoreWeights {
    pub chat: f64,
    pub git: f64,
    pub drive: f64,
    pub consistency: f64,
    pub peer: f64,
}

impl Default for ScoreWeights {
    fn default() -> Self {
        Self {
            chat: 0.25,
            git: 0.30,
            drive: 0.20,
            consistency: 0.10,
            peer: 0.15,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MemberAreaScores {
    pub member_id: i64,
    pub chat: f64,
    pub git: f64,
    pub drive: f64,
    pub consistency: f64,
    pub peer: f64,
}

#[derive(Debug, Clone)]
pub struct ComputedMemberScore {
    pub member_id: i64,
    pub chat_score: f64,
    pub git_score: f64,
    pub drive_score: f64,
    pub consistency_score: f64,
    pub peer_score: f64,
    pub total_score: f64,
    pub ratio_to_avg: f64,
    pub label: &'static str,
}

#[derive(Debug, Clone, Default)]
pub struct RawMemberMetrics {
    pub member_id: i64,
    // chat
    pub msg_count: f64,
    pub substantive_weighted: f64,
    pub avg_reply_sec: Option<f64>,
    pub mentioned_questions: f64,
    pub unanswered: f64,
    pub schedule_days: f64,
    // git
    pub commits: f64,
    pub lines_changed: f64,
    pub git_active_days: f64,
    pub pr_review_issue: f64,
    // drive
    pub drive_create_edit: f64,
    pub drive_comments: f64,
    pub drive_distinct_files: f64,
    // consistency
    pub active_weeks: usize,
    pub total_weeks: usize,
    pub total_activity: f64,
    pub cram_activity: f64,
    // peer (valid evaluators only)
    pub peer_avg: Option<f64>,
}

pub fn norm_high(val: f64, max_val: f64) -> f64 {
    if max_val > 0.0 {
        (val / max_val) * 100.0
    } else {
        0.0
    }
}

pub fn norm_low(val: Option<f64>, min_val: Option<f64>) -> f64 {
    match (val, min_val) {
        (Some(v), Some(m)) if v > 0.0 && m > 0.0 => (m / v) * 100.0,
        _ => 0.0,
    }
}

pub fn classify_label(ratio_to_avg: f64) -> &'static str {
    if ratio_to_avg >= 120.0 {
        "LEADER"
    } else if ratio_to_avg >= 80.0 {
        "CONTRIBUTOR"
    } else if ratio_to_avg >= 40.0 {
        "PASSIVE"
    } else {
        "FREE_RIDER"
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// 이미 계산된 영역별 점수(0~100)로부터 총점·평균 대비 %·분류 계산 (부록 J.3, J.4 테스트 가능)
pub fn combine_area_scores(
    areas: &[MemberAreaScores],
    weights: ScoreWeights,
    active_flags: (bool, bool, bool, bool, bool), // (chat, git, drive, consistency, peer)
) -> Vec<ComputedMemberScore> {
    if areas.is_empty() {
        return Vec::new();
    }

    let active_w_sum = (if active_flags.0 { weights.chat } else { 0.0 })
        + (if active_flags.1 { weights.git } else { 0.0 })
        + (if active_flags.2 { weights.drive } else { 0.0 })
        + (if active_flags.3 { weights.consistency } else { 0.0 })
        + (if active_flags.4 { weights.peer } else { 0.0 });

    let scale = if active_w_sum > 0.0 {
        1.0 / active_w_sum
    } else {
        0.0
    };
    let wc = if active_flags.0 { weights.chat * scale } else { 0.0 };
    let wg = if active_flags.1 { weights.git * scale } else { 0.0 };
    let wd = if active_flags.2 { weights.drive * scale } else { 0.0 };
    let wcon = if active_flags.3 {
        weights.consistency * scale
    } else {
        0.0
    };
    let wp = if active_flags.4 { weights.peer * scale } else { 0.0 };

    let totals: Vec<f64> = areas
        .iter()
        .map(|a| wc * a.chat + wg * a.git + wd * a.drive + wcon * a.consistency + wp * a.peer)
        .collect();

    let team_avg = totals.iter().sum::<f64>() / (totals.len() as f64);

    areas
        .iter()
        .zip(totals.iter())
        .map(|(a, &total)| {
            let ratio = if team_avg > 0.0 {
                (total / team_avg) * 100.0
            } else {
                100.0
            };
            ComputedMemberScore {
                member_id: a.member_id,
                chat_score: round2(a.chat),
                git_score: round2(a.git),
                drive_score: round2(a.drive),
                consistency_score: round2(a.consistency),
                peer_score: round2(a.peer),
                total_score: round2(total),
                ratio_to_avg: round2(ratio),
                label: classify_label(ratio),
            }
        })
        .collect()
}

/// 원천 지표로부터 영역별 점수 + 총점·분류 계산 (부록 J.1~J.3)
pub fn compute_from_metrics(
    metrics: &[RawMemberMetrics],
    weights: ScoreWeights,
) -> Vec<ComputedMemberScore> {
    if metrics.is_empty() {
        return Vec::new();
    }

    let max_f = |f: fn(&RawMemberMetrics) -> f64| -> f64 {
        metrics.iter().map(f).fold(0.0_f64, f64::max)
    };

    let max_msgs = max_f(|m| m.msg_count);
    let max_sub_w = max_f(|m| m.substantive_weighted);
    let max_sched = max_f(|m| m.schedule_days);
    let min_reply = metrics
        .iter()
        .filter_map(|m| m.avg_reply_sec.map(|s| s.max(30.0)))
        .fold(None::<f64>, |acc, v| Some(acc.map_or(v, |a| a.min(v))));

    let max_commits = max_f(|m| m.commits);
    let max_lines = max_f(|m| m.lines_changed);
    let max_git_days = max_f(|m| m.git_active_days);
    let max_pr = max_f(|m| m.pr_review_issue);

    let max_ce = max_f(|m| m.drive_create_edit);
    let max_comm = max_f(|m| m.drive_comments);
    let max_files = max_f(|m| m.drive_distinct_files);

    let has_chat = max_msgs > 0.0 || max_sub_w > 0.0;
    let has_git = max_commits > 0.0 || max_lines > 0.0 || max_pr > 0.0;
    let has_drive = max_ce > 0.0 || max_comm > 0.0 || max_files > 0.0;
    let has_deliverable = has_git || has_drive;

    // 2영역 단순화: 대화(chat 40%) + 결과물(코드+문서 통합 60%)
    let two_area_weights = ScoreWeights {
        chat: 0.40,
        git: 0.60,
        drive: 0.0,
        consistency: 0.0,
        peer: 0.0,
    };

    let areas: Vec<MemberAreaScores> = metrics
        .iter()
        .map(|m| {
            let response_rate = if m.mentioned_questions > 0.0 {
                ((1.0 - m.unanswered / m.mentioned_questions).clamp(0.0, 1.0)) * 100.0
            } else {
                100.0
            };
            let chat = if has_chat {
                0.20 * norm_high(m.msg_count, max_msgs)
                    + 0.40 * norm_high(m.substantive_weighted, max_sub_w)
                    + 0.15 * norm_low(m.avg_reply_sec.map(|s| s.max(30.0)), min_reply)
                    + 0.10 * response_rate
                    + 0.15 * norm_high(m.schedule_days, max_sched)
            } else {
                0.0
            };

            let git = if has_git {
                0.25 * norm_high(m.commits, max_commits)
                    + 0.25 * norm_high(m.lines_changed, max_lines)
                    + 0.30 * norm_high(m.git_active_days, max_git_days)
                    + 0.20 * norm_high(m.pr_review_issue, max_pr)
            } else {
                0.0
            };

            let drive = if has_drive {
                0.50 * norm_high(m.drive_create_edit, max_ce)
                    + 0.20 * norm_high(m.drive_comments, max_comm)
                    + 0.30 * norm_high(m.drive_distinct_files, max_files)
            } else {
                0.0
            };

            // 결과물(코드·문서 통합): 둘 다 있으면 평균, 하나만 있으면 해당 점수 사용
            let deliverable = match (has_git, has_drive) {
                (true, true) => (git + drive) / 2.0,
                (true, false) => git,
                (false, true) => drive,
                (false, false) => 0.0,
            };

            MemberAreaScores {
                member_id: m.member_id,
                chat,
                git: deliverable,
                drive: 0.0,
                consistency: 0.0,
                peer: 0.0,
            }
        })
        .collect();

    let _ = weights;
    combine_area_scores(
        &areas,
        two_area_weights,
        (has_chat, has_deliverable, false, false, false),
    )
}

fn count_iso_weeks(start: NaiveDate, end: NaiveDate) -> usize {
    if end < start {
        return 1;
    }
    let mut weeks = HashSet::new();
    let mut cur = start;
    while cur <= end {
        let iw = cur.iso_week();
        weeks.insert((iw.year(), iw.week()));
        cur += Duration::days(1);
    }
    weeks.len().max(1)
}

/// RDS 전체 수집 데이터 집계 (날짜 제한 없음) → contribution_scores에 오늘(KST) 날짜로 upsert
pub async fn recalc_team_scores(pool: &MySqlPool, team_id: i64) -> Result<(NaiveDate, usize)> {
    let kst = FixedOffset::east_opt(9 * 3600).unwrap();
    let today = Utc::now().with_timezone(&kst).date_naive();

    let s = sqlx::query(
        "SELECT w_chat, w_git, w_drive, w_consistency, w_peer \
         FROM team_settings WHERE team_id = ?",
    )
    .bind(team_id)
    .fetch_one(pool)
    .await?;

    let dec = |col: &str| -> f64 {
        let d: Decimal = s.get(col);
        d.to_string().parse().unwrap_or(0.0)
    };
    let weights = ScoreWeights {
        chat: dec("w_chat"),
        git: dec("w_git"),
        drive: dec("w_drive"),
        consistency: dec("w_consistency"),
        peer: dec("w_peer"),
    };

    let member_rows = sqlx::query("SELECT member_id FROM team_members WHERE team_id = ?")
        .bind(team_id)
        .fetch_all(pool)
        .await?;
    let member_ids: Vec<i64> = member_rows.into_iter().map(|r| r.get("member_id")).collect();
    if member_ids.is_empty() {
        return Ok((today, 0));
    }

    let mut metrics_map: HashMap<i64, RawMemberMetrics> = member_ids
        .iter()
        .map(|&mid| {
            (
                mid,
                RawMemberMetrics {
                    member_id: mid,
                    total_weeks: 1,
                    ..Default::default()
                },
            )
        })
        .collect();

    let mut active_weeks_map: HashMap<i64, HashSet<(i32, u32)>> = HashMap::new();
    // 실제 수집된 전체 활동 기록 (member_id, date, count)로 시작/종료 주간과 몰아치기 구간 자동 산출
    let mut all_activities: Vec<(i64, NaiveDate, f64)> = Vec::new();

    // 1) Chat 집계 (전체 기간)
    let chat_rows = sqlx::query(
        "SELECT c.member_id, c.stat_date, c.category_id, mc.weight, mc.substantive, \
                c.msg_count, c.reply_sec_sum, c.reply_count, c.mentioned_questions, c.unanswered \
         FROM chat_message_stats c \
         JOIN team_members tm ON tm.member_id = c.member_id \
         JOIN message_categories mc ON mc.category_id = c.category_id \
         WHERE tm.team_id = ?",
    )
    .bind(team_id)
    .fetch_all(pool)
    .await?;

    let mut reply_sums: HashMap<i64, (i64, i64)> = HashMap::new();
    let mut sched_days: HashMap<i64, HashSet<NaiveDate>> = HashMap::new();

    for r in chat_rows {
        let mid: i64 = r.get("member_id");
        let stat_date: NaiveDate = r.get("stat_date");
        let cat_id: i8 = r.get("category_id");
        let w_dec: Decimal = r.get("weight");
        let w: f64 = w_dec.to_string().parse().unwrap_or(0.0);
        let substantive: bool = r.get("substantive");
        let msg_count: i32 = r.get("msg_count");
        let reply_sec: i64 = r.get("reply_sec_sum");
        let reply_cnt: i32 = r.get("reply_count");
        let mentioned_q: i32 = r.get("mentioned_questions");
        let unanswered: i32 = r.get("unanswered");

        if let Some(m) = metrics_map.get_mut(&mid) {
            m.msg_count += msg_count as f64;
            if substantive {
                m.substantive_weighted += (msg_count as f64) * w;
                if msg_count > 0 {
                    let iw = stat_date.iso_week();
                    active_weeks_map
                        .entry(mid)
                        .or_default()
                        .insert((iw.year(), iw.week()));
                    all_activities.push((mid, stat_date, msg_count as f64));
                }
            }
            m.mentioned_questions += mentioned_q as f64;
            m.unanswered += unanswered as f64;
            if cat_id == 2 && msg_count > 0 {
                sched_days.entry(mid).or_default().insert(stat_date);
            }
            if reply_cnt > 0 {
                let e = reply_sums.entry(mid).or_insert((0, 0));
                e.0 += reply_sec;
                e.1 += reply_cnt as i64;
            }
        }
    }
    for (mid, (sec, cnt)) in reply_sums {
        if cnt > 0 {
            if let Some(m) = metrics_map.get_mut(&mid) {
                m.avg_reply_sec = Some((sec as f64 / cnt as f64).max(30.0));
            }
        }
    }
    for (mid, days) in sched_days {
        if let Some(m) = metrics_map.get_mut(&mid) {
            m.schedule_days = days.len() as f64;
        }
    }

    // 2) Git 집계 (전체 기간, 여러 source_id 합산)
    let git_rows = sqlx::query(
        "SELECT g.member_id, g.stat_date, \
                SUM(g.commits) AS commits, \
                SUM(g.lines_added + g.lines_deleted) AS lines_changed, \
                SUM(g.prs + g.reviews + g.issues) AS pr_rev_iss \
         FROM git_daily_stats g \
         JOIN team_members tm ON tm.member_id = g.member_id \
         WHERE tm.team_id = ? \
         GROUP BY g.member_id, g.stat_date",
    )
    .bind(team_id)
    .fetch_all(pool)
    .await?;

    for r in git_rows {
        let mid: i64 = r.get("member_id");
        let stat_date: NaiveDate = r.get("stat_date");
        let commits: f64 = r.get::<Decimal, _>("commits").to_string().parse().unwrap_or(0.0);
        let lines: f64 = r.get::<Decimal, _>("lines_changed").to_string().parse().unwrap_or(0.0);
        let pri: f64 = r.get::<Decimal, _>("pr_rev_iss").to_string().parse().unwrap_or(0.0);

        if let Some(m) = metrics_map.get_mut(&mid) {
            m.commits += commits;
            m.lines_changed += lines;
            m.pr_review_issue += pri;
            if commits > 0.0 {
                m.git_active_days += 1.0;
                let iw = stat_date.iso_week();
                active_weeks_map
                    .entry(mid)
                    .or_default()
                    .insert((iw.year(), iw.week()));
                all_activities.push((mid, stat_date, commits));
            }
        }
    }

    // 3) Drive 집계 (전체 기간)
    let drive_rows = sqlx::query(
        "SELECT d.member_id, DATE(d.occurred_at) AS d, d.file_id, d.action \
         FROM drive_activities d \
         JOIN team_members tm ON tm.member_id = d.member_id \
         WHERE tm.team_id = ? AND d.member_id IS NOT NULL",
    )
    .bind(team_id)
    .fetch_all(pool)
    .await?;

    let mut drive_files: HashMap<i64, HashSet<String>> = HashMap::new();
    for r in drive_rows {
        let mid: i64 = r.get("member_id");
        let d: NaiveDate = r.get("d");
        let file_id: String = r.get("file_id");
        let action: String = r.get("action");

        if let Some(m) = metrics_map.get_mut(&mid) {
            if action == "CREATE" || action == "EDIT" {
                m.drive_create_edit += 1.0;
            } else if action == "COMMENT" {
                m.drive_comments += 1.0;
            }
            drive_files.entry(mid).or_default().insert(file_id);
            let iw = d.iso_week();
            active_weeks_map
                .entry(mid)
                .or_default()
                .insert((iw.year(), iw.week()));
            all_activities.push((mid, d, 1.0));
        }
    }
    for (mid, files) in drive_files {
        if let Some(m) = metrics_map.get_mut(&mid) {
            m.drive_distinct_files = files.len() as f64;
        }
    }

    // 실제 수집된 활동의 최초~최종 날짜로 꾸준함(주간 커버리지 & 마지막 3일 몰아치기) 자동 계산
    if let (Some(min_d), Some(max_d)) = (
        all_activities.iter().map(|(_, d, _)| *d).min(),
        all_activities.iter().map(|(_, d, _)| *d).max(),
    ) {
        let total_weeks = count_iso_weeks(min_d, max_d);
        let cram_start = max_d - Duration::days(2);
        for m in metrics_map.values_mut() {
            m.total_weeks = total_weeks;
        }
        for (mid, d, cnt) in all_activities {
            if let Some(m) = metrics_map.get_mut(&mid) {
                m.total_activity += cnt;
                if total_weeks > 1 && d >= cram_start && d <= max_d {
                    m.cram_activity += cnt;
                }
            }
        }
    }

    for (mid, weeks) in active_weeks_map {
        if let Some(m) = metrics_map.get_mut(&mid) {
            m.active_weeks = weeks.len();
        }
    }

    // 4) 동료평가 (8.5 규칙 검사 OK인 평가자만 반영)
    let required = (member_ids.len() as i64) - 1;
    let peer_rows = sqlx::query(
        "SELECT pe.evaluatee_id, \
                AVG(CASE pe.grade WHEN 'A' THEN 3 WHEN 'B' THEN 2 ELSE 1 END) AS peer_avg \
         FROM peer_evaluations pe \
         WHERE pe.team_id = ? \
           AND pe.evaluator_id IN ( \
               SELECT evaluator_id FROM peer_evaluations \
               WHERE team_id = ? \
               GROUP BY evaluator_id \
               HAVING COUNT(*) = ? AND COUNT(DISTINCT grade) >= 2 \
           ) \
         GROUP BY pe.evaluatee_id",
    )
    .bind(team_id)
    .bind(team_id)
    .bind(required)
    .fetch_all(pool)
    .await?;

    for r in peer_rows {
        let mid: i64 = r.get("evaluatee_id");
        let avg: f64 = r
            .get::<Decimal, _>("peer_avg")
            .to_string()
            .parse()
            .unwrap_or(0.0);
        if let Some(m) = metrics_map.get_mut(&mid) {
            m.peer_avg = Some(avg);
        }
    }

    let metrics_vec: Vec<RawMemberMetrics> = metrics_map.into_values().collect();
    let computed = compute_from_metrics(&metrics_vec, weights);

    let mut tx = pool.begin().await?;
    for c in &computed {
        sqlx::query(
            "INSERT INTO contribution_scores \
             (member_id, calc_date, chat_score, git_score, drive_score, consistency_score, peer_score, \
              total_score, ratio_to_avg, label) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
             ON DUPLICATE KEY UPDATE \
               chat_score = VALUES(chat_score), \
               git_score = VALUES(git_score), \
               drive_score = VALUES(drive_score), \
               consistency_score = VALUES(consistency_score), \
               peer_score = VALUES(peer_score), \
               total_score = VALUES(total_score), \
               ratio_to_avg = VALUES(ratio_to_avg), \
               label = VALUES(label)",
        )
        .bind(c.member_id)
        .bind(today)
        .bind(format!("{:.2}", c.chat_score))
        .bind(format!("{:.2}", c.git_score))
        .bind(format!("{:.2}", c.drive_score))
        .bind(format!("{:.2}", c.consistency_score))
        .bind(format!("{:.2}", c.peer_score))
        .bind(format!("{:.2}", c.total_score))
        .bind(format!("{:.2}", c.ratio_to_avg))
        .bind(c.label)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    Ok((today, computed.len()))
}
