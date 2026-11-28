-- 0002_raw_messages.sql: 대화 원문 저장용 테이블 (DynamoDB raw_messages 스키마를 RDS MySQL JSON으로 통합)
-- PK (room_id, ts_seq) + INSERT IGNORE로 재업로드 시 기존 category 보존, idx_team_ts로 GSI1 대체

CREATE TABLE raw_messages (
  room_id         VARCHAR(120) NOT NULL,
  ts_seq          VARCHAR(64)  NOT NULL,
  team_id         BIGINT       NOT NULL,
  provider        ENUM('KAKAO','DISCORD') NOT NULL,
  author_key      VARCHAR(100) NOT NULL,
  text            TEXT         NOT NULL,
  msg_type        ENUM('TEXT','PHOTO','FILE','EMOTICON','DELETED','SYSTEM') NOT NULL DEFAULT 'TEXT',
  mentions        JSON         NOT NULL,
  reply_to        VARCHAR(64)  NULL,
  category        VARCHAR(20)  NULL,
  category_source ENUM('LLM','RULE','FAILED') NULL,
  ttl             BIGINT       NOT NULL,
  PRIMARY KEY (room_id, ts_seq),
  INDEX idx_team_ts (team_id, ts_seq),
  INDEX idx_ttl (ttl),
  FOREIGN KEY (team_id) REFERENCES teams(team_id) ON DELETE CASCADE
);
