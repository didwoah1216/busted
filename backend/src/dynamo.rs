use std::collections::HashSet;

use anyhow::Result;
use sqlx::{MySql, MySqlPool, QueryBuilder, Row};

#[derive(Debug, Clone)]
pub struct RawMessage {
    pub room_id: String,
    pub ts_seq: String,
    pub team_id: i64,
    pub provider: String, // "KAKAO" | "DISCORD"
    pub author_key: String,
    pub text: String,
    pub msg_type: String, // TEXT | PHOTO | FILE | EMOTICON | DELETED | SYSTEM
    pub mentions: Vec<String>,
    pub reply_to: Option<String>,
    pub category: Option<String>,
    pub category_source: Option<String>, // LLM | RULE | FAILED
    pub ttl: i64,
}

fn row_to_raw(r: sqlx::mysql::MySqlRow) -> RawMessage {
    let mentions_raw: String = r.try_get("mentions").unwrap_or_else(|_| "[]".to_string());
    let mentions: Vec<String> = serde_json::from_str(&mentions_raw).unwrap_or_default();

    RawMessage {
        room_id: r.get("room_id"),
        ts_seq: r.get("ts_seq"),
        team_id: r.get("team_id"),
        provider: r.get("provider"),
        author_key: r.get("author_key"),
        text: r.get("text"),
        msg_type: r.get("msg_type"),
        mentions,
        reply_to: r.get("reply_to"),
        category: r.get("category"),
        category_source: r.get("category_source"),
        ttl: r.get("ttl"),
    }
}

/// 멀티-로우 벌크 INSERT IGNORE (250건씩 묶어 1쿼리 전송, 재업로드 시 기존 category 보존)
pub async fn batch_put_new_messages(
    pool: &MySqlPool,
    _room_id: &str,
    messages: &[RawMessage],
) -> Result<usize> {
    if messages.is_empty() {
        return Ok(0);
    }

    let mut written = 0usize;
    for chunk in messages.chunks(250) {
        let mut qb: QueryBuilder<MySql> = QueryBuilder::new(
            "INSERT IGNORE INTO raw_messages \
             (room_id, ts_seq, team_id, provider, author_key, text, msg_type, \
              mentions, reply_to, category, category_source, ttl) ",
        );
        qb.push_values(chunk, |mut b, m| {
            let mentions_json =
                serde_json::to_string(&m.mentions).unwrap_or_else(|_| "[]".to_string());
            b.push_bind(&m.room_id)
                .push_bind(&m.ts_seq)
                .push_bind(m.team_id)
                .push_bind(&m.provider)
                .push_bind(&m.author_key)
                .push_bind(&m.text)
                .push_bind(&m.msg_type)
                .push_bind(mentions_json)
                .push_bind(&m.reply_to)
                .push_bind(&m.category)
                .push_bind(&m.category_source)
                .push_bind(m.ttl);
        });
        let res = qb.build().execute(pool).await?;
        written += res.rows_affected() as usize;
    }

    Ok(written)
}

/// 특정 room_id의 전체 메시지 조회 (시간순)
pub async fn query_room_messages(pool: &MySqlPool, room_id: &str) -> Result<Vec<RawMessage>> {
    let rows = sqlx::query(
        "SELECT room_id, ts_seq, team_id, provider, author_key, text, msg_type, \
                CAST(mentions AS CHAR) AS mentions, reply_to, category, category_source, ttl \
         FROM raw_messages \
         WHERE room_id = ? \
         ORDER BY ts_seq ASC",
    )
    .bind(room_id)
    .fetch_all(pool)
    .await?;

    Ok(rows.into_iter().map(row_to_raw).collect())
}

/// 팀 전체 메시지 조회 (idx_team_ts 인덱스 사용)
pub async fn query_team_messages(pool: &MySqlPool, team_id: i64) -> Result<Vec<RawMessage>> {
    let rows = sqlx::query(
        "SELECT room_id, ts_seq, team_id, provider, author_key, text, msg_type, \
                CAST(mentions AS CHAR) AS mentions, reply_to, category, category_source, ttl \
         FROM raw_messages \
         WHERE team_id = ? \
         ORDER BY ts_seq ASC",
    )
    .bind(team_id)
    .fetch_all(pool)
    .await?;

    Ok(rows.into_iter().map(row_to_raw).collect())
}

/// 분류 결과 벌크 UPDATE (250건씩 CASE 문 1쿼리로 반영)
pub async fn update_message_categories_batch(
    pool: &MySqlPool,
    room_id: &str,
    updates: &[(String, &str, &str)], // (ts_seq, category, category_source)
) -> Result<()> {
    if updates.is_empty() {
        return Ok(());
    }

    for chunk in updates.chunks(250) {
        let mut qb: QueryBuilder<MySql> =
            QueryBuilder::new("UPDATE raw_messages SET category = CASE ts_seq ");
        for (ts_seq, cat, _) in chunk {
            qb.push("WHEN ")
                .push_bind(ts_seq)
                .push(" THEN ")
                .push_bind(*cat)
                .push(" ");
        }
        qb.push("END, category_source = CASE ts_seq ");
        for (ts_seq, _, src) in chunk {
            qb.push("WHEN ")
                .push_bind(ts_seq)
                .push(" THEN ")
                .push_bind(*src)
                .push(" ");
        }
        qb.push("END WHERE room_id = ")
            .push_bind(room_id)
            .push(" AND ts_seq IN (");
        let mut sep = qb.separated(", ");
        for (ts_seq, _, _) in chunk {
            sep.push_bind(ts_seq);
        }
        qb.push(")");
        qb.build().execute(pool).await?;
    }

    Ok(())
}

/// 방 전체 원문 삭제 (데이터 소스 삭제 시)
pub async fn delete_room_messages(pool: &MySqlPool, room_id: &str) -> Result<usize> {
    let res = sqlx::query("DELETE FROM raw_messages WHERE room_id = ?")
        .bind(room_id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() as usize)
}

/// 동의 철회 시 팀 내 특정 author_key들의 원문 일괄 삭제
pub async fn delete_member_messages_by_team(
    pool: &MySqlPool,
    team_id: i64,
    author_keys: &[String],
) -> Result<usize> {
    if author_keys.is_empty() {
        return Ok(0);
    }
    let unique: HashSet<&str> = author_keys.iter().map(String::as_str).collect();
    let mut deleted = 0usize;
    for key in unique {
        let res = sqlx::query("DELETE FROM raw_messages WHERE team_id = ? AND author_key = ?")
            .bind(team_id)
            .bind(key)
            .execute(pool)
            .await?;
        deleted += res.rows_affected() as usize;
    }
    Ok(deleted)
}

/// TTL 만료된 원문 정리 (서버 부팅 시 실행)
pub async fn purge_expired_messages(pool: &MySqlPool) -> Result<u64> {
    let res = sqlx::query("DELETE FROM raw_messages WHERE ttl < UNIX_TIMESTAMP()")
        .execute(pool)
        .await?;
    Ok(res.rows_affected())
}
