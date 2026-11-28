-- 0001_schema.sql: 위에서부터 순서대로 실행 (외래키 의존 순서, 총 18개 테이블)
-- (sqlx migrate는 DB가 이미 있어야 하므로 아래 2줄은 처음 한 번 mysql CLI로 실행)
-- CREATE DATABASE IF NOT EXISTS contrib DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci;
-- USE contrib;

CREATE TABLE users (
  user_id       BIGINT AUTO_INCREMENT PRIMARY KEY,
  email         VARCHAR(255) NOT NULL UNIQUE,
  display_name  VARCHAR(50)  NOT NULL,
  password_hash VARCHAR(255) NOT NULL,   -- argon2 해시
  created_at    DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE teams (
  team_id        BIGINT AUTO_INCREMENT PRIMARY KEY,
  name           VARCHAR(100) NOT NULL,
  course_code    VARCHAR(30),
  leader_user_id BIGINT NOT NULL,
  created_at     DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
  FOREIGN KEY (leader_user_id) REFERENCES users(user_id)
);

CREATE TABLE team_members (
  member_id  BIGINT AUTO_INCREMENT PRIMARY KEY,
  team_id    BIGINT NOT NULL,
  user_id    BIGINT NOT NULL,
  role       ENUM('LEADER','MEMBER') NOT NULL DEFAULT 'MEMBER',
  consent_at DATETIME NULL,          -- 데이터 수집 동의 시각
  UNIQUE KEY uq_team_user (team_id, user_id),
  FOREIGN KEY (team_id) REFERENCES teams(team_id) ON DELETE CASCADE,
  FOREIGN KEY (user_id) REFERENCES users(user_id)
);

CREATE TABLE external_accounts (
  account_id    BIGINT AUTO_INCREMENT PRIMARY KEY,
  user_id       BIGINT NOT NULL,
  provider      ENUM('KAKAO','DISCORD','GITHUB','GOOGLE') NOT NULL,
  external_key  VARCHAR(100) NOT NULL,  -- 카톡 표시이름(해시) / 디스코드 ID / 깃허브 login / 구글 people ID
  external_name VARCHAR(100),
  UNIQUE KEY uq_provider_key (provider, external_key),
  FOREIGN KEY (user_id) REFERENCES users(user_id) ON DELETE CASCADE
);

CREATE TABLE team_settings (
  team_id          BIGINT PRIMARY KEY,
  w_chat           DECIMAL(4,2) NOT NULL DEFAULT 0.25,
  w_git            DECIMAL(4,2) NOT NULL DEFAULT 0.30,
  w_drive          DECIMAL(4,2) NOT NULL DEFAULT 0.20,
  w_consistency    DECIMAL(4,2) NOT NULL DEFAULT 0.10,
  w_peer           DECIMAL(4,2) NOT NULL DEFAULT 0.15,
  project_start    DATE NOT NULL,
  project_end      DATE NOT NULL,          -- 마감일 (몰아치기 감점 기준)
  invite_code      CHAR(8) NULL UNIQUE,
  discord_guild_id VARCHAR(30) NULL,       -- 봇 초대로 연결된 디스코드 서버 ID
  CHECK (w_chat + w_git + w_drive + w_consistency + w_peer = 1.00),
  FOREIGN KEY (team_id) REFERENCES teams(team_id) ON DELETE CASCADE
);

CREATE TABLE data_sources (
  source_id    BIGINT AUTO_INCREMENT PRIMARY KEY,
  team_id      BIGINT NOT NULL,
  provider     ENUM('KAKAO','DISCORD','GITHUB','GOOGLE_DRIVE') NOT NULL,
  external_ref VARCHAR(255) NOT NULL,  -- 카톡: 'kakao-default' 또는 'kakao-<uuid>' / 디스코드: guild_id/channel_id / 깃허브: owner/repo / 드라이브: 폴더 ID
  display_name VARCHAR(255),
  last_cursor  VARCHAR(100) NULL,      -- 증분 수집 위치
  created_at   DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
  UNIQUE KEY uq_team_src (team_id, provider, external_ref),
  FOREIGN KEY (team_id) REFERENCES teams(team_id) ON DELETE CASCADE
);

CREATE TABLE collection_jobs (
  job_id        BIGINT AUTO_INCREMENT PRIMARY KEY,
  source_id     BIGINT NOT NULL,
  mode          ENUM('FULL','INCREMENTAL') NOT NULL DEFAULT 'FULL',
  status        ENUM('QUEUED','RUNNING','DONE','FAILED') NOT NULL DEFAULT 'QUEUED',
  fetched_count INT NOT NULL DEFAULT 0,
  failed_lines  INT NOT NULL DEFAULT 0,  -- 카톡 파싱 실패 줄 수
  message       VARCHAR(500) NULL,       -- 오류·경고 메시지
  result_json   JSON NULL,               -- 완료 요약 JSON (예: 카톡 format, total_lines, unmapped_names)
  started_at    DATETIME NULL,
  finished_at   DATETIME NULL,
  INDEX idx_source_time (source_id, started_at),
  FOREIGN KEY (source_id) REFERENCES data_sources(source_id) ON DELETE CASCADE
);

CREATE TABLE message_categories (
  category_id TINYINT PRIMARY KEY,
  name        VARCHAR(20) NOT NULL UNIQUE,
  weight      DECIMAL(3,2) NOT NULL,     -- 실질 메시지 가중치
  substantive BOOLEAN NOT NULL           -- 실질 메시지 여부
);

INSERT INTO message_categories VALUES
 (1,'업무',1.00,TRUE),(2,'일정',0.80,TRUE),(3,'질문',0.70,TRUE),
 (4,'답변',0.90,TRUE),(5,'잡담',0.10,FALSE),(6,'기타',0.20,FALSE);

CREATE TABLE chat_message_stats (
  member_id           BIGINT  NOT NULL,
  stat_date           DATE    NOT NULL,
  provider            ENUM('KAKAO','DISCORD') NOT NULL,
  category_id         TINYINT NOT NULL,
  msg_count           INT     NOT NULL DEFAULT 0,
  char_count          INT     NOT NULL DEFAULT 0,
  reply_sec_sum       BIGINT  NOT NULL DEFAULT 0, -- 응답 시간 합계(초, 가중 평균용)
  reply_count         INT     NOT NULL DEFAULT 0, -- 응답 건수
  mentioned_questions INT     NOT NULL DEFAULT 0, -- 본인이 멘션된 질문 수 (응답률 분모)
  unanswered          INT     NOT NULL DEFAULT 0, -- 질문받고 6시간 내 미응답 수
  PRIMARY KEY (member_id, stat_date, provider, category_id),
  FOREIGN KEY (member_id)   REFERENCES team_members(member_id) ON DELETE CASCADE,
  FOREIGN KEY (category_id) REFERENCES message_categories(category_id)
);

CREATE TABLE git_daily_stats (
  source_id     BIGINT NOT NULL,
  member_id     BIGINT NOT NULL,
  stat_date     DATE   NOT NULL,
  commits       INT NOT NULL DEFAULT 0,
  lines_added   INT NOT NULL DEFAULT 0,
  lines_deleted INT NOT NULL DEFAULT 0,
  prs           INT NOT NULL DEFAULT 0,
  issues        INT NOT NULL DEFAULT 0,
  reviews       INT NOT NULL DEFAULT 0,
  PRIMARY KEY (source_id, member_id, stat_date),
  FOREIGN KEY (source_id) REFERENCES data_sources(source_id) ON DELETE CASCADE,
  FOREIGN KEY (member_id) REFERENCES team_members(member_id) ON DELETE CASCADE
);

CREATE TABLE drive_activities (
  activity_id BIGINT AUTO_INCREMENT PRIMARY KEY,
  source_id   BIGINT NOT NULL,
  member_id   BIGINT NULL,             -- 매핑 전이면 NULL
  actor_key   VARCHAR(100) NOT NULL,   -- people/xxxx
  file_id     VARCHAR(100) NOT NULL,
  file_title  VARCHAR(255) NULL,       -- 근거 화면·매핑 힌트용 파일 제목
  action      ENUM('CREATE','EDIT','RENAME','DELETE','COMMENT','MOVE') NOT NULL,
  occurred_at DATETIME NOT NULL,
  UNIQUE KEY uq_drive_act (source_id, actor_key, file_id, action, occurred_at),
  INDEX idx_member_time (member_id, occurred_at),
  INDEX idx_source_actor (source_id, actor_key),
  FOREIGN KEY (source_id) REFERENCES data_sources(source_id) ON DELETE CASCADE,
  FOREIGN KEY (member_id) REFERENCES team_members(member_id) ON DELETE SET NULL
);

CREATE TABLE peer_evaluations (
  eval_id      BIGINT AUTO_INCREMENT PRIMARY KEY,
  team_id      BIGINT NOT NULL,
  evaluator_id BIGINT NOT NULL,
  evaluatee_id BIGINT NOT NULL,
  grade        CHAR(1) NOT NULL,
  comment      VARCHAR(300),
  created_at   DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
  UNIQUE KEY uq_pair (evaluator_id, evaluatee_id),
  CHECK (grade IN ('A','B','C')),
  CHECK (evaluator_id <> evaluatee_id),       -- 자기 평가 금지
  FOREIGN KEY (team_id)      REFERENCES teams(team_id),
  FOREIGN KEY (evaluator_id) REFERENCES team_members(member_id),
  FOREIGN KEY (evaluatee_id) REFERENCES team_members(member_id)
);

CREATE TABLE contribution_scores (
  score_id          BIGINT AUTO_INCREMENT PRIMARY KEY,
  member_id         BIGINT NOT NULL,
  calc_date         DATE   NOT NULL,
  chat_score        DECIMAL(5,2),
  git_score         DECIMAL(5,2),
  drive_score       DECIMAL(5,2),
  consistency_score DECIMAL(5,2),
  peer_score        DECIMAL(5,2),
  total_score       DECIMAL(5,2) NOT NULL,
  ratio_to_avg      DECIMAL(5,2) NOT NULL,   -- 팀 평균 대비 %
  label             ENUM('LEADER','CONTRIBUTOR','PASSIVE','FREE_RIDER') NOT NULL,
  UNIQUE KEY uq_member_date (member_id, calc_date),
  FOREIGN KEY (member_id) REFERENCES team_members(member_id) ON DELETE CASCADE
);

CREATE TABLE git_commits (              -- 개인 근거 화면용 커밋 목록
  source_id      BIGINT NOT NULL,
  sha            CHAR(40) NOT NULL,
  member_id      BIGINT NULL,
  author_key     VARCHAR(100) NOT NULL, -- github login 또는 이메일
  committed_at   DATETIME NOT NULL,
  message        VARCHAR(300) NOT NULL, -- 첫 줄만
  lines_added    INT NOT NULL,
  lines_deleted  INT NOT NULL,
  excluded       BOOLEAN NOT NULL DEFAULT FALSE,
  exclude_reason VARCHAR(50) NULL,      -- MERGE | BOT | LOCK_ONLY | FORMAT | GENERATED
  PRIMARY KEY (source_id, sha),         -- 여러 팀이 같은 레포를 연결해도 충돌 방지
  INDEX idx_member_time (member_id, committed_at),
  FOREIGN KEY (source_id) REFERENCES data_sources(source_id) ON DELETE CASCADE,
  FOREIGN KEY (member_id) REFERENCES team_members(member_id) ON DELETE SET NULL
);

CREATE TABLE chat_summaries (           -- LLM 요약 (원문 아님)
  summary_id  BIGINT AUTO_INCREMENT PRIMARY KEY,
  member_id   BIGINT NOT NULL,
  week_start  DATE NOT NULL,
  summary     VARCHAR(1000) NOT NULL,   -- 이름은 마스킹된 상태로 저장
  UNIQUE KEY uq_member_week (member_id, week_start),
  FOREIGN KEY (member_id) REFERENCES team_members(member_id) ON DELETE CASCADE
);

CREATE TABLE oauth_tokens (             -- 구글 토큰, AES-256-GCM 암호화 (저장 형식: nonce 12바이트 || ciphertext+tag)
  team_id           BIGINT PRIMARY KEY,
  provider          ENUM('GOOGLE') NOT NULL DEFAULT 'GOOGLE',
  granted_by        BIGINT NOT NULL,    -- 로그인한 user_id
  refresh_token_enc VARBINARY(512) NOT NULL,
  access_token_enc  VARBINARY(2048) NULL,
  expires_at        DATETIME NULL,
  FOREIGN KEY (team_id) REFERENCES teams(team_id) ON DELETE CASCADE,
  FOREIGN KEY (granted_by) REFERENCES users(user_id)
);

CREATE TABLE identity_candidates (      -- 매핑 대기 목록 (수집 중 처음 본 외부 계정)
  team_id       BIGINT NOT NULL,
  provider      ENUM('KAKAO','DISCORD','GITHUB','GOOGLE') NOT NULL,
  external_key  VARCHAR(100) NOT NULL,
  external_name VARCHAR(100) NULL,
  hint          VARCHAR(255) NULL,      -- 구분 도움말 (예: 건드린 파일 제목, 메시지 수)
  first_seen    DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
  PRIMARY KEY (team_id, provider, external_key),
  FOREIGN KEY (team_id) REFERENCES teams(team_id) ON DELETE CASCADE
);

CREATE TABLE llm_usage (                -- 월별 LLM 호출량 추적 (LLM_MONTHLY_MSG_LIMIT 강제용)
  ym          CHAR(7) PRIMARY KEY,      -- 'YYYY-MM' (KST 기준)
  msg_count   INT NOT NULL DEFAULT 0,
  token_count BIGINT NOT NULL DEFAULT 0,
  updated_at  DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
);
