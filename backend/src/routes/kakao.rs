use std::collections::HashMap;

use axum::{
    extract::{Multipart, Path, State},
    http::StatusCode,
    routing::post,
    Json, Router,
};
use chrono::{NaiveDate, Utc};
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use crate::{
    analysis::{chat_stats, scoring},
    auth::{
        extractor::{require_all_consented, require_member, AuthUser},
        jwt::hmac_kakao_name,
    },
    collectors::kakao::{decode_kakao_bytes, parse_kakao, MsgType},
    dynamo::{self, RawMessage},
    error::{AppError, AppResult},
    llm,
    repo::jobs as job_repo,
    state::AppState,
};

#[derive(Serialize)]
struct UploadRes {
    job_id: i64,
    source_id: i64,
}

async fn upload_kakao(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(team_id): Path<i64>,
    mut multipart: Multipart,
) -> AppResult<(StatusCode, Json<UploadRes>)> {
    require_member(&state.pool, team_id, auth.user_id).await?;
    require_all_consented(&state.pool, team_id).await?;

    let mut file_bytes: Option<Vec<u8>> = None;
    let mut file_name: Option<String> = None;
    let mut req_source_id: Option<i64> = None;
    let mut mode = "replace".to_string();
    let mut since: Option<NaiveDate> = None;
    let mut until: Option<NaiveDate> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::validation(format!("멀티파트 파싱 오류: {e}")))?
    {
        match field.name() {
            Some("file") => {
                file_name = field.file_name().map(ToString::to_string);
                let data = field
                    .bytes()
                    .await
                    .map_err(|_| AppError::new(StatusCode::PAYLOAD_TOO_LARGE, "FILE_TOO_LARGE", "파일 크기가 30MB를 초과했습니다"))?;
                if data.len() > 30 * 1024 * 1024 {
                    return Err(AppError::new(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "FILE_TOO_LARGE",
                        "파일 크기는 30MB를 초과할 수 없습니다",
                    ));
                }
                file_bytes = Some(data.to_vec());
            }
            Some("source_id") => {
                if let Ok(s) = field.text().await {
                    if let Ok(id) = s.trim().parse::<i64>() {
                        req_source_id = Some(id);
                    }
                }
            }
            Some("mode") => {
                if let Ok(s) = field.text().await {
                    let trimmed = s.trim().to_lowercase();
                    if trimmed == "new" || trimmed == "replace" {
                        mode = trimmed;
                    }
                }
            }
            Some("since") => {
                if let Ok(s) = field.text().await {
                    if let Ok(d) = NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d") {
                        since = Some(d);
                    }
                }
            }
            Some("until") => {
                if let Ok(s) = field.text().await {
                    if let Ok(d) = NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d") {
                        until = Some(d);
                    }
                }
            }
            _ => {}
        }
    }

    let bytes = file_bytes.ok_or_else(|| AppError::validation("file 필드가 필요합니다"))?;
    let text = decode_kakao_bytes(&bytes);
    let mut parsed = parse_kakao(&text);

    if since.is_some() || until.is_some() {
        parsed.messages.retain(|m| {
            let d = m.at.date_naive();
            let ok_since = since.map(|s| d >= s).unwrap_or(true);
            let ok_until = until.map(|u| d <= u).unwrap_or(true);
            ok_since && ok_until
        });
    }

    if parsed.messages.is_empty() {
        return Err(AppError::unprocessable(
            "PARSE_FAILED",
            "선택한 기간 내에 인식된 카카오톡 메시지가 0개입니다. 파일 형식 또는 기간을 확인해 주세요.",
        ));
    }

    // data_sources 생성/재사용 (기본 kakao-default, mode=new면 kakao-<uuid>)
    let display_name = parsed
        .room_name
        .clone()
        .or(file_name)
        .unwrap_or_else(|| "카카오톡 단톡방".to_string());

    let source_id = if let Some(sid) = req_source_id {
        let row = sqlx::query(
            "SELECT source_id FROM data_sources WHERE source_id = ? AND team_id = ? AND provider = 'KAKAO'",
        )
        .bind(sid)
        .bind(team_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::not_found("지정한 카카오톡 데이터 소스를 찾을 수 없습니다"))?;
        row.get("source_id")
    } else if mode == "new" {
        let ext_ref = format!("kakao-{}", Uuid::new_v4());
        sqlx::query(
            "INSERT INTO data_sources (team_id, provider, external_ref, display_name) \
             VALUES (?, 'KAKAO', ?, ?)",
        )
        .bind(team_id)
        .bind(&ext_ref)
        .bind(&display_name)
        .execute(&state.pool)
        .await?
        .last_insert_id() as i64
    } else {
        let ext_ref = "kakao-default";
        if let Some(row) = sqlx::query(
            "SELECT source_id FROM data_sources \
             WHERE team_id = ? AND provider = 'KAKAO' AND external_ref = ?",
        )
        .bind(team_id)
        .bind(ext_ref)
        .fetch_optional(&state.pool)
        .await?
        {
            let sid: i64 = row.get("source_id");
            sqlx::query("UPDATE data_sources SET display_name = ? WHERE source_id = ?")
                .bind(&display_name)
                .bind(sid)
                .execute(&state.pool)
                .await?;
            sid
        } else {
            sqlx::query(
                "INSERT INTO data_sources (team_id, provider, external_ref, display_name) \
                 VALUES (?, 'KAKAO', ?, ?)",
            )
            .bind(team_id)
            .bind(ext_ref)
            .bind(&display_name)
            .execute(&state.pool)
            .await?
            .last_insert_id() as i64
        }
    };

    let job_id = job_repo::create_job_if_idle(&state.pool, source_id, "FULL").await?;

    let state_bg = state.clone();
    tokio::spawn(async move {
        if let Err(e) = job_repo::mark_running(&state_bg.pool, job_id).await {
            tracing::error!(error = %e, job_id, "Failed to mark kakao job running");
            return;
        }

        let room_id = format!("kakao#{team_id}#{source_id}");
        let ttl = (Utc::now() + chrono::Duration::days(state_bg.cfg.raw_ttl_days)).timestamp();

        // 같은 분(minute) 내 4자리 순번 부여
        let mut minute_seq: HashMap<String, usize> = HashMap::new();
        let mut author_counts: HashMap<String, (String, usize)> = HashMap::new();
        let mut raw_messages = Vec::with_capacity(parsed.messages.len());

        for msg in &parsed.messages {
            let ts_str = msg.at.to_rfc3339();
            let seq = minute_seq.entry(ts_str.clone()).or_insert(0);
            let ts_seq = format!("{ts_str}#{:04}", *seq);
            *seq += 1;

            let author_key = if msg.author.is_empty() || msg.msg_type == MsgType::System {
                String::new()
            } else {
                let key = hmac_kakao_name(&state_bg.cfg.name_hash_secret, team_id, &msg.author);
                let entry = author_counts
                    .entry(key.clone())
                    .or_insert_with(|| (msg.author.clone(), 0));
                entry.1 += 1;
                key
            };

            let mentions: Vec<String> = msg
                .mentions
                .iter()
                .map(|m| hmac_kakao_name(&state_bg.cfg.name_hash_secret, team_id, m))
                .collect();

            raw_messages.push(RawMessage {
                room_id: room_id.clone(),
                ts_seq,
                team_id,
                provider: "KAKAO".to_string(),
                author_key,
                text: msg.text.clone(),
                msg_type: msg.msg_type.as_str().to_string(),
                mentions,
                reply_to: None,
                category: None,
                category_source: None,
                ttl,
            });
        }

        // 1) 신규 원문만 저장 (기존 category 보존)
        if let Err(e) = dynamo::batch_put_new_messages(
            &state_bg.pool,
            &room_id,
            &raw_messages,
        )
        .await
        {
            let _ = job_repo::mark_failed(&state_bg.pool, job_id, &format!("원문 저장 실패: {e}")).await;
            return;
        }

        let parsed_count = parsed.messages.len() as i32;
        let _ = job_repo::update_progress(&state_bg.pool, job_id, parsed_count).await;

        // 2) 미매핑 작성자 후보 등록
        let mut unmapped_names = Vec::new();
        for (author_key, (orig_name, cnt)) in &author_counts {
            let hint = format!("메시지 {cnt}개");
            if let Ok(true) = job_repo::upsert_candidate_if_unmapped(
                &state_bg.pool,
                team_id,
                "KAKAO",
                author_key,
                Some(orig_name),
                Some(&hint),
            )
            .await
            {
                unmapped_names.push(orig_name.clone());
            }
        }
        unmapped_names.sort();

        // 3) 자동 LLM 분류 + RDS 대화 집계 + 점수 재계산
        let mut warn_msg = if parsed.total_lines > 0
            && (parsed.failed_lines as f64 / parsed.total_lines as f64) > 0.05
        {
            Some(format!(
                "파싱 실패 줄이 전체의 5%를 초과했습니다 ({}/{}줄)",
                parsed.failed_lines, parsed.total_lines
            ))
        } else {
            None
        };

        if let Err(e) = llm::classify_room_messages(&state_bg, team_id, &room_id, false).await {
            tracing::warn!(error = %e, room_id, "LLM classification after Kakao upload failed");
            if warn_msg.is_none() {
                warn_msg = Some(format!("LLM 분류 일부 실패: {e}"));
            }
        }
        let _ = chat_stats::reaggregate_team_chat_stats(&state_bg, team_id).await;
        let _ = scoring::recalc_team_scores(&state_bg.pool, team_id).await;

        let result_json = serde_json::json!({
            "format": parsed.format,
            "parsed_count": parsed_count,
            "failed_lines": parsed.failed_lines,
            "total_lines": parsed.total_lines,
            "unmapped_names": unmapped_names,
        });
        let _ = job_repo::mark_done(
            &state_bg.pool,
            job_id,
            parsed_count,
            parsed.failed_lines as i32,
            warn_msg.as_deref(),
            Some(&result_json),
        )
        .await;
    });

    Ok((StatusCode::ACCEPTED, Json(UploadRes { job_id, source_id })))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/teams/:id/kakao/upload", post(upload_kakao))
}
