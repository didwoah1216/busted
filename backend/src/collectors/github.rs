use std::collections::HashMap;
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Deserialize;

use crate::{
    analysis::scoring,
    repo::jobs as job_repo,
    state::AppState,
};

static FORMAT_MSG_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)^(style|format|fmt|lint|prettier)\b").unwrap());

const LOCK_FILES: &[&str] = &[
    "package-lock.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "Cargo.lock",
    "poetry.lock",
    "Gemfile.lock",
];

const GENERATED_DIRS: &[&str] = &[
    "dist/",
    "build/",
    "target/",
    "node_modules/",
    ".next/",
    "coverage/",
];

const BINARY_EXTS: &[&str] = &[
    ".png", ".jpg", ".jpeg", ".gif", ".pdf", ".zip", ".pptx", ".docx", ".hwp", ".exe",
];

#[derive(Debug, Clone)]
pub struct CommitFileStat {
    pub filename: String,
    pub additions: i32,
    pub deletions: i32,
    pub changes: i32,
    pub has_patch: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitEval {
    pub lines_added: i32,
    pub lines_deleted: i32,
    pub excluded: bool,
    pub exclude_reason: Option<&'static str>,
}

pub fn is_lock_file(filename: &str) -> bool {
    let base = filename.rsplit('/').next().unwrap_or(filename);
    LOCK_FILES.contains(&base)
}

pub fn is_generated_file(filename: &str) -> bool {
    for dir in GENERATED_DIRS {
        if filename.starts_with(dir) || filename.contains(&format!("/{dir}")) {
            return true;
        }
    }
    filename.ends_with(".min.js")
        || filename.ends_with(".map")
        || filename.contains(".generated.")
}

pub fn is_binary_file(filename: &str, has_patch: bool, changes: i32) -> bool {
    if !has_patch && changes == 0 {
        return true;
    }
    let lower = filename.to_lowercase();
    BINARY_EXTS.iter().any(|ext| lower.ends_with(ext))
}

pub fn is_bot_author(author_type: Option<&str>, login: Option<&str>) -> bool {
    if author_type == Some("Bot") {
        return true;
    }
    login.map(|l| l.ends_with("[bot]")).unwrap_or(false)
}

/// 부록 G.3 커밋 제외 규칙 및 줄 수 캡(2,000줄) 평가
pub fn evaluate_commit(
    parents_len: usize,
    author_type: Option<&str>,
    author_login: Option<&str>,
    message_first_line: &str,
    files: &[CommitFileStat],
) -> CommitEval {
    if parents_len > 1 {
        return CommitEval {
            lines_added: 0,
            lines_deleted: 0,
            excluded: true,
            exclude_reason: Some("MERGE"),
        };
    }
    if is_bot_author(author_type, author_login) {
        return CommitEval {
            lines_added: 0,
            lines_deleted: 0,
            excluded: true,
            exclude_reason: Some("BOT"),
        };
    }

    let mut total_add = 0i32;
    let mut total_del = 0i32;
    let mut remaining_files = 0usize;
    let mut had_lock = false;
    let mut had_generated = false;

    for f in files {
        if is_lock_file(&f.filename) {
            had_lock = true;
            continue;
        }
        if is_generated_file(&f.filename) {
            had_generated = true;
            continue;
        }
        remaining_files += 1;
        if is_binary_file(&f.filename, f.has_patch, f.changes) {
            // 바이너리는 줄 수 0으로 (커밋 수는 셈)
            continue;
        }
        total_add += f.additions;
        total_del += f.deletions;
    }

    if !files.is_empty() && remaining_files == 0 {
        let reason = if had_lock { "LOCK_ONLY" } else if had_generated { "GENERATED" } else { "LOCK_ONLY" };
        return CommitEval {
            lines_added: 0,
            lines_deleted: 0,
            excluded: true,
            exclude_reason: Some(reason),
        };
    }

    if FORMAT_MSG_RE.is_match(message_first_line.trim())
        || (total_add == total_del && remaining_files >= 10 && (total_add + total_del) >= 500)
    {
        return CommitEval {
            lines_added: total_add,
            lines_deleted: total_del,
            excluded: true,
            exclude_reason: Some("FORMAT"),
        };
    }

    // 한 커밋에서 남은 줄 수 합이 2,000 초과 시 2,000으로 자름
    let sum = total_add + total_del;
    if sum > 2000 {
        let ratio = 2000.0 / (sum as f64);
        total_add = ((total_add as f64) * ratio).round() as i32;
        total_del = 2000 - total_add;
    }

    CommitEval {
        lines_added: total_add,
        lines_deleted: total_del,
        excluded: false,
        exclude_reason: None,
    }
}

#[derive(Deserialize)]
struct GhUser {
    login: String,
    #[serde(rename = "type")]
    user_type: Option<String>,
}

#[derive(Deserialize)]
struct GhCommitListItem {
    sha: String,
    #[serde(default)]
    parents: Vec<serde_json::Value>,
    author: Option<GhUser>,
    commit: GhCommitInner,
}

#[derive(Deserialize)]
struct GhCommitInner {
    message: String,
    author: Option<GhCommitGitAuthor>,
}

#[derive(Deserialize)]
struct GhCommitGitAuthor {
    email: Option<String>,
    date: Option<DateTime<Utc>>,
}

#[derive(Deserialize)]
struct GhCommitDetail {
    #[serde(default)]
    files: Vec<GhCommitFile>,
}

#[derive(Deserialize)]
struct GhCommitFile {
    filename: String,
    #[serde(default)]
    additions: i32,
    #[serde(default)]
    deletions: i32,
    #[serde(default)]
    changes: i32,
    patch: Option<String>,
}

#[derive(Deserialize)]
struct GhPull {
    number: u64,
    user: Option<GhUser>,
    created_at: DateTime<Utc>,
}

#[derive(Deserialize)]
struct GhReview {
    user: Option<GhUser>,
    submitted_at: Option<DateTime<Utc>>,
}

#[derive(Deserialize)]
struct GhIssue {
    user: Option<GhUser>,
    created_at: DateTime<Utc>,
    pull_request: Option<serde_json::Value>,
}

#[derive(Default)]
struct DailyAgg {
    commits: i32,
    lines_added: i32,
    lines_deleted: i32,
    prs: i32,
    issues: i32,
    reviews: i32,
}

pub async fn run_github_sync(
    state: AppState,
    team_id: i64,
    source_id: i64,
    job_id: i64,
    repo: String,
    mode: String,
    last_cursor: Option<String>,
) {
    if let Err(e) = job_repo::mark_running(&state.pool, job_id).await {
        tracing::error!(error = %e, job_id, "Failed to mark github job running");
        return;
    }

    match do_github_sync(
        &state,
        team_id,
        source_id,
        job_id,
        &repo,
        &mode,
        last_cursor.as_deref(),
    )
    .await
    {
        Ok(fetched) => {
            let _ = job_repo::mark_done(
                &state.pool,
                job_id,
                fetched,
                0,
                None,
                Some(&serde_json::json!({ "repo": repo, "commits_processed": fetched })),
            )
            .await;
        }
        Err(e) => {
            tracing::error!(error = %e, job_id, "GitHub sync failed");
            let _ = job_repo::mark_failed(&state.pool, job_id, &e.to_string()).await;
        }
    }
}

async fn gh_get<T: serde::de::DeserializeOwned>(
    http: &reqwest::Client,
    token: Option<&str>,
    url: &str,
) -> Result<(T, Option<String>)> {
    let mut req = http
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(t) = token {
        req = req.header("Authorization", format!("Bearer {t}"));
    }
    let res = req.send().await?;
    let status = res.status();

    let remaining = res
        .headers()
        .get("x-ratelimit-remaining")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<i64>().ok());
    let reset = res
        .headers()
        .get("x-ratelimit-reset")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<i64>().ok());
    let next_url = res
        .headers()
        .get("link")
        .and_then(|v| v.to_str().ok())
        .and_then(parse_next_link);

    if !status.is_success() {
        anyhow::bail!("GitHub API 오류 ({url}): HTTP {status}");
    }

    let body: T = res.json().await?;
    if let (Some(rem), Some(rst)) = (remaining, reset) {
        if rem < 50 {
            let wait = (rst - Utc::now().timestamp()).clamp(1, 60) as u64;
            tokio::time::sleep(Duration::from_secs(wait)).await;
        }
    }
    Ok((body, next_url))
}

fn parse_next_link(link_header: &str) -> Option<String> {
    for part in link_header.split(',') {
        if part.contains("rel=\"next\"") {
            let start = part.find('<')? + 1;
            let end = part.find('>')?;
            if start < end {
                return Some(part[start..end].to_string());
            }
        }
    }
    None
}

async fn do_github_sync(
    state: &AppState,
    team_id: i64,
    source_id: i64,
    job_id: i64,
    repo: &str,
    mode: &str,
    last_cursor: Option<&str>,
) -> Result<i32> {
    let token = state.cfg.github_token.as_deref();
    let kst = FixedOffset::east_opt(9 * 3600).unwrap();
    let member_map = job_repo::get_member_map(&state.pool, team_id, "GITHUB").await?;

    let since_param = if mode == "INCREMENTAL" {
        last_cursor
    } else {
        None
    };

    // 1) 커밋 목록 + 상세 조회
    let mut url = format!("https://api.github.com/repos/{repo}/commits?per_page=100");
    if let Some(since) = since_param {
        url.push_str(&format!("&since={since}"));
    }

    let mut processed = 0i32;
    let mut newest_commit_iso: Option<String> = None;

    loop {
        let (items, next_url): (Vec<GhCommitListItem>, Option<String>) =
            gh_get(&state.http, token, &url).await?;
        if items.is_empty() {
            break;
        }

        for item in items {
            let detail_url = format!("https://api.github.com/repos/{repo}/commits/{}", item.sha);
            let (detail, _): (GhCommitDetail, Option<String>) =
                gh_get(&state.http, token, &detail_url).await?;

            let first_line = item.commit.message.lines().next().unwrap_or("").trim();
            let first_line_trunc: String = first_line.chars().take(300).collect();

            let files: Vec<CommitFileStat> = detail
                .files
                .into_iter()
                .map(|f| CommitFileStat {
                    filename: f.filename,
                    additions: f.additions,
                    deletions: f.deletions,
                    changes: f.changes,
                    has_patch: f.patch.is_some(),
                })
                .collect();

            let author_login = item.author.as_ref().map(|a| a.login.as_str());
            let author_type = item
                .author
                .as_ref()
                .and_then(|a| a.user_type.as_deref());

            let eval = evaluate_commit(
                item.parents.len(),
                author_type,
                author_login,
                &first_line_trunc,
                &files,
            );

            let author_key = if let Some(login) = author_login {
                login.to_lowercase()
            } else if let Some(email) = item.commit.author.as_ref().and_then(|a| a.email.as_deref()) {
                format!("email:{}", email.to_lowercase())
            } else {
                "unknown".to_string()
            };

            let member_id = member_map.get(&author_key).copied();
            if member_id.is_none() && author_key != "unknown" && eval.exclude_reason != Some("BOT") {
                let _ = job_repo::upsert_candidate_if_unmapped(
                    &state.pool,
                    team_id,
                    "GITHUB",
                    &author_key,
                    author_login,
                    Some(&format!("레포 {repo}")),
                )
                .await;
            }

            let committed_utc = item
                .commit
                .author
                .as_ref()
                .and_then(|a| a.date)
                .unwrap_or_else(Utc::now);
            let committed_kst = committed_utc.with_timezone(&kst);
            let iso = committed_utc.to_rfc3339();
            if newest_commit_iso.as_deref().map(|cur| iso.as_str() > cur).unwrap_or(true) {
                newest_commit_iso = Some(iso);
            }

            sqlx::query(
                "INSERT INTO git_commits \
                 (source_id, sha, member_id, author_key, committed_at, message, lines_added, lines_deleted, excluded, exclude_reason) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
                 ON DUPLICATE KEY UPDATE \
                   member_id = COALESCE(VALUES(member_id), member_id), \
                   lines_added = VALUES(lines_added), \
                   lines_deleted = VALUES(lines_deleted), \
                   excluded = VALUES(excluded), \
                   exclude_reason = VALUES(exclude_reason)",
            )
            .bind(source_id)
            .bind(&item.sha)
            .bind(member_id)
            .bind(&author_key)
            .bind(committed_kst.naive_local())
            .bind(&first_line_trunc)
            .bind(eval.lines_added)
            .bind(eval.lines_deleted)
            .bind(eval.excluded)
            .bind(eval.exclude_reason)
            .execute(&state.pool)
            .await?;

            processed += 1;
            if processed % 10 == 0 {
                let _ = job_repo::update_progress(&state.pool, job_id, processed).await;
            }
        }

        match next_url {
            Some(next) => url = next,
            None => break,
        }
    }

    // 2) git_commits + PR + 리뷰 + 이슈 → git_daily_stats 재집계 (source_id별 격리)
    let mut daily: HashMap<(i64, NaiveDate), DailyAgg> = HashMap::new();

    let commit_rows = sqlx::query(
        "SELECT member_id, DATE(committed_at) AS d, lines_added, lines_deleted \
         FROM git_commits \
         WHERE source_id = ? AND excluded = FALSE AND member_id IS NOT NULL",
    )
    .bind(source_id)
    .fetch_all(&state.pool)
    .await?;

    use sqlx::Row;
    for r in commit_rows {
        let mid: i64 = r.get("member_id");
        let d: NaiveDate = r.get("d");
        let e = daily.entry((mid, d)).or_default();
        e.commits += 1;
        e.lines_added += r.get::<i32, _>("lines_added");
        e.lines_deleted += r.get::<i32, _>("lines_deleted");
    }

    // PR + 리뷰
    let mut pr_url = format!("https://api.github.com/repos/{repo}/pulls?state=all&per_page=100");
    loop {
        let (pulls, next_url): (Vec<GhPull>, Option<String>) =
            gh_get(&state.http, token, &pr_url).await?;
        for pr in pulls {
            let pr_author = pr.user.as_ref().map(|u| u.login.to_lowercase());
            if let Some(ref login) = pr_author {
                if let Some(&mid) = member_map.get(login) {
                    let d = pr.created_at.with_timezone(&kst).date_naive();
                    daily.entry((mid, d)).or_default().prs += 1;
                }
            }

            let rev_url = format!(
                "https://api.github.com/repos/{repo}/pulls/{}/reviews?per_page=100",
                pr.number
            );
            if let Ok((reviews, _)) = gh_get::<Vec<GhReview>>(&state.http, token, &rev_url).await {
                for rev in reviews {
                    if let (Some(u), Some(sub_at)) = (rev.user, rev.submitted_at) {
                        let rev_login = u.login.to_lowercase();
                        // 본인 PR에 대한 리뷰는 제외
                        if pr_author.as_deref() == Some(rev_login.as_str()) {
                            continue;
                        }
                        if let Some(&mid) = member_map.get(&rev_login) {
                            let d = sub_at.with_timezone(&kst).date_naive();
                            daily.entry((mid, d)).or_default().reviews += 1;
                        }
                    }
                }
            }
        }
        match next_url {
            Some(next) => pr_url = next,
            None => break,
        }
    }

    // 이슈 (pull_request 필드 없는 것만)
    let mut issue_url = format!("https://api.github.com/repos/{repo}/issues?state=all&per_page=100");
    loop {
        let (issues, next_url): (Vec<GhIssue>, Option<String>) =
            gh_get(&state.http, token, &issue_url).await?;
        for issue in issues {
            if issue.pull_request.is_some() {
                continue;
            }
            if let Some(u) = issue.user {
                let login = u.login.to_lowercase();
                if let Some(&mid) = member_map.get(&login) {
                    let d = issue.created_at.with_timezone(&kst).date_naive();
                    daily.entry((mid, d)).or_default().issues += 1;
                }
            }
        }
        match next_url {
            Some(next) => issue_url = next,
            None => break,
        }
    }

    // source_id 범위만 갱신
    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM git_daily_stats WHERE source_id = ?")
        .bind(source_id)
        .execute(&mut *tx)
        .await?;
    for ((mid, d), agg) in daily {
        sqlx::query(
            "INSERT INTO git_daily_stats \
             (source_id, member_id, stat_date, commits, lines_added, lines_deleted, prs, issues, reviews) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(source_id)
        .bind(mid)
        .bind(d)
        .bind(agg.commits)
        .bind(agg.lines_added)
        .bind(agg.lines_deleted)
        .bind(agg.prs)
        .bind(agg.issues)
        .bind(agg.reviews)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    if let Some(ref cur) = newest_commit_iso {
        sqlx::query("UPDATE data_sources SET last_cursor = ? WHERE source_id = ?")
            .bind(cur)
            .bind(source_id)
            .execute(&state.pool)
            .await?;
    }

    let _ = scoring::recalc_team_scores(&state.pool, team_id).await;
    Ok(processed)
}
