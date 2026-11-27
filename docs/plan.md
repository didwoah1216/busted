# 팀플 기여도 평가 시스템 계획서 (개발 명세 포함)

> 데이터베이스구축및운영 B2 팀 프로젝트. 카톡·디스코드 대화, 깃허브, 구글 드라이브, 동료평가를 한 DB에 모아 팀원별 기여도를 근거와 함께 보여주는 웹앱의 설계와 일정입니다. 백엔드는 Rust, 프론트엔드는 TypeScript입니다.
>
> 이 문서는 프로젝트를 처음 보는 개발자(또는 AI)가 이 파일만 읽고 구현할 수 있도록 작성했습니다. 원본 Page: https://cursor.com/canvas/store-3d1e579b-d403-4344-b406-9d3ad82e5b6f/0fafe48b-366d-4e40-964f-b81b587a4301
>
> 작성일: 2026-11-27 (KST). 시간은 모두 한국 시간(KST, UTC+9) 기준입니다. DB에는 `DATETIME`을 KST 기준으로 저장합니다(서버 `TZ=Asia/Seoul`, RDS 파라미터 `time_zone=Asia/Seoul`).

## 목차

- 0. 프로젝트 목표와 용어 정리
- 1. 과제 조건 요약
- 2. 개요와 차별점
- 3. 데이터 수집 방식
- 4. 지표와 점수 계산
- 5. 시스템 구조
- 6. 개발 환경
- 7. ERD와 테이블 설계
- 8. 주요 SQL
- 9. REST API
- 10. 화면 구성
- 11. 역할 분담
- 12. 일정
- 13. 위험 요소와 대응
- 14. 보고서 목차
- 부록 A. 레포 폴더 구조
- 부록 B. 개발 환경 준비 (설치와 외부 서비스 설정)
- 부록 C. 환경변수(.env) 목록
- 부록 D. 전체 DDL (모든 테이블) + DynamoDB 테이블 정의
- 부록 E. 카카오톡 파싱 명세
- 부록 F. 디스코드 수집 알고리즘
- 부록 G. 깃허브 수집과 제외 규칙
- 부록 H. 구글 Drive Activity 요청 예시
- 부록 I. LLM 분류 프롬프트와 출력 JSON 스키마
- 부록 J. 점수 계산 공식 (정규화, 가중치, 분류 기준)
- 부록 K. REST API 상세 (요청/응답 JSON, 오류)
- 부록 L. 프론트엔드 화면별 컴포넌트와 호출 API
- 부록 M. 단계별 구현 순서와 완료 기준
- 부록 N. 테스트 계획과 샘플 데이터
- 부록 O. EC2 배포

---

## 0. 프로젝트 목표와 용어 정리

### 목표

팀 프로젝트에서 팀원이 실제로 남긴 활동 기록(대화, 코드, 문서, 동료평가)을 한 DB에 모아 팀원별 기여도 점수와 그 근거를 보여주는 웹앱을 만든다. 점수는 "판정"이 아니라 "근거 자료"다. 과제 필수 요건인 AWS RDS MySQL을 핵심 저장소로 쓰고, 대화 원문만 DynamoDB에 따로 둔다.

### 범위 (만드는 것 / 안 만드는 것)

- 만드는 것: 회원·팀 관리, 카톡 파일 업로드 파싱, 디스코드 REST 수집, 깃허브 수집, 드라이브 활동 수집, LLM 메시지 분류, 점수 계산, 대시보드, 개인 근거 화면, 동료평가 폼.
- 안 만드는 것: 디스코드 상시 접속 봇(게이트웨이), 슬래시 명령어, 실시간 알림, 모바일 앱, 노션 연동(추후 확장).

### 용어

| 용어 | 뜻 |
|---|---|
| 팀(team) | 하나의 팀 프로젝트 단위. 팀장 1명 + 팀원 |
| 팀원(member) | `team_members` 한 행. 같은 사용자라도 팀마다 member_id가 다름 |
| 외부 계정(external account) | 카톡 표시이름, 디스코드 user id, 깃허브 login, 구글 people ID처럼 외부 서비스에서 사람을 가리키는 값 |
| 매핑(mapping) | 외부 계정을 우리 팀원(member)에 연결하는 일 |
| 데이터 소스(data source) | 팀이 연결한 단톡방 파일, 디스코드 서버(채널), 깃허브 레포, 드라이브 폴더 |
| 수집 작업(collection job) | 데이터 소스 하나를 한 번 수집하는 실행. 진행률을 가짐 |
| 커서(cursor) | 증분 수집용 마지막 위치. 디스코드는 마지막 message id, 깃허브는 마지막 커밋 시각, 드라이브는 마지막 활동 시각 |
| 실질 메시지 | LLM 분류 결과가 업무·일정·질문·답변인 메시지 |
| 미응답 | 자신을 멘션한 질문에 6시간 안에 한 마디도 하지 않은 경우 (카톡은 읽음 정보가 없음) |
| 팀 평균 대비(%) | 본인 총점 ÷ 팀 평균 총점 × 100 |
| 무임승차 의심 | 팀 평균 대비 40% 미만. 최종 판정이 아닌 표시 |
| 원문 | 메시지 텍스트. DynamoDB에만 저장하고 RDS에는 저장하지 않음 |

---

## 1. 과제 조건 요약

| 항목 | 내용 |
|---|---|
| 팀 구성 | 3~5명 (이 계획은 4명 기준) |
| 필수 DB | AWS RDS MySQL |
| 실행 환경 | 로컬 PC 또는 EC2 |
| 기술 스택 | 백엔드 Rust (Axum, sqlx), 프론트엔드 TypeScript (React, Vite) |
| 제출물 | 보고서 (개요, ERD, 환경 및 코드, 주요 SQL, 회고) + 소스 코드 |
| 제출 | 팀장이 e-class에 2026-12-09 23:59까지 |
| 발표 | 2026-12-10 |
| 배점 | 보고서 40, 발표 40, 동료 기여도 평가 20 |
| 동료평가 규칙 | A/B/C 등급, 자기 평가 불가, 서로 다른 등급 2개 이상 |

---

## 2. 개요와 차별점

팀플에서 누가 얼마나 일했는지는 보통 동료평가 감으로만 정해집니다. 이 시스템은 팀이 실제로 쓰는 도구의 기록을 모아, 팀원별 기여도를 숫자와 근거로 보여줍니다.

| 기존 도구 | 하는 일 | 한계 |
|---|---|---|
| contribcheck | 깃 레포 기여 근거 (살아남은 줄, PR) | 깃만 봄 |
| EquiGrade | 팀 평균 대비 리더/기여자/소극적/무임승차 분류 | 깃만 봄 |
| Git Reporter (논문) | 학생 팀플 커밋 공정 측정 | 깃만 봄 |
| project-pulse | 수업용 팀 관리 + 동료평가 | 대화·드라이브 없음 |
| kakaotalk-chat-parser 등 | 카톡 내보내기 파싱, 대화 통계 | 기여도와 연결 안 됨 |

> **차별점:** 깃허브, 카톡·디스코드 대화, 구글 드라이브 활동, 동료평가 네 가지를 한 DB에 모아 하나의 기여도 점수로 합친 도구는 찾지 못했습니다. 깃 기록에 채팅과 동료평가를 함께 보면 개인 기여를 더 잘 설명한다는 연구(ACM, 아래 링크)가 동기입니다.

참고 링크:

1. [GitHub, 채팅, 동료평가를 결합한 개인 기여 평가 연구](https://dl.acm.org/doi/full/10.1145/3593592) (ACM Digital Library)
2. [Git Reporter: 학생 팀 기여도 측정 도구](https://dl.acm.org/doi/pdf/10.1145/3626252.3630785) (ACM Digital Library)
3. [contribcheck](https://github.com/arjunrhetoric/contribcheck) (GitHub)
4. [EquiGrade](https://github.com/aakashagr22/EquiGrade) (GitHub)
5. [project-pulse](https://github.com/Washingtonwei/project-pulse) (GitHub)
6. [kakaotalk-chat-parser (파싱 규칙 참고용)](https://github.com/verycosy/kakaotalk-chat-parser) (GitHub)

---

## 3. 데이터 수집 방식

### 3.1 카카오톡: 내보내기 파일 업로드

1. **파일 업로드**: 단톡방 '대화 내보내기' .txt (안드로이드, 아이폰, 윈도우 형식). 맥·PC의 CSV도 받음.
2. **Rust로 파싱**: `regex` 크레이트로 형식별 패턴 판별, 패턴에 안 맞는 줄은 직전 메시지에 이어 붙임. 사진·삭제·입장 같은 시스템 메시지는 따로 표시.
3. **원문은 DynamoDB**: PK `room_id`, SK `timestamp#seq`. 원문 텍스트는 RDS에 넣지 않음.
4. **LLM 분류**: 50~100개씩 묶어 업무/일정/질문/답변/잡담/기타로 분류하고 요약. API 키는 서버 환경변수로만.
5. **집계는 RDS**: 팀원·날짜·카테고리별 개수와 응답 시간을 `chat_message_stats`에 저장.

`kakaotalk-chat-parser`(TypeScript)는 직접 쓰지 않고, 형식별 정규식과 여러 줄 처리 규칙을 참고만 합니다. (상세 명세: 부록 E)

```rust
// 카톡 내보내기 줄 판별 (Rust regex 크레이트, 포맷별 패턴)
// Android:  2026년 11월 28일 오후 2:03, 홍길동 : 내용
// iPhone:   2026. 11. 28. 오후 2:03, 홍길동 : 내용
// Windows:  [홍길동] [오후 2:03] 내용   (날짜는 "--- 2026년 11월 28일 토요일 ---" 구분선)
static ANDROID: Lazy<Regex> = Lazy::new(|| Regex::new(
  r"^(\d{4})년 (\d{1,2})월 (\d{1,2})일 (오전|오후) (\d{1,2}):(\d{2}), (.+?) : (.*)$").unwrap());
static IOS: Lazy<Regex> = Lazy::new(|| Regex::new(
  r"^(\d{4})\. (\d{1,2})\. (\d{1,2})\. (오전|오후) (\d{1,2}):(\d{2}), (.+?) : (.*)$").unwrap());
static WIN: Lazy<Regex> = Lazy::new(|| Regex::new(
  r"^\[(.+?)\] \[(오전|오후) (\d{1,2}):(\d{2})\] (.*)$").unwrap());
// 어떤 패턴에도 안 맞는 줄은 직전 메시지에 이어 붙임(여러 줄 메시지)
```

### 3.2 디스코드: 봇 초대 + 웹 버튼 수집

1. **봇 초대**: 웹의 '디스코드 봇 추가' 버튼 = OAuth2 초대 링크. `state`에 팀 ID를 실어 서버 ID와 팀을 자동 연결.
2. **권한 최소화**: 메시지 읽기(View Channel)와 메시지 기록 보기(Read Message History)만 요청.
3. **Message Content Intent 켜기**: 개발자 포털에서 켜지 않으면 메시지 내용이 빈칸으로 옴.
4. **'디스코드 대화 불러오기' 버튼**: Rust 서버가 `reqwest`로 Discord REST를 봇 토큰으로 호출. 100개씩 페이지, 429면 대기 후 재시도, 진행률 표시.
5. **증분 수집**: 마지막 message id를 `data_sources.last_cursor`에 저장, 다음엔 그 뒤만 가져옴.

봇이 디스코드에 계속 접속해 있을 필요가 없어서 게이트웨이 연결이나 상시 프로세스가 필요 없습니다. (상세 알고리즘: 부록 F)

```rust
// Discord REST: 채널 과거 메시지 100개씩 (봇 상시 접속 불필요)
let mut before: Option<String> = None;
loop {
    let mut url = format!("https://discord.com/api/v10/channels/{ch}/messages?limit=100");
    if let Some(b) = &before { url.push_str(&format!("&before={b}")); }
    let res = http.get(&url)
        .header("Authorization", format!("Bot {}", cfg.discord_bot_token))
        .send().await?;
    if res.status() == 429 {                       // 속도 제한
        let wait: RetryAfter = res.json().await?;
        tokio::time::sleep(Duration::from_secs_f64(wait.retry_after)).await;
        continue;
    }
    let page: Vec<DiscordMessage> = res.json().await?;
    if page.is_empty() { break; }
    before = page.last().map(|m| m.id.clone());
    save_to_dynamo(&dynamo, &page).await?;
    update_job_progress(&pool, job_id, page.len()).await?;   // 웹에 "1,200개 완료" 표시
}
// 증분 수집은 data_sources.last_cursor(마지막 message id)로 ?after= 사용
```

### 3.3 깃허브

- GitHub REST API로 커밋, 추가·삭제 줄 수, PR, 이슈, 리뷰를 수집 (레포 공개 또는 토큰).
- 로컬 클론이 가능하면 `git log --numstat`도 대안.
- 제외: lock 파일, `dist`·`build`, 바이너리, 머지 커밋, 봇 계정, 포맷팅만 바꾼 커밋.
- 날짜별로 묶어 `git_daily_stats`에 저장하고, 활동한 날 수도 계산.

(상세: 부록 G)

### 3.4 구글 드라이브

- 팀원 한 명이 웹에서 구글 로그인 1회 (Drive Activity API, 읽기 전용 범위).
- 팀 폴더 ID 하나로 폴더 안의 업로드, 수정, 이름 변경, 이동, 삭제, 댓글 기록을 가져옴.
- 활동자는 `people/숫자` ID로 오므로 `external_accounts`에서 팀원과 매핑.
- 매핑 안 된 ID는 '매핑 대기'로 두고 팀장이 화면에서 연결.

(상세: 부록 H)

### 3.5 동료평가

- 웹 폼에서 자기를 뺀 팀원 전원에게 A/B/C 부여 + 한 줄 사유.
- 제출 전 프론트에서 검사, 서버와 DB CHECK 제약으로 한 번 더 검사.
- 규칙: 자기 평가 금지, 팀원 전원 평가, 서로 다른 등급 2개 이상.

---

## 4. 지표와 점수 계산

| 영역 | 지표 | 가중치 |
|---|---|---|
| 대화 | 메시지 수, 실질 메시지 비율(업무·일정·질문·답변), 응답 시간, 미응답률, 회의·일정 참여 | 25% |
| 코드 | 커밋 수, 변경 줄 수(제외 규칙 적용), 활동 일수, PR·이슈·리뷰 | 30% |
| 문서 | 드라이브 업로드·수정·댓글 수, 관여한 파일 수 | 20% |
| 꾸준함 | 주차별 활동 분포 (마감 직전 몰아치기 감점) | 10% |
| 동료평가 | A=3, B=2, C=1 평균 | 15% |

각 지표는 팀 안에서 최댓값 대비 0~100으로 정규화하고 가중 합산합니다. 가중치는 설정 화면에서 팀이 바꿀 수 있게 합니다. 카톡은 읽음 정보가 없어서, 질문 뒤 일정 시간 안에 답하지 않은 경우만 미응답으로 셉니다. (정확한 공식: 부록 J)

| 팀 평균 대비 | 분류 |
|---|---|
| 120% 이상 | 리더 |
| 80% 이상 | 기여자 |
| 40% 이상 | 소극적 |
| 40% 미만 ⚠️ | 무임승차 의심 ⚠️ |

> ℹ️ 점수는 판정이 아니라 근거 자료로 보여줍니다. 각 분류 옆에 어떤 기록(커밋, 대화 요약, 드라이브 활동)에서 나왔는지 함께 띄웁니다.

---

## 5. 시스템 구조

```mermaid
flowchart LR
  fe["웹 프론트엔드<br/>React + Vite + TypeScript"] -->|REST JSON| be["Rust 백엔드<br/>Axum + tokio, EC2 또는 로컬"]
  be -->|sqlx| rds[("AWS RDS MySQL<br/>집계·점수·평가")]
  be -->|aws-sdk-dynamodb| ddb[("DynamoDB<br/>대화 원문")]
  be -->|reqwest| llm["LLM API<br/>분류·요약"]
  be -->|reqwest| dc["Discord REST API<br/>봇 토큰"]
  be -->|reqwest| gh["GitHub API"]
  be -->|reqwest| gd["Drive Activity API<br/>Google OAuth"]
```

프론트 빌드 결과물은 Axum이 정적 파일로 같이 서빙하면 EC2 한 대로 끝납니다. 수집 작업은 `tokio::spawn`으로 백그라운드 실행하고 진행 상황은 `collection_jobs`에 기록합니다.

---

## 6. 개발 환경

| 구분 | 선택 |
|---|---|
| 백엔드 | Rust stable, Axum, tokio, sqlx(MySQL), aws-sdk-dynamodb, reqwest, regex, serde |
| 프론트엔드 | TypeScript, React, Vite, React Router, 차트는 Recharts |
| DB | AWS RDS MySQL 8, DynamoDB(온디맨드) |
| 실행 | 로컬 개발 후 EC2(Amazon Linux)에 바이너리 배포 |
| 설정 | `.env`에 DB URL, 봇 토큰, OAuth 키, LLM 키 (깃에 올리지 않음) |
| 협업 | GitHub 레포 하나, 브랜치 + PR 리뷰 (이 프로젝트 자체도 측정 대상) |

계획서의 기본 의존성:

```toml
[dependencies]
tokio        = { version = "1", features = ["full"] }
axum         = "0.7"
tower-http   = { version = "0.5", features = ["cors", "fs"] }
sqlx         = { version = "0.8", features = ["runtime-tokio", "tls-rustls", "mysql", "chrono", "rust_decimal"] }
aws-config   = "1"
aws-sdk-dynamodb = "1"
reqwest      = { version = "0.12", features = ["json", "rustls-tls"] }
serde        = { version = "1", features = ["derive"] }
serde_json   = "1"
regex        = "1"
chrono       = { version = "0.4", features = ["serde"] }
oauth2       = "4"
dotenvy      = "0.15"
tracing      = "0.1"
```

구현에 필요한 전체 의존성(위 목록 + 추가분)은 6.1에 있습니다.

### 6.1 정확한 크레이트/패키지 목록

버전은 semver 범위입니다. 처음 빌드할 때 생기는 `Cargo.lock`, `package-lock.json`을 반드시 커밋해서 팀원 모두 같은 버전을 쓰게 합니다. 아래보다 새 메이저 버전이 나와 있으면 API가 다를 수 있으니 계획서 버전을 그대로 씁니다.

`backend/Cargo.toml` 전체:

```toml
[package]
name = "contrib-backend"
version = "0.1.0"
edition = "2021"
rust-version = "1.80"

[dependencies]
tokio        = { version = "1", features = ["full"] }
axum         = { version = "0.7", features = ["multipart", "macros"] }
axum-extra   = { version = "0.9", features = ["cookie"] }
tower        = "0.4"
tower-http   = { version = "0.5", features = ["cors", "fs", "trace", "limit"] }
sqlx         = { version = "0.8", features = ["runtime-tokio", "tls-rustls", "mysql", "chrono", "rust_decimal", "macros", "migrate"] }
rust_decimal = "1"
aws-config   = { version = "1", features = ["behavior-version-latest"] }
aws-sdk-dynamodb = "1"
reqwest      = { version = "0.12", default-features = false, features = ["json", "rustls-tls"] }
serde        = { version = "1", features = ["derive"] }
serde_json   = "1"
regex        = "1"
once_cell    = "1"            # Lazy<Regex> (std::sync::LazyLock로 대체 가능)
chrono       = { version = "0.4", features = ["serde"] }
chrono-tz    = "0.10"
oauth2       = "4"
dotenvy      = "0.15"
tracing      = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
thiserror    = "1"
anyhow       = "1"
argon2       = "0.5"          # 비밀번호 해시
jsonwebtoken = "9"            # 로그인 토큰 (httpOnly 쿠키에 저장)
hmac         = "0.12"         # OAuth state 서명, 이름 해시
sha2         = "0.10"
hex          = "0.4"
base64       = "0.22"
uuid         = { version = "1", features = ["v4"] }
csv          = "1"            # 카톡 CSV 내보내기
encoding_rs  = "0.8"          # 윈도우 내보내기가 CP949(EUC-KR)인 경우 변환
rand         = "0.8"
aes-gcm      = "0.10"         # 구글 refresh token 암호화 저장

[dev-dependencies]
tokio-test = "0.4"
```

`frontend/package.json`의 의존성:

```json
{
  "name": "contrib-frontend",
  "private": true,
  "type": "module",
  "scripts": {
    "dev": "vite",
    "build": "tsc -b && vite build",
    "preview": "vite preview",
    "test": "vitest run"
  },
  "dependencies": {
    "react": "^18.3.1",
    "react-dom": "^18.3.1",
    "react-router-dom": "^6.26.0",
    "recharts": "^2.12.7",
    "@tanstack/react-query": "^5.51.0"
  },
  "devDependencies": {
    "typescript": "^5.5.4",
    "vite": "^5.4.0",
    "@vitejs/plugin-react": "^4.3.1",
    "@types/react": "^18.3.3",
    "@types/react-dom": "^18.3.0",
    "vitest": "^2.0.5"
  }
}
```

도구 버전: Rust stable 1.80 이상, Node.js 20 LTS 이상, MySQL 8.0, AWS CLI v2.

---

## 7. ERD와 테이블 설계

아래 mermaid 코드를 보고서와 발표 자료에 그대로 붙여 그림으로 만들 수 있습니다.

```mermaid
erDiagram
  users ||--o{ team_members : joins
  teams ||--o{ team_members : has
  users ||--o{ external_accounts : links
  teams ||--o{ data_sources : connects
  data_sources ||--o{ collection_jobs : runs
  data_sources ||--o{ git_daily_stats : aggregates
  data_sources ||--o{ drive_activities : tracks
  team_members ||--o{ chat_message_stats : daily
  message_categories ||--o{ chat_message_stats : classifies
  team_members ||--o{ git_daily_stats : daily
  team_members ||--o{ drive_activities : does
  team_members ||--o{ peer_evaluations : evaluator
  team_members ||--o{ peer_evaluations : evaluatee
  team_members ||--o{ contribution_scores : scored

  users { BIGINT user_id PK
    VARCHAR email UK
    VARCHAR display_name
    DATETIME created_at }
  teams { BIGINT team_id PK
    VARCHAR name
    VARCHAR course_code
    BIGINT leader_user_id FK
    DATETIME created_at }
  team_members { BIGINT member_id PK
    BIGINT team_id FK
    BIGINT user_id FK
    ENUM role
    DATETIME consent_at }
  external_accounts { BIGINT account_id PK
    BIGINT user_id FK
    ENUM provider
    VARCHAR external_key
    VARCHAR external_name }
  data_sources { BIGINT source_id PK
    BIGINT team_id FK
    ENUM provider
    VARCHAR external_ref
    VARCHAR last_cursor }
  collection_jobs { BIGINT job_id PK
    BIGINT source_id FK
    ENUM status
    INT fetched_count
    DATETIME started_at }
  message_categories { TINYINT category_id PK
    VARCHAR name
    DECIMAL weight }
  chat_message_stats { BIGINT member_id PK
    DATE stat_date PK
    ENUM provider PK
    TINYINT category_id PK
    INT msg_count
    BIGINT reply_sec_sum
    INT reply_count
    INT mentioned_questions
    INT unanswered }
  git_daily_stats { BIGINT source_id PK
    BIGINT member_id PK
    DATE stat_date PK
    INT commits
    INT lines_added
    INT lines_deleted
    INT prs
    INT reviews }
  drive_activities { BIGINT activity_id PK
    BIGINT source_id FK
    BIGINT member_id FK
    VARCHAR file_id
    VARCHAR file_title
    ENUM action
    DATETIME occurred_at }
  peer_evaluations { BIGINT eval_id PK
    BIGINT team_id FK
    BIGINT evaluator_id FK
    BIGINT evaluatee_id FK
    CHAR grade }
  contribution_scores { BIGINT score_id PK
    BIGINT member_id FK
    DATE calc_date
    DECIMAL consistency_score
    DECIMAL total_score
    ENUM label }
```

| 테이블 | 역할 | 키 |
|---|---|---|
| users | 웹 회원 | PK user_id, UK email |
| teams | 팀 (과목 코드 포함) | PK team_id, FK leader_user_id |
| team_members | 팀-회원 연결, 동의 시각 | PK member_id, UK (team_id, user_id) |
| external_accounts | 카톡 이름·디스코드 ID·깃 login·구글 ID 매핑 | UK (provider, external_key) |
| data_sources | 팀이 연결한 단톡방·서버·레포·폴더, 증분 커서 | PK source_id, FK team_id |
| collection_jobs | 수집 실행 기록과 진행률 | PK job_id, FK source_id |
| message_categories | 업무/일정/질문/답변/잡담/기타와 가중치 | PK category_id |
| chat_message_stats | 팀원·날짜·채널·카테고리별 대화 집계 | 복합 PK 4개 컬럼 |
| git_daily_stats | 레포·팀원·날짜별 커밋·줄 수·PR·리뷰 | 복합 PK (source_id, member_id, stat_date) |
| drive_activities | 드라이브 활동 한 건씩 | PK activity_id, UK (source_id, actor_key, file_id, action, occurred_at) |
| peer_evaluations | A/B/C 동료평가 | UK (evaluator_id, evaluatee_id), CHECK |
| contribution_scores | 날짜별 영역 점수·총점·분류 | UK (member_id, calc_date) |

구현용 보조 테이블(부록 D): `team_settings`(가중치), `oauth_tokens`(구글 토큰, 암호화), `chat_summaries`(LLM 요약), `git_commits`(커밋 근거 목록), `identity_candidates`(매핑 대기 목록), `llm_usage`(월 LLM 사용량). 이 6개는 ERD 핵심 12개에 더해 구현 편의를 위해 추가한 것으로, 보고서 ERD에는 넣어도 되고 빼도 됩니다.

### 7.1 DynamoDB 원문 메시지 스키마

```text
테이블: raw_messages  (온디맨드 요금)
PK  room_id   (S)  예) "kakao#<team_id>#<source_id>"  /  "discord#<channel_id>"
SK  ts_seq    (S)  예) "2026-11-28T14:03:00+09:00#0007"
속성
  team_id         (N)
  provider        (S)  KAKAO | DISCORD
  author_key      (S)  카톡 표시이름(해시) 또는 디스코드 user id
  text            (S)  원문 (RDS에는 저장 안 함)
  msg_type        (S)  TEXT | PHOTO | FILE | EMOTICON | DELETED | SYSTEM
  mentions        (L)  멘션 대상 author_key 목록 (미응답 계산용, 없으면 빈 배열)
  reply_to        (S)  디스코드 message_reference id (있으면)
  category        (S)  분류 결과: 업무 | 일정 | 질문 | 답변 | 잡담 | 기타
  category_source (S)  LLM | RULE | FAILED  (LLM 실패/규칙분류 재시도 구분용)
  ttl             (N)  학기 종료 후 자동 삭제용 epoch
GSI1  team_id + ts_seq  → 팀 단위 기간 조회
```

> 참고: DynamoDB에는 `member_id`를 중복 저장하지 않고 `author_key`만 둡니다. RDS `chat_message_stats` 집계 시 서버 메모리에서 `external_accounts` 매핑 테이블과 조인하므로, 팀원 계정을 나중에 연결·수정해도 DynamoDB 대량 `UpdateItem` 없이 즉시 재집계할 수 있습니다.

---

## 8. 주요 SQL

### 8.1 핵심 테이블 생성

아래는 보고서용 핵심 테이블 요약입니다. 실행 순서 문제(`chat_message_stats`가 `message_categories`를, `git_daily_stats`와 `drive_activities`가 `data_sources`를 참조)와 빠진 테이블(`data_sources`, `collection_jobs`, `message_categories` 등)을 보완한, 그대로 실행 가능한 전체 DDL은 부록 D에 있습니다. 실제 마이그레이션은 부록 D를 씁니다.

```sql
CREATE TABLE users (
  user_id      BIGINT AUTO_INCREMENT PRIMARY KEY,
  email        VARCHAR(255) NOT NULL UNIQUE,
  display_name VARCHAR(50)  NOT NULL,
  created_at   DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP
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
  external_key  VARCHAR(100) NOT NULL,  -- 카톡 표시이름 / 디스코드 ID / 깃허브 login / 구글 people ID
  external_name VARCHAR(100),
  UNIQUE KEY uq_provider_key (provider, external_key),
  FOREIGN KEY (user_id) REFERENCES users(user_id) ON DELETE CASCADE
);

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
  chat_score        DECIMAL(5,2), git_score DECIMAL(5,2),
  drive_score       DECIMAL(5,2), consistency_score DECIMAL(5,2),
  peer_score        DECIMAL(5,2),
  total_score       DECIMAL(5,2) NOT NULL,
  ratio_to_avg      DECIMAL(5,2) NOT NULL,   -- 팀 평균 대비 %
  label ENUM('LEADER','CONTRIBUTOR','PASSIVE','FREE_RIDER') NOT NULL,
  UNIQUE KEY uq_member_date (member_id, calc_date),
  FOREIGN KEY (member_id) REFERENCES team_members(member_id) ON DELETE CASCADE
);
```

### 8.2 팀원별 지표 집계

```sql
-- 1) 팀원별 원천 지표 집계 (전체 기간 예시. 실제 점수 계산 시 각 CTE에 `JOIN team_members` 및 `stat_date BETWEEN project_start AND CURDATE()` 필터 추가)
WITH chat AS (
  SELECT c.member_id,
         SUM(c.msg_count) AS msgs,
         SUM(CASE WHEN mc.name IN ('업무','일정','질문','답변') THEN c.msg_count ELSE 0 END)
           / NULLIF(SUM(c.msg_count),0) AS substantive_ratio,
         SUM(c.reply_sec_sum) / NULLIF(SUM(c.reply_count),0) AS avg_reply_sec,
         SUM(c.mentioned_questions) AS mentioned_q,
         SUM(c.unanswered) AS unanswered,
         COUNT(DISTINCT c.stat_date) AS chat_days
  FROM chat_message_stats c
  JOIN message_categories mc ON mc.category_id = c.category_id
  GROUP BY c.member_id
), git AS (
  SELECT member_id, SUM(commits) commits,
         SUM(lines_added + lines_deleted) lines_changed,
         SUM(prs + reviews) pr_review,
         COUNT(DISTINCT CASE WHEN commits > 0 THEN stat_date END) active_days
  FROM git_daily_stats GROUP BY member_id
), drive AS (
  SELECT member_id, COUNT(*) drive_acts
  FROM drive_activities WHERE member_id IS NOT NULL GROUP BY member_id
)
SELECT tm.member_id, u.display_name,
       COALESCE(chat.msgs,0) msgs, COALESCE(chat.substantive_ratio,0) sub_ratio,
       chat.avg_reply_sec, COALESCE(chat.mentioned_q,0) mentioned_q, COALESCE(chat.unanswered,0) unanswered,
       COALESCE(git.commits,0) commits, COALESCE(git.active_days,0) active_days,
       COALESCE(drive.drive_acts,0) drive_acts
FROM team_members tm
JOIN users u ON u.user_id = tm.user_id
LEFT JOIN chat  ON chat.member_id  = tm.member_id
LEFT JOIN git   ON git.member_id   = tm.member_id
LEFT JOIN drive ON drive.member_id = tm.member_id
WHERE tm.team_id = ?;
```

### 8.3 팀 평균 비교 (윈도 함수)

```sql
-- 2) 팀 평균 대비 비율과 순위 (윈도 함수)
SELECT member_id, total_score,
       ROUND(total_score / AVG(total_score) OVER (PARTITION BY team_id) * 100, 1) AS ratio_to_avg,
       RANK()         OVER (PARTITION BY team_id ORDER BY total_score DESC) AS rank_in_team,
       PERCENT_RANK() OVER (PARTITION BY team_id ORDER BY total_score)      AS pct_rank
FROM (
  SELECT tm.team_id, cs.member_id, cs.total_score
  FROM contribution_scores cs
  JOIN team_members tm ON tm.member_id = cs.member_id
  WHERE cs.calc_date = CURDATE() AND tm.team_id = ?
) t;
```

### 8.4 무임승차 후보 찾기

```sql
-- 3) 무임승차 후보: 팀 평균의 40% 미만 + 최근 7일 활동 없음 (코드·대화·드라이브 모두 확인)
SELECT u.display_name, cs.total_score, cs.ratio_to_avg,
       MAX(g.stat_date) AS last_commit, MAX(c.stat_date) AS last_chat,
       DATE(MAX(d.occurred_at)) AS last_drive
FROM contribution_scores cs
JOIN team_members tm ON tm.member_id = cs.member_id
JOIN users u ON u.user_id = tm.user_id
LEFT JOIN git_daily_stats g    ON g.member_id = cs.member_id AND g.commits > 0
LEFT JOIN chat_message_stats c ON c.member_id = cs.member_id
LEFT JOIN drive_activities d   ON d.member_id = cs.member_id
WHERE tm.team_id = ? AND cs.calc_date = CURDATE() AND cs.ratio_to_avg < 40
GROUP BY u.display_name, cs.total_score, cs.ratio_to_avg
HAVING GREATEST(
         COALESCE(MAX(g.stat_date), '1970-01-01'),
         COALESCE(MAX(c.stat_date), '1970-01-01'),
         COALESCE(DATE(MAX(d.occurred_at)), '1970-01-01')
       ) < CURDATE() - INTERVAL 7 DAY;
```

구현 주의: MySQL의 `GREATEST()`는 인자 중 하나라도 NULL이면 NULL을 돌려주므로, 각 영역의 마지막 활동일에 반드시 `COALESCE(..., '1970-01-01')`을 감싸 한 영역만 활동한 팀원이 누락되지 않게 합니다.

### 8.5 동료평가 규칙 검사와 점수화

```sql
-- 4) 동료평가 규칙 검사: 평가자별로 (팀원수-1)명 모두 평가 + 서로 다른 등급 2개 이상
SELECT pe.evaluator_id,
       COUNT(*)                  AS evaluated,
       COUNT(DISTINCT pe.grade)  AS distinct_grades,
       (SELECT COUNT(*) - 1 FROM team_members WHERE team_id = pe.team_id) AS required,
       CASE WHEN COUNT(*) = (SELECT COUNT(*) - 1 FROM team_members WHERE team_id = pe.team_id)
             AND COUNT(DISTINCT pe.grade) >= 2 THEN 'OK' ELSE 'INVALID' END AS status
FROM peer_evaluations pe
WHERE pe.team_id = ?
GROUP BY pe.evaluator_id, pe.team_id;

-- 5) 동료평가 점수화 (A=3, B=2, C=1 평균)
SELECT evaluatee_id,
       AVG(CASE grade WHEN 'A' THEN 3 WHEN 'B' THEN 2 ELSE 1 END) AS peer_avg
FROM peer_evaluations WHERE team_id = ? GROUP BY evaluatee_id;
```

---

## 9. REST API

| 메서드·경로 | 설명 |
|---|---|
| POST /api/auth/signup, /login | 회원가입, 로그인 (세션 쿠키 또는 JWT) |
| POST /api/teams | 팀 생성 |
| POST /api/teams/:id/invite, /join | 팀원 초대 코드 발급, 참여 |
| POST /api/teams/:id/consent | 데이터 수집 동의 |
| GET/PUT /api/teams/:id/accounts | 외부 계정 매핑 조회, 수정 |
| POST /api/teams/:id/kakao/upload | 카톡 내보내기 파일 업로드, 파싱 작업 시작 |
| GET /api/discord/invite-url?team= | 봇 초대 링크 생성 (state = 팀 ID) |
| GET /api/discord/callback | 초대 완료 후 서버 ID 저장 |
| POST /api/teams/:id/discord/fetch | 디스코드 대화 불러오기 (전체 또는 증분) |
| POST /api/teams/:id/github/sync | 깃허브 레포 수집 |
| GET /api/google/auth, /callback | 구글 로그인, 토큰 저장 |
| POST /api/teams/:id/drive/sync | 드라이브 폴더 활동 수집 |
| GET /api/jobs/:jobId | 수집 진행률 (프론트에서 2초마다 확인) |
| POST /api/teams/:id/peer-evaluations | 동료평가 제출 (규칙 검사) |
| POST /api/teams/:id/scores/recalc | 기여도 다시 계산 |
| GET /api/teams/:id/dashboard | 팀원별 점수, 분류, 추이 |
| GET /api/teams/:id/members/:mid/evidence | 개인 근거 (커밋, 대화 요약, 드라이브 활동) |

요청/응답 JSON과 오류 코드, 구현에 필요한 보조 엔드포인트는 부록 K에 있습니다.

---

## 10. 화면 구성

1. 로그인 / 회원가입
2. 내 팀 목록, 팀 만들기, 초대 코드로 참여
3. 팀 설정: 데이터 수집 동의, 외부 계정 매핑, 가중치 조정
4. 데이터 연결: 카톡 파일 업로드, 디스코드 봇 추가와 '디스코드 대화 불러오기', 깃허브 레포 입력, 구글 로그인과 폴더 ID
5. 수집 진행 상황: 작업별 상태와 '1,200개 완료' 같은 진행률
6. 팀 대시보드: 팀원별 총점, 팀 평균 대비 %, 분류, 주차별 추이 차트
7. 개인 근거 화면: 영역별 점수와 근거 기록, LLM 대화 요약
8. 동료평가 폼: A/B/C 선택, 규칙 실시간 검사

(화면별 컴포넌트와 호출 API: 부록 L)

---

## 11. 역할 분담 (4명 기준)

| 역할 | 주요 업무 |
|---|---|
| 백엔드·DB | RDS 스키마와 마이그레이션, Axum 서버 골격, 인증, 점수 계산 SQL, EC2 배포 |
| 수집기 | 카톡 파서(Rust regex), Discord REST 수집, GitHub API 수집, 증분 커서와 작업 상태 |
| LLM·분석 | DynamoDB 저장, LLM 분류·요약 배치, Drive Activity 연동, 지표 정규화와 가중치 |
| 프론트·보고서 | React + TypeScript 화면, 차트, 동료평가 폼, 보고서와 발표 자료 정리 |

5명이면 프론트와 보고서를 나누고, 3명이면 LLM·분석을 수집기와 백엔드가 나눠 맡습니다.

---

## 12. 일정 (11/28~12/10)

| 날짜 | 할 일 |
|---|---|
| 11/28 (토) | 주제 확정, 레포·AWS 계정·RDS 생성 |
| 11/29 (일) | ERD 확정, CREATE TABLE 작성, Axum·sqlx 연결 확인, Vite 프로젝트 생성 |
| 11/30 (월) | 회원·팀·초대 API, 디스코드 봇 등록(Intent 설정), 구글 OAuth 테스트 사용자 등록 |
| 12/1 (화) | 카톡 파서와 DynamoDB 저장, 디스코드 REST 수집 |
| 12/2 (수) | 깃허브 수집과 제외 규칙, 드라이브 활동 수집, 계정 매핑 화면 |
| 12/3 (목) | LLM 분류 배치, 대화 집계를 RDS로, 수집 진행률 표시 |
| 12/4 (금) | 점수 계산 SQL과 분류, 대시보드 API, 동료평가 폼과 검사 |
| 12/5 (토) | 대시보드·개인 근거 화면, 우리 팀 실제 데이터로 시험 |
| 12/6 (일) | EC2 배포, 버그 수정, 주요 SQL 결과 캡처 |
| 12/7 (월) | 보고서 초안 (개요, ERD, 환경 및 코드, 주요 SQL) |
| 12/8 (화) | 발표 자료, 시연 영상 녹화, 회고 작성 |
| 12/9 (수) | 최종 점검, 팀장 e-class 제출 (23:59 마감, 낮에 미리 제출) |
| 12/10 (목) | 발표, 동료 기여도 평가 |

> **MVP 우선순위 (일정 지연 시 컷라인)** — 실개발 기간이 약 8~9일이므로 우선순위를 지켜 진행합니다.
> - **P0 (필수 완료)**: 회원·팀·동의, 카톡 업로드·파싱·DynamoDB, 깃허브 수집, 외부 계정 매핑, LLM(또는 규칙 기반) 분류·집계, 점수 계산·대시보드·근거 화면, 동료평가, 보고서용 SQL 캡처.
> - **P1 (권장)**: 디스코드 REST 수집(전체/증분), EC2 배포.
> - **P2 (여유 시 / 대안 허용)**: 구글 드라이브 Activity 연동(EC2 HTTPS 설정이 지체되면 로컬 PC에서 수집해 같은 RDS에 적재하는 방식으로 대체).

---

## 13. 위험 요소와 대응

| 위험 | 대응 |
|---|---|
| 개인정보 | 수집 전 팀원 동의 기록(대화 원문이 마스킹 후 외부 LLM으로 분류·요약 전송됨을 명시), 동의 철회 시 DynamoDB GSI1 조회로 본인 원문 및 RDS 집계 삭제, 화면·보고서에는 이름 마스킹, 원문은 RDS에 안 넣고 DynamoDB TTL로 학기 후 삭제. |
| 카톡 형식 변경 | 형식별 정규식을 분리하고, 파싱 실패 줄 수를 업로드 결과에 보여줌. CSV 업로드도 지원. |
| 디스코드 Intent 누락 | Message Content Intent를 켜지 않으면 내용이 빈칸. 수집 첫 페이지에서 내용이 전부 비면 경고 표시. |
| 구글 OAuth 검증·HTTPS | 앱 검증 없이 '테스트 사용자'로 팀원 계정만 등록(최대 100명). EC2에서는 HTTP 리디렉션이 막히므로 Caddy+HTTPS 또는 로컬 수집 후 RDS 공유로 대응. |
| LLM 비용 | 메시지를 묶어 배치로 분류, 요약만 저장, 이미 분류한 메시지는 다시 안 보냄. 상한 초과 시 규칙 기반 분류로 자동 전환. |
| Rust 학습 부담 | `sqlx::query!` 컴파일 타임 매크로는 빌드 시 DB 연결(또는 `.sqlx` 오프라인 캐시)이 필요해 초기 장벽이 높으므로, **런타임 `sqlx::query` / `sqlx::query_as`**를 기본으로 사용하고 통합 테스트로 검증. 골격과 공통 에러 처리를 첫 이틀에 한 사람이 먼저 만들어 공유. |
| 점수 오해 | 점수는 근거 자료라는 문구를 대시보드에 고정, 가중치 공개. |

---

## 14. 보고서 목차

| 과제 필수 항목 | 보고서에 넣을 내용 |
|---|---|
| 개요 | 문제 정의, 기존 도구와 차별점, ACM 연구 근거, 기능 요약 |
| ERD | mermaid ERD 그림, 테이블별 설명, 정규화와 키 선택 이유, DynamoDB를 원문용으로 나눈 이유 |
| 환경 및 코드 | 구조도, Rust·TypeScript 스택, RDS·EC2 설정, 수집기 핵심 코드(카톡 정규식, 디스코드 페이지 수집) |
| 주요 SQL | CREATE TABLE, 팀원별 집계, 윈도 함수 평균 비교, 무임승차 후보, 동료평가 규칙 검사와 실행 결과 캡처 |
| 회고 | 잘된 점, 어려웠던 점(Rust, OAuth, 형식 파싱), 우리 팀에 직접 적용해 본 결과, 향후 개선 방향(`oauth_states` 1회용 nonce, `token_version` 기반 JWT 즉시 무효화, 로그인 Rate Limit, 대용량 팀 매핑 비동기화, 노션 연동) |

제출 체크리스트 (상태: 2026-11-27 기준 모두 미완료):

- [ ] 보고서 PDF (5개 필수 항목 포함) (12/9 23:59)
- [ ] 소스 코드 (레포 링크 또는 zip, `.env` 제외) (12/9 23:59)
- [ ] 발표 자료와 시연 (12/10)

---

# 부록 (구현 명세)

## 부록 A. 레포 폴더 구조

레포 하나(모노레포)에 백엔드와 프론트를 같이 둡니다.

```text
contrib-eval/
├── README.md
├── .gitignore                 # .env, target/, node_modules/, dist/
├── .env.example               # 부록 C 변수 목록 (값은 비움)
├── backend/
│   ├── Cargo.toml
│   ├── Cargo.lock
│   ├── migrations/
│   │   └── 0001_schema.sql    # 부록 D 전체 DDL (운영/개발 공통 자동 마이그레이션)
│   ├── seeds/
│   │   └── dev_seed.sql       # 부록 N 개발용 샘플 데이터 (migrations/에 넣지 않음!)
│   ├── tests/
│   │   ├── fixtures/          # 카톡 샘플 txt/csv, 디스코드 샘플 JSON
│   │   ├── kakao_parser.rs
│   │   └── scoring.rs
│   └── src/
│       ├── main.rs            # 설정 로드, 풀 생성, 라우터 조립, 서버 실행
│       ├── config.rs          # .env → Config 구조체
│       ├── state.rs           # AppState { pool: MySqlPool, dynamo, http: reqwest::Client, cfg }
│       ├── error.rs           # AppError → HTTP 응답 (부록 K 오류 형식)
│       ├── auth/
│       │   ├── mod.rs         # signup/login/logout/me 핸들러
│       │   ├── jwt.rs         # 토큰 발급·검증
│       │   └── extractor.rs   # AuthUser 추출기, 팀 권한 확인(require_member/require_leader)
│       ├── routes/
│       │   ├── mod.rs         # Router::new().nest("/api", ...)
│       │   ├── teams.rs       # 팀, 초대, 참여, 동의, 설정
│       │   ├── accounts.rs    # 외부 계정 매핑
│       │   ├── sources.rs     # 데이터 소스 목록·삭제
│       │   ├── kakao.rs       # 업로드
│       │   ├── discord.rs     # 초대 링크, 콜백, 채널 목록, 수집
│       │   ├── github.rs      # 레포 등록, 수집
│       │   ├── google.rs      # OAuth, 드라이브 수집
│       │   ├── jobs.rs        # 진행률
│       │   ├── peer.rs        # 동료평가
│       │   └── scores.rs      # 재계산, 대시보드, 근거
│       ├── collectors/
│       │   ├── kakao.rs       # 부록 E 파서
│       │   ├── discord.rs     # 부록 F
│       │   ├── github.rs      # 부록 G
│       │   └── drive.rs       # 부록 H
│       ├── llm/
│       │   ├── mod.rs         # 배치 분류·요약 (부록 I)
│       │   └── prompt.rs
│       ├── analysis/
│       │   ├── chat_stats.rs  # 원문 → chat_message_stats 집계 (응답 시간, 미응답)
│       │   └── scoring.rs     # 부록 J 점수 계산
│       ├── repo/              # sqlx 쿼리 모음 (테이블별)
│       │   ├── users.rs  teams.rs  members.rs  accounts.rs  sources.rs
│       │   ├── jobs.rs   chat.rs   git.rs      drive.rs     peer.rs  scores.rs
│       └── dynamo.rs          # raw_messages put/query
└── frontend/
    ├── package.json
    ├── tsconfig.json
    ├── vite.config.ts         # dev 서버 /api → http://localhost:8080 프록시
    ├── index.html
    └── src/
        ├── main.tsx           # QueryClientProvider + RouterProvider
        ├── router.tsx         # 부록 L 경로
        ├── api/
        │   ├── client.ts      # fetch 래퍼 (credentials: 'include', 오류 형식 처리)
        │   └── types.ts       # 부록 K 응답 타입
        ├── pages/
        │   ├── LoginPage.tsx  SignupPage.tsx  TeamsPage.tsx
        │   ├── TeamSettingsPage.tsx  ConnectPage.tsx  JobsPage.tsx
        │   ├── DashboardPage.tsx  EvidencePage.tsx  PeerEvalPage.tsx
        ├── components/
        │   ├── ScoreTable.tsx  TrendChart.tsx  RoleBadge.tsx  JobProgress.tsx
        │   ├── AccountMappingTable.tsx  WeightSliders.tsx  GradePicker.tsx
        │   └── EvidenceList.tsx  DisclaimerBanner.tsx
        └── utils/
            ├── mask.ts        # 이름 마스킹 (홍길동 → 홍*동)
            └── peerRules.ts   # 동료평가 규칙 검사 (서버와 같은 규칙)
```

`vite.config.ts`:

```ts
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  server: { port: 5173, proxy: { "/api": "http://localhost:8080" } },
  build: { outDir: "dist" },
});
```

`main.rs` 골격:

```rust
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt().with_env_filter("info").init();
    let cfg = config::Config::from_env()?;
    let pool = sqlx::mysql::MySqlPoolOptions::new()
        .max_connections(10)
        .connect(&cfg.database_url).await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    // 이전 실행에서 비정상 종료·재시작으로 고착된 작업을 FAILED로 정리 (409 JOB_RUNNING 영구 잠금 방지)
    sqlx::query("UPDATE collection_jobs SET status='FAILED', message='서버 재시작으로 중단됨', finished_at=NOW() WHERE status IN ('QUEUED','RUNNING')")
        .execute(&pool).await?;
    let aws = aws_config::load_from_env().await;
    let dynamo = aws_sdk_dynamodb::Client::new(&aws);
    let http = reqwest::Client::builder().user_agent("contrib-eval/0.1").build()?;
    let state = state::AppState::new(pool, dynamo, http, cfg.clone());

    let app = axum::Router::new()
        .nest("/api", routes::router())
        .fallback_service(tower_http::services::ServeDir::new(&cfg.static_dir)
            .fallback(tower_http::services::ServeFile::new(format!("{}/index.html", cfg.static_dir))))
        .layer(tower_http::limit::RequestBodyLimitLayer::new(30 * 1024 * 1024)) // 카톡 파일 30MB
        .layer(tower_http::trace::TraceLayer::new_for_http())
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&cfg.bind_addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
```

수집 작업 공통 패턴: 핸들러는 `collection_jobs`에 `QUEUED` 행을 만들고 `job_id`를 바로 돌려준 뒤 `tokio::spawn`으로 작업을 실행합니다. 작업은 시작 시 `RUNNING`, 페이지마다 `fetched_count` 갱신, 끝나면 `DONE`(또는 `FAILED` + `message`)으로 바꿉니다. 같은 `source_id`에 `RUNNING` 작업이 있으면 새 작업을 거절합니다(409).

---

## 부록 B. 개발 환경 준비 (설치와 외부 서비스 설정)

### B.1 로컬 도구 설치

1. Rust: `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh` 후 `rustup default stable`. 윈도우는 rustup-init.exe와 Visual Studio Build Tools(C++).
2. Node.js 20 LTS: https://nodejs.org 또는 `nvm install 20`.
3. MySQL 클라이언트: `mysql` CLI 또는 MySQL Workbench.
4. AWS CLI v2: `aws configure`로 액세스 키, 리전 `ap-northeast-2`(서울).
5. sqlx CLI(선택): `cargo install sqlx-cli --no-default-features --features mysql,rustls`.

### B.2 AWS RDS MySQL 만들기

1. RDS 콘솔 → 데이터베이스 생성 → 표준 생성 → MySQL 8.0 → 템플릿 "프리 티어".
2. DB 인스턴스 식별자 `contrib-db`, 마스터 사용자 `admin`, 비밀번호는 팀 비밀 공유 방식으로 보관.
3. 인스턴스 `db.t3.micro`(또는 `db.t4g.micro`), 스토리지 20GB gp3.
4. 연결: 개발 기간에는 "퍼블릭 액세스 예", 보안 그룹 인바운드 3306을 팀원 IP(`/32`)와 EC2 보안 그룹에만 허용. 0.0.0.0/0 금지.
5. 파라미터 그룹을 새로 만들어 `time_zone=Asia/Seoul`, `character_set_server=utf8mb4`, `collation_server=utf8mb4_0900_ai_ci` 설정 후 인스턴스에 연결, 재부팅.
6. 접속 확인: `mysql -h <엔드포인트> -u admin -p` → `SELECT VERSION();`.
7. 앱 전용 계정: `CREATE USER 'app'@'%' IDENTIFIED BY '...'; GRANT ALL ON contrib.* TO 'app'@'%';`.

### B.3 DynamoDB 테이블 만들기

```bash
aws dynamodb create-table \
  --region ap-northeast-2 \
  --table-name raw_messages \
  --attribute-definitions \
      AttributeName=room_id,AttributeType=S \
      AttributeName=ts_seq,AttributeType=S \
      AttributeName=team_id,AttributeType=N \
  --key-schema AttributeName=room_id,KeyType=HASH AttributeName=ts_seq,KeyType=RANGE \
  --billing-mode PAY_PER_REQUEST \
  --global-secondary-indexes '[{"IndexName":"GSI1","KeySchema":[{"AttributeName":"team_id","KeyType":"HASH"},{"AttributeName":"ts_seq","KeyType":"RANGE"}],"Projection":{"ProjectionType":"ALL"}}]'

aws dynamodb update-time-to-live --region ap-northeast-2 \
  --table-name raw_messages --time-to-live-specification "Enabled=true, AttributeName=ttl"
```

IAM: 로컬 개발은 팀원별 IAM 사용자 키(권한: 이 테이블에 대한 `dynamodb:PutItem`, `BatchWriteItem`, `Query`, `UpdateItem`, `DeleteItem`). EC2에서는 같은 권한의 IAM 역할을 인스턴스에 붙이고 키를 쓰지 않습니다.

### B.4 디스코드 앱과 봇 만들기

1. https://discord.com/developers/applications → New Application → 이름 입력.
2. Bot 탭 → Reset Token → 토큰을 `.env`의 `DISCORD_BOT_TOKEN`에 저장 (다시 볼 수 없음).
3. Bot 탭 → Privileged Gateway Intents → **Message Content Intent 켜기**. 켜지 않으면 REST로 받아도 `content`가 빈 문자열입니다. (봇이 100개 미만 서버에 있으면 심사 없이 켤 수 있음)
4. Bot 탭 → Public Bot은 켜 둠(팀장이 초대할 수 있어야 함).
5. OAuth2 탭 → Client ID를 `DISCORD_CLIENT_ID`에 저장(`code` 교환을 쓰지 않으므로 Client Secret은 불필요). Redirects에 `http://localhost:8080/api/discord/callback`과 배포 주소의 같은 경로를 추가.
6. 초대 URL 형식 (서버가 생성):

```text
https://discord.com/oauth2/authorize
  ?client_id=<DISCORD_CLIENT_ID>
  &scope=bot
  &permissions=66560
  &response_type=code
  &redirect_uri=<URL 인코딩한 DISCORD_REDIRECT_URI>
  &state=<서명한 state>
```

- `permissions=66560` = View Channel(1024) + Read Message History(65536). 이 두 개만 요청합니다.
- `redirect_uri`와 `response_type=code`를 넣으면 초대 완료 후 콜백에 `guild_id`, `state`, `code`, `permissions`가 붙어 옵니다. 우리는 `guild_id`와 `state`만 씁니다(`code` 교환 불필요).
- `state` = `base64url(team_id.user_id.만료epoch).hex(HMAC-SHA256(STATE_SECRET, 앞부분))`. 콜백에서 서명과 만료(10분)를 검사합니다.

### B.5 GitHub 토큰

1. GitHub → Settings → Developer settings → Personal access tokens → Fine-grained tokens → Generate.
2. Repository access: 팀 레포만 선택. Permissions: Contents(Read), Metadata(Read), Pull requests(Read), Issues(Read).
3. `.env`의 `GITHUB_TOKEN`에 저장. 공개 레포만 쓰면 없어도 되지만, 토큰이 없으면 시간당 60회 제한이라 사실상 필요합니다(토큰은 5,000회).
4. 참고: 서버 공용 PAT 1개를 쓰는 구조이므로 공개 레포와 토큰 발급 계정이 접근 가능한 비공개 레포(우리 팀 레포)를 대상으로 합니다. 임의 외부 팀의 비공개 레포 지원(GitHub OAuth App)은 범위 밖입니다.

### B.6 Google Cloud 프로젝트와 Drive Activity API

1. https://console.cloud.google.com → 새 프로젝트 `contrib-eval`.
2. API 및 서비스 → 라이브러리 → **Google Drive Activity API** 사용 설정.
3. OAuth 동의 화면 → User Type "외부" → 앱 이름, 지원 이메일 → 범위에 `openid`, `email`, `https://www.googleapis.com/auth/drive.activity.readonly` 추가 → 게시 상태 "테스트" 유지 → **테스트 사용자**에 팀원 구글 계정 모두 추가 (최대 100명). 검증 신청은 하지 않습니다.
4. 사용자 인증 정보 → OAuth 클라이언트 ID → 웹 애플리케이션 → 승인된 리디렉션 URI `http://localhost:8080/api/google/callback`(+ 배포 주소).
5. Client ID/Secret을 `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`에 저장.
6. 테스트 상태에서는 refresh token이 7일 후 만료될 수 있으므로, 만료 시 "구글 다시 연결" 버튼으로 재로그인하게 합니다.

### B.7 LLM API 키

- OpenAI 호환 Chat Completions API(`POST {LLM_BASE_URL}/chat/completions`)를 기준으로 구현합니다. 다른 제공자를 쓰면 `llm/mod.rs`의 요청 함수만 바꿉니다.
- 저가·빠른 모델 하나를 `LLM_MODEL`에 지정합니다. JSON 출력 모드(`response_format: {"type":"json_object"}`)를 지원하는 모델을 고릅니다.
- 키는 `LLM_API_KEY`에만 두고 프론트로 절대 보내지 않습니다. 제공자 콘솔에서 월 사용 한도를 설정합니다.

---

## 부록 C. 환경변수(.env) 목록

```dotenv
# 서버
BIND_ADDR=0.0.0.0:8080
PUBLIC_BASE_URL=http://localhost:8080        # 배포 시 http://<EC2 주소> 또는 https://<도메인>
FRONTEND_URL=http://localhost:5173           # OAuth 콜백 후 이동할 프론트 주소 (배포 시 PUBLIC_BASE_URL과 동일)
STATIC_DIR=../frontend/dist
TZ=Asia/Seoul
RUST_LOG=info

# 보안
JWT_SECRET=<32바이트 이상 랜덤>
STATE_SECRET=<32바이트 이상 랜덤>             # OAuth state HMAC
NAME_HASH_SECRET=<32바이트 이상 랜덤>         # 카톡 이름 해시(HMAC)
TOKEN_ENC_KEY=<base64 32바이트>               # 구글 토큰 AES-256-GCM 키

# RDS MySQL
DATABASE_URL=mysql://app:<비밀번호>@<RDS 엔드포인트>:3306/contrib

# DynamoDB
AWS_REGION=ap-northeast-2
DYNAMO_TABLE=raw_messages
# 로컬만: AWS_ACCESS_KEY_ID=..., AWS_SECRET_ACCESS_KEY=...  (EC2는 IAM 역할)
RAW_TTL_DAYS=120                              # 원문 보관 일수

# Discord
DISCORD_CLIENT_ID=
DISCORD_BOT_TOKEN=
DISCORD_REDIRECT_URI=http://localhost:8080/api/discord/callback

# GitHub
GITHUB_TOKEN=

# Google
GOOGLE_CLIENT_ID=
GOOGLE_CLIENT_SECRET=
GOOGLE_REDIRECT_URI=http://localhost:8080/api/google/callback

# LLM
LLM_BASE_URL=https://api.openai.com/v1
LLM_API_KEY=
LLM_MODEL=<저가 모델 이름>
LLM_BATCH_SIZE=80
LLM_MONTHLY_MSG_LIMIT=20000                   # 분류 메시지 수 상한 (비용 보호)
```

`.env`는 `.gitignore`에 넣고, 같은 키에 값만 비운 `.env.example`을 커밋합니다.

---

## 부록 D. 전체 DDL (모든 테이블) + DynamoDB 테이블 정의

`backend/migrations/0001_schema.sql`. 8.1의 계획서 테이블 정의를 그대로 쓰고, 빠져 있던 `data_sources`, `collection_jobs`, `message_categories`와 구현용 `team_settings`, `git_commits`, `chat_summaries`, `oauth_tokens`, `identity_candidates`, `llm_usage`를 추가했으며, `users`에 로그인용 `password_hash`를 더했습니다. 외래키 의존 순서대로 정렬되어 있어 위에서부터 실행하면 됩니다.

```sql
-- 0001_schema.sql: 위에서부터 순서대로 실행 (외래키 의존 순서)
-- (sqlx migrate는 DB가 이미 있어야 하므로 아래 2줄은 처음 한 번 mysql CLI로 실행)
-- CREATE DATABASE IF NOT EXISTS contrib DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci;
-- USE contrib;

CREATE TABLE users (
  user_id      BIGINT AUTO_INCREMENT PRIMARY KEY,
  email        VARCHAR(255) NOT NULL UNIQUE,
  display_name VARCHAR(50)  NOT NULL,
  password_hash VARCHAR(255) NOT NULL,   -- argon2 해시 (부록 D 추가 컬럼)
  created_at   DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP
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
  external_key  VARCHAR(100) NOT NULL,  -- 카톡 표시이름 / 디스코드 ID / 깃허브 login / 구글 people ID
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
  chat_score        DECIMAL(5,2), git_score DECIMAL(5,2),
  drive_score       DECIMAL(5,2), consistency_score DECIMAL(5,2),
  peer_score        DECIMAL(5,2),
  total_score       DECIMAL(5,2) NOT NULL,
  ratio_to_avg      DECIMAL(5,2) NOT NULL,   -- 팀 평균 대비 %
  label ENUM('LEADER','CONTRIBUTOR','PASSIVE','FREE_RIDER') NOT NULL,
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
```

`external_accounts.external_key` 값 규칙:

| provider | external_key | external_name |
|---|---|---|
| KAKAO | `HMAC-SHA256(NAME_HASH_SECRET, team_id + ":" + 표시이름)` 앞 32자(hex) | 카톡 표시이름 (매핑 화면용) |
| DISCORD | 디스코드 user id (snowflake 문자열) | username |
| GITHUB | GitHub login (소문자). login이 없으면 `email:<커밋 이메일>` | 표시 이름 |
| GOOGLE | `people/<숫자>` | 구글 이름 또는 이메일 |

DynamoDB `raw_messages`는 7.1 스키마와 B.3 생성 명령을 따릅니다. 아이템 예시:

```json
{
  "room_id":         {"S": "kakao#12#4"},
  "ts_seq":          {"S": "2026-11-28T14:03:00+09:00#0007"},
  "team_id":         {"N": "12"},
  "provider":        {"S": "KAKAO"},
  "author_key":      {"S": "3b7e0c9d1f2a4b5c6d7e8f9012345678"},
  "text":            {"S": "ERD 초안 드라이브에 올렸어요. 확인 부탁해요"},
  "msg_type":        {"S": "TEXT"},
  "mentions":        {"L": []},
  "category":        {"S": "업무"},
  "category_source": {"S": "LLM"},
  "ttl":             {"N": "1785000000"}
}
```

- `seq`는 같은 분(minute) 안에서 0부터 붙는 4자리 순번입니다(카톡은 초 단위가 없으며, 정렬 키로 같은 분 내 대화 순서를 보존하기 위해 해시가 아닌 순번을 씁니다). 디스코드는 `#` 뒤에 message id를 넣습니다(`2026-11-28T14:03:05+09:00#1311...`).
- `room_id`: 카톡 `kakao#<team_id>#<source_id>`(팀 기본 단톡방은 `external_ref = 'kakao-default'`로 고정), 디스코드 `discord#<channel_id>`.
- `mentions`: 본문 멘션(`@이름` → 해시 `author_key`, 디스코드 `mentions[].id`) 목록.
- **중복·분류 보존 쓰기 규칙**: DynamoDB `BatchWriteItem`은 조건식(`ConditionExpression`)을 지원하지 않으므로, 쓰기 전에 해당 `room_id`의 기존 `ts_seq`만 `Query(ProjectionExpression="ts_seq")`로 조회해 `HashSet`을 만든 뒤 **이미 존재하는 키는 건너뛰고 신규 아이템만** `BatchWriteItem` 25개씩 저장합니다(`UnprocessedItems`는 지수 백오프로 재시도). 이렇게 하면 재업로드 시 기존 `category`가 덮어써지지 않습니다.

---

## 부록 E. 카카오톡 파싱 명세

### E.1 입력

- `.txt`(UTF-8, BOM 있을 수 있음) 또는 `.csv`. 윈도우 PC판 일부 버전은 CP949일 수 있으니, UTF-8 디코딩 실패 시 `encoding_rs::EUC_KR`로 다시 디코딩합니다.
- 안드로이드는 zip(대화 txt + 미디어)으로 내보내질 수 있으니 txt만 올리도록 안내합니다.
- 최대 30MB. 줄바꿈 `\r\n`은 `\n`으로 통일.
- 카카오톡 버전에 따라 형식이 조금씩 다릅니다. 아래 패턴은 시작점이며, 실제 팀원 내보내기 파일로 반드시 테스트합니다(부록 N).

### E.2 형식별 샘플과 정규식

| 형식 | 샘플 줄 |
|---|---|
| 헤더(공통) | `B2 DB팀플 님과 카카오톡 대화` / `저장한 날짜 : 2026-11-27 22:10:31` |
| 안드로이드 메시지 | `2026년 11월 28일 오후 2:03, 홍길동 : ERD 초안 올렸어요` |
| 안드로이드 날짜 구분 | `2026년 11월 28일 토요일` |
| 아이폰 메시지 | `2026. 11. 28. 오후 2:03, 홍길동 : ERD 초안 올렸어요` |
| 아이폰 날짜 구분 | `2026년 11월 28일 토요일` |
| 윈도우 날짜 구분 | `--------------- 2026년 11월 28일 토요일 ---------------` |
| 윈도우 메시지 | `[홍길동] [오후 2:03] ERD 초안 올렸어요` |
| 맥/PC CSV | `Date,User,Message` 헤더 + `2026-11-28 14:03:00,"홍길동","ERD 초안 올렸어요"` |
| 시스템(안드로이드) | `2026년 11월 28일 오후 2:05, 김철수님이 들어왔습니다.` |
| 시스템(윈도우) | `김철수님이 나갔습니다.` |

계획서의 정규식(3.1)에 날짜 구분·시스템 패턴을 더한 전체 목록:

```rust
use once_cell::sync::Lazy;
use regex::Regex;

// 메시지
static ANDROID: Lazy<Regex> = Lazy::new(|| Regex::new(
  r"^(\d{4})년 (\d{1,2})월 (\d{1,2})일 (오전|오후) (\d{1,2}):(\d{2}), (.+?) : (.*)$").unwrap());
static IOS: Lazy<Regex> = Lazy::new(|| Regex::new(
  r"^(\d{4})\. (\d{1,2})\. (\d{1,2})\. (오전|오후) (\d{1,2}):(\d{2}), (.+?) : (.*)$").unwrap());
static WIN: Lazy<Regex> = Lazy::new(|| Regex::new(
  r"^\[(.+?)\] \[(오전|오후) (\d{1,2}):(\d{2})\] (.*)$").unwrap());

// 날짜 구분선 (안드로이드·아이폰·윈도우)
static DATE_LINE: Lazy<Regex> = Lazy::new(|| Regex::new(
  r"^-*\s*(\d{4})년 (\d{1,2})월 (\d{1,2})일 [월화수목금토일]요일\s*-*$").unwrap());

// 시스템 메시지 (시각 있는 안드로이드/아이폰 형식, 이름 뒤 " : " 없음)
static SYS_TIMED: Lazy<Regex> = Lazy::new(|| Regex::new(
  r"^(\d{4})(?:년 |\. )(\d{1,2})(?:월 |\. )(\d{1,2})(?:일|\.) (오전|오후) (\d{1,2}):(\d{2}), (.+)$").unwrap());

// 헤더
static HEADER: Lazy<Regex> = Lazy::new(|| Regex::new(
  r"^(.+) 님과 카카오톡 대화$|^저장한 날짜 ?: ").unwrap());

// 본문 종류 판별
static SYS_BODY: Lazy<Regex> = Lazy::new(|| Regex::new(
  r"님이 (들어왔습니다|나갔습니다|.+님을 초대했습니다|.+님을 내보냈습니다)\.?$").unwrap());
static MENTION: Lazy<Regex> = Lazy::new(|| Regex::new(r"@([^\s@]{1,20})").unwrap());
```

### E.3 파싱 알고리즘

1. 줄 단위로 읽으며 상태 `current_date: Option<NaiveDate>`, `last: Option<ParsedMsg>`를 유지합니다.
2. 각 줄을 다음 순서로 검사합니다.
   1. `HEADER` → 무시 (첫 줄 단톡방 이름은 `data_sources.display_name`에 저장).
   2. 빈 줄 → `last`가 있으면 `"\n"`을 붙임(여러 줄 메시지의 빈 줄 보존), 없으면 무시.
   3. `DATE_LINE` → `current_date` 갱신. `last`를 확정(push).
   4. `ANDROID` / `IOS` → 날짜·시각·이름·본문을 뽑아 `last`를 확정하고 새 메시지 시작.
   5. `WIN` → `current_date`가 없으면 실패 줄로 셈. 있으면 그 날짜 + 시각으로 새 메시지.
   6. `SYS_TIMED`(이름 뒤 ` : ` 없음) → `msg_type=SYSTEM` 메시지로 확정.
   7. 윈도우 형식 파일에서 `SYS_BODY`만 있는 줄 → `SYSTEM`.
   8. 그 외 → **여러 줄 이어 붙이기**: `last`가 있으면 `last.text += "\n" + line`. `last`가 없으면 `failed_lines += 1`.
3. 파일 끝에서 `last`를 확정합니다.
4. 시각 변환: `오전 12:xx` → 00:xx, `오전 h` → h, `오후 12:xx` → 12:xx, `오후 h` → h+12. 결과는 KST(`+09:00`).
5. 본문 종류(`msg_type`):

| 본문 | msg_type |
|---|---|
| `사진`, `사진 N장`, `동영상` | PHOTO |
| `파일: ` 으로 시작 | FILE |
| `이모티콘` | EMOTICON (통계에서 잡담 취급) |
| `삭제된 메시지입니다.` | DELETED (개수에서 제외) |
| `SYS_BODY` 매치 또는 SYS_TIMED | SYSTEM (개수에서 제외) |
| 그 외 | TEXT |

6. CSV: `csv` 크레이트로 `Date,User,Message` 읽기. Message 안 줄바꿈은 CSV 따옴표로 이미 처리됨. `Date` 형식 `%Y-%m-%d %H:%M:%S`.
7. 결과: `Vec<ParsedMsg { at: DateTime<FixedOffset>, author: String, text: String, msg_type }>` + `failed_lines`.
8. 저장: 작성자 이름(및 멘션 대상 이름)을 `HMAC(NAME_HASH_SECRET, team_id:이름)`으로 바꿔 `author_key`·`mentions`에 넣고, 처음 보는 이름이면 `identity_candidates`(매핑 대기 목록)에 넣고 작업 결과 JSON(`collection_jobs.result_json`)의 `unmapped_names`로도 돌려줍니다. `external_accounts`는 팀원과 연결이 확정된 경우에만 행을 만듭니다(`user_id NOT NULL`). DynamoDB에는 `member_id`를 쓰지 않고, 매핑이 완료/변경되면 서버가 RDS `external_accounts`를 기준으로 `chat_message_stats` 집계만 다시 돌립니다(DynamoDB 대량 업데이트 불필요).
9. 업로드 응답에 `parsed_count`, `failed_lines`, `unmapped_names`를 줍니다(작업 완료 시 `collection_jobs.result_json`에 저장). `failed_lines / 전체 줄`이 5%를 넘으면 경고를 띄웁니다(13번 위험 대응). 참고: 같은 단톡방에 동명이인이 있으면 카톡 내보내기 특성상 구분이 안 되므로, 단톡방 닉네임을 다르게 쓰도록 팀에 안내합니다.

### E.4 파서 데이터 구조

```rust
#[derive(Debug, Clone, PartialEq)]
pub enum MsgType { Text, Photo, File, Emoticon, Deleted, System }

#[derive(Debug, Clone)]
pub struct ParsedMsg {
    pub at: chrono::DateTime<chrono::FixedOffset>,
    pub author: String,          // 원래 표시이름 (저장 전에 해시)
    pub text: String,
    pub msg_type: MsgType,
    pub mentions: Vec<String>,   // MENTION 결과
}

pub struct ParseResult {
    pub room_name: Option<String>,
    pub messages: Vec<ParsedMsg>,
    pub failed_lines: usize,
    pub total_lines: usize,
}

pub fn parse_kakao(input: &str) -> ParseResult { /* E.3 */ }
```

---

## 부록 F. 디스코드 수집 알고리즘

### F.1 연결 흐름

1. 팀장이 "디스코드 봇 추가" 클릭 → `GET /api/discord/invite-url?team=12` → 서버가 B.4 형식 URL 반환 → 브라우저가 이동.
2. 팀장이 서버 선택·승인 → 디스코드가 `GET /api/discord/callback?code=...&state=...&guild_id=...&permissions=66560`으로 리디렉트.
3. 서버: state 검증 → `team_settings.discord_guild_id = guild_id` 저장 → 프론트 `{FRONTEND_URL}/teams/12/connect?discord=ok`로 302. (`data_sources`에는 서버 행을 넣지 않고, 실제 선택한 텍스트 채널만 행으로 관리합니다.)
4. 연결 화면에서 `GET /api/teams/12/discord/channels`로 텍스트 채널 목록을 보여주고 수집할 채널을 고름.

### F.2 호출하는 Discord REST (API v10, 헤더 `Authorization: Bot <DISCORD_BOT_TOKEN>`)

| 용도 | 요청 |
|---|---|
| 서버 채널 목록 | `GET https://discord.com/api/v10/guilds/{guild_id}/channels` → `type`이 0(텍스트), 5(공지)인 것만 |
| 서버 멤버(매핑 후보) | `GET /guilds/{guild_id}/members?limit=1000` (Server Members Intent 필요, 선택 기능. 없으면 메시지 작성자 목록으로 대신) |
| 메시지 기록 | `GET /channels/{channel_id}/messages?limit=100&before={id}` 또는 `&after={id}` |

### F.3 전체 수집(FULL)

1. `before = None`으로 시작. 응답은 최신순 100개.
2. 페이지를 받을 때마다: DynamoDB에 저장, `fetched_count += len`, `before = page.last().id`(가장 오래된 메시지).
3. 빈 배열이면 종료.
4. 첫 페이지에서 가장 최신 id를 기억해 종료 시 해당 채널의 `data_sources.last_cursor`에 저장합니다. (`data_sources`는 **채널마다 행 하나**: `provider = 'DISCORD'`, `external_ref = "<guild_id>/<channel_id>"`.)

### F.4 증분 수집(INCREMENTAL)

1. `after = last_cursor`. `after`를 쓰면 응답이 `after` 바로 다음부터 100개이며 순서는 최신순으로 옵니다. 받은 페이지에서 **가장 큰 id**를 다음 `after`로 씁니다.
2. 100개 미만이면 종료. `last_cursor` = 지금까지 본 가장 큰 id.

### F.5 속도 제한 처리

- 응답 헤더 `X-RateLimit-Remaining`이 0이면 `X-RateLimit-Reset-After`(초)만큼 기다린 뒤 다음 요청.
- 429 응답이면 JSON 본문의 `retry_after`(초, 소수) 만큼 `tokio::time::sleep` 후 같은 요청 재시도(3.2 코드). `global: true`면 모든 채널 작업이 함께 대기.
- 5xx는 1, 2, 4초 백오프로 3번까지 재시도 후 `FAILED`.
- 401은 토큰 오류, 403은 채널 권한 없음(`message`에 채널 이름과 함께 기록하고 다음 채널로).

### F.6 메시지 → 저장 매핑

| Discord 필드 | 저장 |
|---|---|
| `id` | SK의 `#` 뒤 |
| `timestamp`(ISO, UTC) | KST로 변환해 SK 앞부분 |
| `author.id` | `author_key` (봇 `author.bot == true`는 버림) |
| `content` | `text`. 첫 페이지 전체가 빈 문자열이면 "Message Content Intent 꺼짐" 경고를 job `message`에 기록 |
| `message_reference.message_id` | `reply_to` (응답 시간 계산에 사용) |
| `mentions[].id` | 미응답 계산용 멘션 |
| `attachments` 있음 + content 비어 있음 | `msg_type = FILE` |
| `type` 0(기본), 19(답장)만 TEXT, 나머지는 SYSTEM |

### F.7 Rust 타입

```rust
#[derive(serde::Deserialize)]
struct DiscordMessage {
    id: String,
    #[serde(rename = "type")] kind: u8,
    content: String,
    timestamp: chrono::DateTime<chrono::Utc>,
    author: DiscordUser,
    #[serde(default)] mentions: Vec<DiscordUser>,
    #[serde(default)] attachments: Vec<serde_json::Value>,
    message_reference: Option<MessageRef>,
}
#[derive(serde::Deserialize)] struct DiscordUser { id: String, username: String, #[serde(default)] bot: bool }
#[derive(serde::Deserialize)] struct MessageRef { message_id: Option<String> }
#[derive(serde::Deserialize)] struct RetryAfter { retry_after: f64, #[serde(default)] global: bool }
```

---

## 부록 G. 깃허브 수집과 제외 규칙

### G.1 호출 (헤더 `Authorization: Bearer <GITHUB_TOKEN>`, `Accept: application/vnd.github+json`, `X-GitHub-Api-Version: 2022-11-28`)

| 데이터 | 요청 |
|---|---|
| 커밋 목록 | `GET /repos/{owner}/{repo}/commits?since={ISO}&per_page=100&page={n}` (기본 브랜치. 필요하면 `sha=<branch>`) |
| 커밋 상세(파일별 줄 수) | `GET /repos/{owner}/{repo}/commits/{sha}` → `files[].filename`, `additions`, `deletions`, `parents` |
| PR | `GET /repos/{owner}/{repo}/pulls?state=all&per_page=100` → `user.login`, `created_at`, `merged_at` |
| 리뷰 | `GET /repos/{owner}/{repo}/pulls/{number}/reviews` → `user.login`, `submitted_at` |
| 이슈 | `GET /repos/{owner}/{repo}/issues?state=all&per_page=100` → `pull_request` 필드가 있는 항목은 PR이므로 제외 |

- 페이지는 응답 `Link` 헤더의 `rel="next"`가 없을 때까지.
- `X-RateLimit-Remaining`이 50 미만이면 `X-RateLimit-Reset`(epoch)까지 대기.
- 증분: 커밋 목록은 `data_sources.last_cursor`(마지막 수집 시각 ISO)를 `since`로 사용해 새 커밋만 상세 조회합니다. 반면 PR·리뷰·이슈는 기존 PR에 새 리뷰가 달릴 수 있고 학생 프로젝트 규모에서는 개수가 적어, 매 수집 시 전체를 다시 조회해 `git_daily_stats`를 재집계(upsert)합니다.

### G.2 작성자 결정

1. `author.login`(GitHub 계정과 연결된 커밋) → `external_accounts(GITHUB, login 소문자)`.
2. `author`가 null이면 `commit.author.email` → `email:<이메일>` 키로 매핑 대기.
3. 매핑 화면에서 팀원과 연결.

### G.3 제외 규칙

| 규칙 | 판정 | 처리 |
|---|---|---|
| 머지 커밋 | `parents.len() > 1` | 커밋 전체 제외 (`MERGE`) |
| 봇 | `author.type == "Bot"` 또는 login이 `[bot]`으로 끝남 (예: dependabot[bot]) | 제외 (`BOT`) |
| lock 파일 | 파일명 `package-lock.json`, `yarn.lock`, `pnpm-lock.yaml`, `Cargo.lock`, `poetry.lock`, `Gemfile.lock` | 해당 파일 줄 수 제외. 남는 파일이 없으면 커밋 제외 (`LOCK_ONLY`) |
| 빌드 산출물·생성 파일 | 경로에 `dist/`, `build/`, `target/`, `node_modules/`, `.next/`, `coverage/` 포함, 또는 `*.min.js`, `*.map`, `*.generated.*` | 해당 파일 줄 수 제외 (`GENERATED`) |
| 바이너리 | GitHub 응답에 `patch` 필드가 없고 `changes == 0`, 또는 확장자 png/jpg/gif/pdf/zip/pptx/docx/hwp/exe | 줄 수 0으로 (커밋 수는 셈) |
| 포맷팅만 | 메시지가 `^(style|format|fmt|lint|prettier)`(대소문자 무시)로 시작, 또는 `additions == deletions`이고 변경 파일 10개 이상이며 줄 수 합이 500 이상 | 커밋 제외 (`FORMAT`) |
| 너무 큰 커밋 | 한 커밋에서 남은 줄 수 합이 2,000 초과 | 줄 수를 2,000으로 자름 (복붙 방지) |

제외한 커밋도 `git_commits`에 `excluded=TRUE`와 이유를 남겨 근거 화면에서 "왜 빠졌는지" 보여줍니다.

### G.4 집계

- `git_daily_stats(source_id, member_id, stat_date)`: 레포(`source_id`)별로 분리 저장하므로 팀이 레포를 2개 이상(예: 프론트/백엔드) 연결해도 서로 덮어쓰지 않습니다. 점수 계산 시에는 `SUM(...) ... GROUP BY member_id`로 합산합니다. 날짜는 커밋 시각(KST). `commits` = 제외 안 된 커밋 수, `lines_added/deleted` = 제외 규칙 적용 후 합, `prs` = 그날 연 PR 수, `issues` = 그날 연 이슈 수, `reviews` = 그날 제출한 리뷰 수(본인 PR에 대한 리뷰는 제외).
- 재수집 시 해당 `source_id` 행만 지우고 다시 넣거나 `INSERT ... ON DUPLICATE KEY UPDATE`로 멱등하게 갱신합니다.

### G.5 로컬 대안: `git log --numstat`

```bash
git log --no-merges --date=iso-strict --pretty=format:'@@%H|%an|%ae|%ad|%s' --numstat
```

`@@`로 시작하는 줄이 커밋 헤더, 그 아래 `추가\t삭제\t파일명` 줄들(바이너리는 `-\t-`). 같은 제외 규칙을 적용합니다.

---

## 부록 H. 구글 Drive Activity 요청 예시

### H.1 OAuth

1. `GET /api/google/auth?team=12` → 서버가 다음으로 302:

```text
https://accounts.google.com/o/oauth2/v2/auth
  ?client_id=<GOOGLE_CLIENT_ID>
  &redirect_uri=<GOOGLE_REDIRECT_URI>
  &response_type=code
  &scope=openid%20email%20https://www.googleapis.com/auth/drive.activity.readonly
  &access_type=offline
  &prompt=consent
  &state=<서명한 state>
```

2. 콜백 `GET /api/google/callback?code=...&state=...` → `POST https://oauth2.googleapis.com/token`(grant_type=authorization_code)로 교환 → refresh token을 AES-256-GCM 암호화(`12바이트 랜덤 nonce || ciphertext+tag` 형식으로 `VARBINARY`에 직렬화)해 `oauth_tokens`에 저장 → 프론트 `{FRONTEND_URL}/teams/{id}/connect?google=ok`로 302.
3. access token 만료 시 `grant_type=refresh_token`으로 갱신.

### H.2 활동 조회

```http
POST https://driveactivity.googleapis.com/v2/activity:query
Authorization: Bearer <access_token>
Content-Type: application/json

{
  "ancestorName": "items/<팀 폴더 ID>",
  "pageSize": 100,
  "filter": "time >= \"2026-11-01T00:00:00+09:00\"",
  "consolidationStrategy": { "none": {} }
}
```

- 다음 페이지는 응답의 `nextPageToken`을 `pageToken`에 넣어 반복.
- 폴더 ID는 폴더 주소 `https://drive.google.com/drive/folders/<ID>`의 마지막 부분.
- 증분: `last_cursor`에 마지막 활동 시각을 저장해 `filter`에 사용.

응답 예시(필요한 필드만):

```json
{
  "activities": [
    {
      "primaryActionDetail": { "edit": {} },
      "actors": [ { "user": { "knownUser": { "personName": "people/112233445566778899000", "isCurrentUser": false } } } ],
      "targets": [ { "driveItem": { "name": "items/1AbCdEf", "title": "중간보고서.docx", "mimeType": "application/vnd.openxmlformats-officedocument.wordprocessingml.document" } } ],
      "timestamp": "2026-11-29T05:12:44.120Z"
    }
  ],
  "nextPageToken": "..."
}
```

### H.3 변환 규칙

| primaryActionDetail 키 | drive_activities.action |
|---|---|
| `create` | CREATE (업로드·새 파일) |
| `edit` | EDIT |
| `rename` | RENAME |
| `move` | MOVE |
| `delete` | DELETE |
| `comment` | COMMENT |
| 그 외(`permissionChange`, `restore`, `dlpChange` 등) | 저장 안 함 |

- 시각: `timestamp` 또는 `timeRange.endTime`을 KST `DATETIME`으로. 파일 제목은 `targets[0].driveItem.title`을 `drive_activities.file_title`에 저장합니다.
- 활동자: `actors[].user.knownUser.personName` → `actor_key`. `isCurrentUser == true`면 로그인한 사람이므로 바로 매핑.
- `personName`의 숫자는 구글 계정 ID와 같은 값으로 알려져 있어, 다른 팀원도 "구글 계정 연결"(scope `openid`만)로 로그인하면 ID 토큰의 `sub`를 `people/<sub>`로 저장해 자동 매핑할 수 있습니다. 첫 수집 때 실제로 일치하는지 확인하고, 안 맞으면 매핑 화면에서 팀장이 수동 연결합니다(`file_title`을 힌트로 함께 보여줌).
- 매핑 전에는 `member_id = NULL`로 저장하고, 매핑하면 팀 범위(`source_id`)로 한정해 채웁니다: `UPDATE drive_activities da JOIN data_sources ds ON ds.source_id = da.source_id SET da.member_id = ? WHERE ds.team_id = ? AND da.actor_key = ?`.
- 중복 방지: `drive_activities`의 `UNIQUE KEY uq_drive_act (source_id, actor_key, file_id, action, occurred_at)`를 활용해 `INSERT IGNORE`로 저장합니다. 이렇게 하면 `INCREMENTAL` 수집의 `time >= last_cursor` 경계 시각 중복을 안전하게 걸러낼 수 있습니다(`FULL` 수집은 해당 `source_id` 행을 먼저 지우고 삽입). 같은 사람이 같은 파일을 1분 안에 여러 번 EDIT한 것은 1건으로 합칩니다(자동 저장 부풀림 방지).

---

## 부록 I. LLM 분류 프롬프트와 출력 JSON 스키마

### I.1 배치 방식과 실행 시점

- **자동 실행 파이프라인**: 카톡 업로드(`POST /kakao/upload`) 또는 디스코드 수집(`POST /discord/fetch`) 백그라운드 작업 안에서 ① DynamoDB 신규 원문 저장 → ② 미분류 `TEXT` 메시지 LLM 배치 분류(결과 `category`와 `category_source='LLM'` 저장) → ③ 이미 매핑된 팀원에 대한 `chat_message_stats` 집계까지 이어서 수행합니다. 아직 매핑되지 않은 작성자의 메시지도 배치 내 익명 별칭(`M1`, `M2`)으로 문맥을 유지한 채 분류해 두며, 이후 팀장이 계정을 매핑(`PUT /accounts`)하면 **LLM 재호출 없이(0건)** DynamoDB의 분류 결과를 읽어 RDS 집계·점수만 즉시 재계산합니다. (재시도용 `POST /api/teams/:id/chat/analyze`는 `category`가 없거나 `category_source`가 `FAILED`/`RULE`인 메시지만 재분류)
- 대상: `msg_type = TEXT`이면서 `category`가 없거나(`attribute_not_exists`), 재시도 요청 시 `category_source IN ('FAILED', 'RULE')`인 메시지. 이미 `category_source = 'LLM'`으로 분류된 메시지는 다시 보내지 않습니다.
- 한 번에 `LLM_BATCH_SIZE`(기본 80)개. 같은 방(room)의 시간순 연속 메시지로 묶어야 질문/답변 판단이 정확합니다.
- 보내기 전 마스킹: 작성자는 `M1`, `M2` 같은 배치 내 별칭으로, 본문 속 전화번호(`01[0-9]-?\d{3,4}-?\d{4}`)·이메일·URL 쿼리는 `[전화]`, `[이메일]`, `[링크]`로 치환.
- 200자 넘는 메시지는 앞 200자만 보냅니다.
- 호출: `temperature: 0`, `response_format: {"type":"json_object"}`. JSON 파싱 실패·네트워크 오류 시 1번 재시도, 또 실패하면 해당 배치를 `category='기타'`, `category_source='FAILED'`로 기록하고 job `message`에 남겨 추후 `POST /chat/analyze`로 재시도할 수 있게 합니다.
- 월 상한 추적: 배치 호출 전 RDS `llm_usage(ym = 현재 YYYY-MM)`의 `msg_count`를 확인해 `LLM_MONTHLY_MSG_LIMIT`를 넘으면 LLM 호출을 멈추고 "규칙 기반 분류"(아래 I.4, `category_source='RULE'`)로 전환합니다. 성공 시 `INSERT INTO llm_usage ... ON DUPLICATE KEY UPDATE msg_count = msg_count + ?, token_count = token_count + ?`로 누적합니다.

### I.2 시스템 프롬프트

```text
너는 대학생 팀 프로젝트 단체 대화방의 메시지를 분류하는 도우미다.
각 메시지를 다음 6개 중 정확히 하나로 분류한다.
- 업무: 과제 내용, 코드, 문서, 자료, 역할 분담, 진행 상황 보고, 결과물 공유
- 일정: 회의 시간 잡기, 마감 확인, 만날 장소, 참석 여부 응답
- 질문: 다른 팀원에게 정보나 결정을 묻는 메시지 (물음표가 없어도 됨)
- 답변: 직전 질문에 대한 답, 요청에 대한 수락/완료 보고
- 잡담: 과제와 무관한 대화, 인사, 감탄사, 이모티콘성 반응("ㅋㅋ", "ㄱㄱ", "넵"만 있는 것은 잡담)
- 기타: 위 어디에도 속하지 않음
규칙:
1. 판단은 메시지 본문과 바로 앞뒤 문맥으로만 한다.
2. 작성자 별칭(M1, M2 …)은 그대로 쓰고 실명을 추측하지 않는다.
3. "넵", "ㅇㅋ"처럼 짧은 수락이 직전 요청에 대한 응답이면 답변, 아니면 잡담.
4. summary에는 이 배치에서 작성자별로 한 일(업무·일정 위주)을 한국어 한 문장씩 적는다. 잡담 내용은 적지 않는다.
5. 반드시 아래 JSON 형식만 출력한다.
```

### I.3 사용자 메시지 형식과 출력 스키마

입력(사용자 메시지):

```json
{
  "messages": [
    {"i": 0, "a": "M1", "t": "2026-11-28 14:03", "text": "ERD 초안 드라이브에 올렸어요. 확인 부탁해요"},
    {"i": 1, "a": "M2", "t": "2026-11-28 14:10", "text": "확인했어요 users에 email unique 넣으면 좋을 듯"},
    {"i": 2, "a": "M3", "t": "2026-11-28 14:11", "text": "ㅋㅋㅋ 배고프다"},
    {"i": 3, "a": "M1", "t": "2026-11-28 14:15", "text": "@M4 내일 7시 회의 가능?"}
  ]
}
```

출력 JSON 스키마:

```json
{
  "type": "object",
  "required": ["labels", "summary"],
  "properties": {
    "labels": {
      "type": "array",
      "items": {
        "type": "object",
        "required": ["i", "category"],
        "properties": {
          "i": { "type": "integer" },
          "category": { "enum": ["업무", "일정", "질문", "답변", "잡담", "기타"] },
          "reply_to": { "type": ["integer", "null"], "description": "답변이면 대상 질문의 i" }
        }
      }
    },
    "summary": {
      "type": "array",
      "items": {
        "type": "object",
        "required": ["a", "text"],
        "properties": { "a": { "type": "string" }, "text": { "type": "string", "maxLength": 120 } }
      }
    }
  }
}
```

출력 예시:

```json
{
  "labels": [
    {"i": 0, "category": "업무"},
    {"i": 1, "category": "답변", "reply_to": 0},
    {"i": 2, "category": "잡담"},
    {"i": 3, "category": "일정"}
  ],
  "summary": [
    {"a": "M1", "text": "ERD 초안을 공유하고 회의 일정을 제안함"},
    {"a": "M2", "text": "ERD에 대한 수정 의견을 줌"}
  ]
}
```

- 서버는 `labels`의 개수와 `i`가 입력과 맞는지 검사합니다. 빠진 `i`는 `기타`.
- `summary`는 별칭을 다시 팀원 마스킹 이름으로 바꿔 `chat_summaries`(주 단위, `week_start` = 그 주 월요일)에 이어 붙입니다(1,000자 넘으면 다음 배치 요약을 LLM에 한 번 더 줄여 달라고 요청).
- 분류 결과는 DynamoDB 아이템 `category`에 `UpdateItem`으로 저장합니다.

### I.4 규칙 기반 대체 분류 (LLM이 없거나 상한 초과 시)

| 조건 | 분류 |
|---|---|
| `?`로 끝나거나 `(어때|가능|할까|있어|뭐|언제|어디)`를 포함하고 10자 이상 | 질문 |
| `(회의|미팅|시|요일|마감|까지|모이|줌|디코)` 포함 | 일정 |
| `(올렸|커밋|푸시|PR|완료|수정했|정리했|작성|자료|코드|ERD|SQL|보고서|발표)` 포함 | 업무 |
| 직전 다른 사람 메시지가 질문이고 30분 안 | 답변 |
| 5자 이하 또는 `ㅋ|ㅎ|ㅠ`만 | 잡담 |
| 그 외 | 기타 |

---

## 부록 J. 점수 계산 공식

계산은 `POST /scores/recalc` 또는 수집 작업이 끝날 때마다 실행하고, 결과를 `contribution_scores`에 `calc_date = 오늘`로 upsert합니다. 기간은 `team_settings.project_start` ~ 오늘(또는 `project_end`)입니다.

### J.1 정규화

팀 안 최댓값 기준으로 0~100:

- 많을수록 좋은 지표: `norm(x) = x / max_team(x) × 100` (팀 최댓값이 0이면 모두 0)
- 적을수록 좋은 지표(응답 시간): `norm(x) = min_team(x) / x × 100` (값이 없는 사람은 0). 카톡은 분 단위라 같은 분 답장이 `0초`가 될 수 있으므로, 개별 응답 시간과 평균 응답 시간 모두 **최소 30초(`max(sec, 30)`)**로 하한 보정해 0 나눗셈과 전원 0점화를 막습니다.
- 비율 지표(0~1): `× 100`

### J.2 영역 점수

**대화 점수 (chat_score)** — 카톡과 디스코드를 합쳐 계산:

| 하위 지표 | 정의 | 비중 |
|---|---|---|
| 메시지 수 | SYSTEM·DELETED 제외 메시지 수 | 0.20 |
| 실질 메시지 | Σ(카테고리별 개수 × `message_categories.weight`), `substantive=TRUE`만 | 0.40 |
| 응답 속도 | 다른 사람 메시지 뒤 첫 응답까지 가중 평균 초(`SUM(reply_sec_sum) / SUM(reply_count)`, 같은 대화 세션: 앞 메시지와 2시간 이내, 디스코드는 `reply_to`가 있으면 그 메시지 기준, 개별 응답 최소 30초 보정) | 0.15 |
| 응답률 | `(1 − SUM(unanswered) / SUM(mentioned_questions)) × 100`. 멘션 질문이 0개면 100 | 0.10 |
| 회의·일정 참여 | `일정` 카테고리 메시지를 보낸 서로 다른 날 수 | 0.15 |

미응답 정의: 본인을 멘션(카톡 `@이름`, 디스코드 `mentions`)한 `질문` 메시지 뒤 6시간 안에 본인이 아무 메시지도 안 보낸 경우 1건. `chat_message_stats` 집계 시 `mentioned_questions`와 `unanswered`는 `category_id = 3`(질문) 행에, `reply_sec_sum`과 `reply_count`는 해당 응답 메시지의 `category_id` 행에 누적합니다.

**코드 점수 (git_score)**:

| 하위 지표 | 비중 |
|---|---|
| 커밋 수 (제외 후) | 0.25 |
| 변경 줄 수 `lines_added + lines_deleted` (제외 후) | 0.25 |
| 활동 일수 (커밋 있는 날) | 0.30 |
| PR 수 + 리뷰 수 + 이슈 수 | 0.20 |

**문서 점수 (drive_score)**:

| 하위 지표 | 비중 |
|---|---|
| CREATE + EDIT 수 (1분 병합 후) | 0.50 |
| COMMENT 수 | 0.20 |
| 관여한 서로 다른 파일 수 | 0.30 |

**꾸준함 점수 (consistency)**:

- 활동 = 그날 메시지(실질)·커밋·드라이브 활동 중 하나라도 있음.
- `전체 주 수` = `project_start`~`min(오늘, project_end)` 구간에 걸친 ISO 주차(월~일) 개수(최소 1).
- `주간 커버리지 = 활동 있는 주 수 / 전체 주 수 × 100`
- `몰아치기 비율 = 마감 전 3일(project_end−2 ~ project_end) 활동량 / 전체 활동량` (활동량 = 실질 메시지 + 커밋 + 드라이브 활동 건수. 전체 활동량이 0이면 0)
- `consistency = max(0, 주간 커버리지 − max(0, 몰아치기 비율 − 0.5) × 100)` → 마감 직전 비중이 50%를 넘는 만큼 감점.

**동료평가 점수 (peer_score)**:

- `peer_avg` = 받은 평가 평균 (A=3, B=2, C=1, 8.5의 5번 쿼리)
- `peer_score = (peer_avg − 1) / 2 × 100` (A만 받으면 100, C만 받으면 0)
- 규칙 검사(8.5의 4번 쿼리)가 `INVALID`인 평가자의 평가는 제외하고 계산. 아직 평가가 없으면 동료평가 가중치를 나머지 영역에 비율대로 나눠 줍니다.
- 정규화하지 않습니다(이미 0~100).

데이터 소스를 연결하지 않은 영역(예: 드라이브 미사용 팀)은 모두 0이 되므로, 그 영역 가중치도 나머지에 비율대로 재분배합니다.

### J.3 총점과 분류

`total = w_chat·chat + w_git·git + w_drive·drive + w_consistency·consistency + w_peer·peer`

기본 가중치: 대화 0.25, 코드 0.30, 문서 0.20, 꾸준함 0.10, 동료평가 0.15 (`team_settings`에서 변경, 합 1.00).

`ratio_to_avg = total / 팀 평균 total × 100` (팀 평균이 0이면 모두 100)

| ratio_to_avg | label |
|---|---|
| ≥ 120 | LEADER (리더) |
| ≥ 80 | CONTRIBUTOR (기여자) |
| ≥ 40 | PASSIVE (소극적) |
| < 40 | FREE_RIDER (무임승차 의심) |

### J.4 계산 예시 (4명 팀)

| 팀원 | chat | git | drive | consistency | peer | total | 평균 대비 | 분류 |
|---|---|---|---|---|---|---|---|---|
| 팀원1 | 80 | 75 | 60 | 55 | 70 | 70.50 | 183.1% | 리더 |
| 팀원2 | 50 | 45 | 40 | 40 | 50 | 45.50 | 118.2% | 기여자 |
| 팀원3 | 30 | 25 | 35 | 20 | 25 | 27.75 | 72.1% | 소극적 |
| 팀원4 | 10 | 5 | 10 | 20 | 15 | 10.25 | 26.6% | 무임승차 의심 |

(팀 평균 total = 38.5. 팀원1: 0.25·80 + 0.30·75 + 0.20·60 + 0.10·55 + 0.15·70 = 20 + 22.5 + 12 + 5.5 + 10.5 = 70.5)

이 예시는 `tests/scoring.rs` 단위 테스트의 기대값으로 그대로 씁니다.

---

## 부록 K. REST API 상세

### K.0 공통 규칙

- 기본 주소 `/api`. 요청·응답은 `application/json; charset=utf-8` (업로드만 `multipart/form-data`).
- CORS: 로컬 개발은 Vite 프록시(`/api` → `:8080`), EC2 배포는 Axum 정적 서빙(`ServeDir`)으로 **동일 출처(Same-Origin)** 통신을 하므로 별도 CORS 허용이 불필요합니다(분리 배포 시에만 `FRONTEND_URL`을 `allow_origin` + `allow_credentials(true)`로 허용).
- 인증: 로그인 성공 시 `Set-Cookie: token=<JWT>; HttpOnly; SameSite=Lax; Path=/`(배포가 HTTPS면 `Secure`). JWT 클레임 `{ sub: user_id, exp: 7일 }`.
- 권한: `:id` 팀의 팀원만 접근(아니면 403). "팀장만"이라고 적힌 엔드포인트는 `team_members.role = 'LEADER'`만.
- 수집 엔드포인트는 그 팀 **팀원 전원이 동의(`consent_at` NOT NULL)**해야 실행됩니다(아니면 409 `CONSENT_REQUIRED`).
- 시각은 ISO 8601 KST(`2026-11-28T14:03:00+09:00`).
- 오류 형식:

```json
{ "error": { "code": "VALIDATION_FAILED", "message": "등급은 A, B, C 중 하나여야 합니다", "details": { "field": "grade" } } }
```

| HTTP | code | 상황 |
|---|---|---|
| 400 | VALIDATION_FAILED | 입력 형식 오류 |
| 401 | UNAUTHORIZED | 로그인 안 됨 / 토큰 만료 |
| 403 | FORBIDDEN | 팀원이 아님 / 팀장 전용 |
| 404 | NOT_FOUND | 대상 없음 |
| 409 | CONFLICT / CONSENT_REQUIRED / JOB_RUNNING / ALREADY_SUBMITTED | 중복, 동의 미완료, 작업 실행 중, 평가 이미 제출 |
| 413 | FILE_TOO_LARGE | 업로드 30MB 초과 |
| 422 | PARSE_FAILED / PEER_RULE_VIOLATION | 카톡 파일 인식 실패 / 동료평가 규칙 위반 |
| 502 | UPSTREAM_ERROR | 디스코드·깃허브·구글·LLM 오류 |

### K.1 인증

**POST /api/auth/signup**

```json
// 요청
{ "email": "student@example.ac.kr", "password": "8자 이상", "display_name": "홍길동" }
// 201 응답
{ "user_id": 7, "email": "student@example.ac.kr", "display_name": "홍길동" }
```
오류: 400(이메일 형식, 비밀번호 8자 미만), 409 CONFLICT(이메일 중복).

**POST /api/auth/login**

```json
// 요청
{ "email": "student@example.ac.kr", "password": "..." }
// 200 응답 (+ Set-Cookie)
{ "user_id": 7, "display_name": "홍길동" }
```
오류: 401(이메일 또는 비밀번호 불일치 — 어느 쪽인지 알려주지 않음).

**POST /api/auth/logout** → 204, 쿠키 삭제. **GET /api/auth/me** → 200 `{ "user_id": 7, "email": "...", "display_name": "홍길동" }` / 401.

### K.2 팀

**POST /api/teams** (생성자가 LEADER)

```json
// 요청
{ "name": "B2 DB팀플", "course_code": "DB-B2", "project_start": "2026-11-28", "project_end": "2026-12-09" }
// 201
{ "team_id": 12, "name": "B2 DB팀플", "role": "LEADER" }
```

**GET /api/teams** → 내 팀 목록 `[{ "team_id": 12, "name": "B2 DB팀플", "role": "LEADER", "member_count": 4 }]`

**GET /api/teams/:id** → `{ "team_id": 12, "name": "...", "members": [{ "member_id": 31, "display_name": "홍길동", "role": "LEADER", "consented": true }], "settings": { "w_chat": 0.25, "w_git": 0.30, "w_drive": 0.20, "w_consistency": 0.10, "w_peer": 0.15, "project_start": "2026-11-28", "project_end": "2026-12-09" } }`

**POST /api/teams/:id/invite** (팀장만) → 200 `{ "invite_code": "K7Q2M9XA" }` (8자, 재발급 시 이전 코드 무효)

**POST /api/teams/join** (9장 표의 `/join`. 초대 코드로 팀을 찾으므로 경로에 팀 ID가 필요 없습니다. `POST /api/teams/:id/join`도 같은 핸들러로 연결해 두면 9장 표기와 맞습니다)

```json
// 요청
{ "invite_code": "K7Q2M9XA" }
// 200
{ "team_id": 12, "member_id": 34, "role": "MEMBER" }
```
오류: 404(코드 없음), 409 CONFLICT(이미 팀원), 409(팀 인원 5명 초과).

**POST /api/teams/:id/consent** → 본인 `consent_at = NOW()`. 동의 화면에는 *"수집된 대화 원문은 이름·전화번호·이메일이 마스킹된 상태로 외부 LLM API에 분류·요약 전송되며, 원문은 DynamoDB에 보관 후 학기 종료 시 자동 삭제됩니다"* 문구를 명시합니다. 응답 200 `{ "consented": true, "all_consented": false }`.
**DELETE /api/teams/:id/consent** → 동의 철회(`consent_at = NULL`). 서버는 해당 팀원의 `external_accounts`에 연결된 `author_key`를 조회해 DynamoDB `GSI1(team_id)`에서 본인 원문 아이템을 일괄 삭제(`BatchWriteItem DeleteRequest`)하고, RDS의 본인 `chat_message_stats`, `chat_summaries`, `git_daily_stats`, `drive_activities`, `contribution_scores`를 삭제합니다.

**PUT /api/teams/:id/settings** (팀장만)

```json
{ "w_chat": 0.25, "w_git": 0.30, "w_drive": 0.20, "w_consistency": 0.10, "w_peer": 0.15, "project_end": "2026-12-09" }
```
→ 200 저장된 settings. 오류: 400(합이 1.00이 아님, 음수).

### K.3 외부 계정 매핑

**GET /api/teams/:id/accounts**

```json
{
  "mapped": [ { "account_id": 5, "member_id": 31, "provider": "GITHUB", "external_key": "gildong", "external_name": "Gildong Hong" } ],
  "candidates": [ { "provider": "KAKAO", "external_key": "3b7e0c9d…", "external_name": "길동", "hint": "메시지 412개" },
                  { "provider": "GOOGLE", "external_key": "people/1122…", "external_name": null, "hint": "중간보고서.docx 외 3개" } ]
}
```

**PUT /api/teams/:id/accounts** (팀장 또는 본인 계정에 한해 팀원)

```json
{ "links": [ { "provider": "KAKAO", "external_key": "3b7e0c9d…", "member_id": 31 },
             { "provider": "GITHUB", "external_key": "gildong", "member_id": 31 } ] }
```
→ 200 `{ "updated": 2 }`. 서버는 `external_accounts`에 upsert, `identity_candidates`에서 삭제하고, RDS의 `git_commits`·`drive_activities`(팀 `source_id` 범위 한정) `member_id`를 채운 뒤, DynamoDB 분류 결과(LLM 재호출 없음)와 매핑 테이블을 메모리에서 조인해 `chat_message_stats`와 점수를 다시 계산합니다. 오류: 409(그 외부 계정이 이미 다른 팀원에 연결됨).

**POST /api/teams/:id/chat/analyze** (보조, 팀장만) → 202 `{ "job_id": 26 }`. LLM 키 추가나 일시 오류 후 미분류 또는 `category_source IN ('FAILED', 'RULE')`인 메시지만 재분류·재집계할 때 사용.

**GET /api/teams/:id/sources** → `[{ "source_id": 3, "provider": "DISCORD", "display_name": "#일반", "last_cursor": "1311…", "last_job": { "job_id": 9, "status": "DONE", "fetched_count": 1200 } }]`
**DELETE /api/teams/:id/sources/:sid** (팀장만) → 204. 연결 해제와 함께 해당 원문(DynamoDB `room_id`)과 집계를 삭제.

### K.4 카카오톡

**POST /api/teams/:id/kakao/upload** (`multipart/form-data`, 필드 `file`, 선택 필드 `source_id`, `mode` = `replace`(기본) | `new`)

- `source_id`를 지정하면 해당 카톡 소스의 `room_id`(`kakao#<team_id>#<source_id>`)에 신규 메시지만 추가(재업로드)합니다.
- `source_id`가 없고 `mode=replace`(기본)이면 팀의 기본 카톡 소스(`external_ref = 'kakao-default'`)를 자동 생성 또는 재사용합니다. `mode=new`일 때만 새 `data_sources` 행(`external_ref = 'kakao-' + uuid`)을 만듭니다.

```json
// 202
{ "job_id": 21, "source_id": 4 }
```
작업 완료 후 `GET /api/jobs/21`의 `result`(DB `collection_jobs.result_json` 컬럼을 직렬화):
```json
{ "format": "ANDROID", "parsed_count": 3812, "failed_lines": 7, "total_lines": 5120, "unmapped_names": ["길동", "철수"] }
```
오류: 413, 422 PARSE_FAILED(인식된 메시지 0개), 409 CONSENT_REQUIRED.

### K.5 디스코드

**GET /api/discord/invite-url?team=12** (팀장만) → 200 `{ "url": "https://discord.com/oauth2/authorize?client_id=...&scope=bot&permissions=66560&response_type=code&redirect_uri=...&state=..." }`

**GET /api/discord/callback?guild_id=&state=&code=&permissions=** → 302 `{FRONTEND_URL}/teams/12/connect?discord=ok` (실패 시 `?discord=error&reason=state|denied`). 사용자가 취소하면 디스코드가 `error=access_denied`를 붙여 보냅니다.

**GET /api/teams/:id/discord/channels** → `[{ "channel_id": "1311…", "name": "일반", "selected": true }]`

**POST /api/teams/:id/discord/fetch**

```json
// 요청
{ "channel_ids": ["1311…", "1312…"], "mode": "FULL" }   // mode: FULL | INCREMENTAL
// 202
{ "job_ids": [22, 23] }
```
오류: 404(봇 미초대), 409 JOB_RUNNING, 502(디스코드 401/403 — message에 이유).

### K.6 깃허브

**POST /api/teams/:id/github/sync**

```json
// 요청 (처음 한 번 repo 지정, 이후는 생략 가능)
{ "repo": "owner/repo-name", "mode": "FULL" }
// 202
{ "job_id": 24, "source_id": 6 }
```
오류: 400(형식), 404(레포 없음 또는 토큰 권한 없음), 409 JOB_RUNNING.

### K.7 구글

**GET /api/google/auth?team=12** → 302 구글 로그인 (H.1). **GET /api/google/link?team=12** → `openid`만 요청해 본인 `people/<sub>` 매핑.
**GET /api/google/callback** → 302 `{FRONTEND_URL}/teams/12/connect?google=ok`.

**POST /api/teams/:id/drive/sync**

```json
// 요청
{ "folder_id": "1AbCdEfGhIjKlMnOp", "mode": "FULL" }
// 202
{ "job_id": 25, "source_id": 7 }
```
오류: 409 `GOOGLE_NOT_CONNECTED`(토큰 없음/만료 → 프론트가 재연결 버튼 표시), 404(폴더 접근 불가).

### K.8 작업 진행률

**GET /api/jobs/:jobId** (그 팀 팀원만)

```json
{ "job_id": 22, "source_id": 3, "provider": "DISCORD", "status": "RUNNING",
  "fetched_count": 1200, "message": null,
  "started_at": "2026-12-01T20:10:00+09:00", "finished_at": null, "result": null }
```
프론트는 `status`가 DONE/FAILED가 될 때까지 2초마다 호출합니다. **GET /api/teams/:id/jobs?limit=20** → 최근 작업 목록.

### K.9 동료평가

**GET /api/teams/:id/peer-evaluations/me** → 내가 평가할 대상과 기존 제출 여부 `{ "targets": [{ "member_id": 32, "display_name": "김*수" }], "submitted": false }`

**POST /api/teams/:id/peer-evaluations**

```json
// 요청: 자기 자신을 뺀 팀원 전원
{ "evaluations": [
    { "evaluatee_id": 32, "grade": "A", "comment": "DB 설계 주도" },
    { "evaluatee_id": 33, "grade": "B", "comment": "프론트 화면 담당" },
    { "evaluatee_id": 34, "grade": "C", "comment": "회의 참석 적음" } ] }
// 201
{ "saved": 3 }
```
서버 검사(트랜잭션 하나로 저장): 팀 인원이 최소 3명 이상(2명 팀은 서로 다른 등급 2개 규칙 불가 → 422 `MIN_MEMBERS_REQUIRED`), 대상이 정확히 (팀원 수 − 1)명, 자기 자신 없음, 중복 없음, 등급 A/B/C, 서로 다른 등급 2개 이상. 위반 시 422 `PEER_RULE_VIOLATION` + `details.rule` = `MIN_MEMBERS_REQUIRED` | `SELF_EVAL` | `MISSING_MEMBER` | `DUPLICATE` | `SINGLE_GRADE`. 이미 제출했으면 409 `ALREADY_SUBMITTED`(마감 전 수정은 `PUT` 같은 본문으로 허용).

**GET /api/teams/:id/peer-evaluations/status** (팀장만) → `[{ "evaluator_id": 31, "status": "OK" }, { "evaluator_id": 34, "status": "INVALID" }]` (8.5의 4번 쿼리). 누가 누구에게 무슨 등급을 줬는지는 어떤 API로도 공개하지 않습니다.

### K.10 점수

**POST /api/teams/:id/scores/recalc** → 200 `{ "calc_date": "2026-12-04", "members": 4 }` (동기 실행, 수 초 이내)

**GET /api/teams/:id/dashboard?mask=true**

```json
{
  "calc_date": "2026-12-04",
  "team_avg": 38.5,
  "weights": { "chat": 0.25, "git": 0.30, "drive": 0.20, "consistency": 0.10, "peer": 0.15 },
  "members": [
    { "member_id": 31, "display_name": "홍*동", "total": 70.5, "ratio_to_avg": 183.1, "rank": 1,
      "label": "LEADER",
      "areas": { "chat": 80, "git": 75, "drive": 60, "consistency": 55, "peer": 70 } }
  ],
  "weekly": [ { "week_start": "2026-11-23", "member_id": 31, "activity": 42 } ],
  "disclaimer": "점수는 판정이 아니라 근거 자료입니다."
}
```
`mask=true`(기본)면 이름 가운데를 `*`로 바꿉니다(2글자는 `홍*`). 발표·보고서 캡처 시 실명 노출을 막기 위해 기본값은 마스킹이며, 인증된 같은 팀원은 UI 토글(`?mask=false`)로 팀 내부 확인용 실명을 볼 수 있습니다.

**GET /api/teams/:id/members/:mid/evidence?area=git&page=1**

```json
{
  "member_id": 31, "display_name": "홍*동",
  "areas": { "chat": 80, "git": 75, "drive": 60, "consistency": 55, "peer": 70 },
  "git": { "commits": [ { "sha": "a1b2c3d", "at": "2026-12-02T21:14:00+09:00", "message": "feat: 점수 계산 SQL", "added": 120, "deleted": 8, "excluded": false } ] },
  "chat": { "by_category": { "업무": 120, "일정": 30, "질문": 22, "답변": 41, "잡담": 199, "기타": 0 },
            "avg_reply_min": 14, "unanswered": 1,
            "summaries": [ { "week_start": "2026-11-30", "text": "ERD 초안을 공유하고 회의 일정을 제안함" } ] },
  "drive": { "activities": [ { "at": "2026-11-29T14:12:44+09:00", "action": "EDIT", "title": "중간보고서.docx" } ] },
  "peer": { "received": 3, "avg": 2.4, "comments": ["DB 설계 주도", "일정 조율이 빨랐음"] }
}
```
`area` 생략 시 영역별 최근 20개씩. 원문 메시지는 반환하지 않습니다. `peer.comments`는 평가자 익명성 보호를 위해 **① 본인의 근거 화면 조회(`mid == 로그인한 본인의 member_id`) ② 팀 전원 평가 완료(또는 마감 이후) ③ 유효 평가 3건 이상(4명 이상 팀)** 세 조건을 모두 만족할 때만 작성자 정보 없이 순서를 섞어 반환하며, 조건 미충족 시 빈 배열 `[]`을 반환합니다.

---

## 부록 L. 프론트엔드 화면별 컴포넌트와 호출 API

| 경로 | 화면 (10장 번호) | 주요 컴포넌트 | 호출 API |
|---|---|---|---|
| `/login` | 1. 로그인 | `LoginForm` | POST /auth/login |
| `/signup` | 1. 회원가입 | `SignupForm` | POST /auth/signup |
| `/teams` | 2. 내 팀 목록 | `TeamList`, `CreateTeamDialog`, `JoinByCodeInput` | GET /teams, POST /teams, POST /teams/join |
| `/teams/:id/settings` | 3. 팀 설정 | `ConsentCard`, `InviteCodeBox`, `AccountMappingTable`, `WeightSliders` | GET /teams/:id, POST /teams/:id/consent, POST /teams/:id/invite, GET·PUT /teams/:id/accounts, PUT /teams/:id/settings |
| `/teams/:id/connect` | 4. 데이터 연결 | `KakaoUploadCard`(기존 방 갱신 / 새 방 추가 선택), `DiscordConnectCard`(봇 추가 버튼, 채널 체크박스, "디스코드 대화 불러오기"), `GithubRepoCard`, `DriveConnectCard`(구글 로그인, 폴더 ID 입력), `SourceList` | POST kakao/upload, GET /discord/invite-url, GET discord/channels, POST discord/fetch, POST github/sync, GET /google/auth, POST drive/sync, GET·DELETE sources |
| `/teams/:id/jobs` | 5. 수집 진행 상황 | `JobProgress`(상태 배지, "1,200개 완료", 경고 문구) | GET /teams/:id/jobs, GET /jobs/:jobId (2초 폴링) |
| `/teams/:id` | 6. 팀 대시보드 | `DisclaimerBanner`, `ScoreTable`(총점, 평균 대비 %, 분류 `RoleBadge`), `AreaBarChart`, `TrendChart`(주차별, Recharts LineChart), "다시 계산" 버튼, 이름 마스킹 토글 | GET dashboard, POST scores/recalc |
| `/teams/:id/members/:mid` | 7. 개인 근거 | 영역 점수 막대, `EvidenceList`(탭: 코드/대화/문서/동료평가), 주간 요약 | GET members/:mid/evidence |
| `/teams/:id/peer` | 8. 동료평가 폼 | `GradePicker`(A/B/C 라디오) × 팀원 수, 사유 입력, 실시간 규칙 메시지(`peerRules.ts`), 제출 버튼(규칙 통과 시에만 활성) | GET peer-evaluations/me, POST/PUT peer-evaluations, (팀장) GET peer-evaluations/status |

공통:

- `api/client.ts`: `fetch(url, { credentials: "include" })`, 401이면 `/login`으로, 오류 본문의 `error.message`를 토스트로 표시.
- 로그인 필요 라우트는 `RequireAuth` 래퍼(`GET /auth/me`).
- 팀장 전용 버튼은 `role === "LEADER"`일 때만 보이게(서버도 검사).
- 연결 화면은 URL의 `?discord=ok|error`, `?google=ok|error`를 읽어 결과 안내.
- `peerRules.ts`:

```ts
export type Grade = "A" | "B" | "C";
export function checkPeer(myId: number, memberIds: number[], picks: Record<number, Grade | undefined>): string[] {
  const errors: string[] = [];
  if (memberIds.length < 3) {
    errors.push("동료평가는 팀원이 3명 이상일 때만 제출할 수 있어요");
    return errors;
  }
  const targets = memberIds.filter((id) => id !== myId);
  if (picks[myId]) errors.push("자기 자신은 평가할 수 없어요");
  const missing = targets.filter((id) => !picks[id]);
  if (missing.length) errors.push(`아직 ${missing.length}명을 평가하지 않았어요`);
  const grades = new Set(targets.map((id) => picks[id]).filter(Boolean));
  if (!missing.length && grades.size < 2) errors.push("서로 다른 등급을 2개 이상 써야 해요");
  return errors;
}
```

---

## 부록 M. 단계별 구현 순서와 완료 기준

12번 일정과 같은 순서입니다. 각 단계는 완료 기준을 모두 만족해야 다음으로 넘어갑니다.

| 단계 | 내용 | 담당(11번 역할) | 완료 기준 |
|---|---|---|---|
| 1 | 레포 생성, 폴더 구조(부록 A), `.env.example`, RDS·DynamoDB 생성(부록 B) | 백엔드·DB | 팀원 전원이 `mysql`로 RDS 접속, `aws dynamodb describe-table --table-name raw_messages`가 ACTIVE |
| 2 | `0001_schema.sql` 마이그레이션, Axum 골격, `/api/health`, 재시작 고착 복구 | 백엔드·DB | `cargo run` 시 마이그레이션 자동 적용, `SHOW TABLES`에 18개 테이블, `GET /api/health` 200, `RUNNING` 행 넣고 재시작 시 `FAILED` 전환 확인 |
| 3 | Vite 프로젝트, 라우터, API 클라이언트, 로그인/회원가입 | 프론트·보고서 | 브라우저에서 가입 → 로그인 → 새로고침해도 로그인 유지 |
| 4 | 팀·초대·참여·동의·설정 API와 화면 | 백엔드·DB, 프론트 | 두 계정으로 팀 생성·초대 코드 참여, 동의 상태(LLM 전송 고지 포함)가 화면에 반영, 가중치 합 ≠ 1이면 400 |
| 5 | 디스코드 앱 생성(B.4), 구글 프로젝트·테스트 사용자(B.6) | 수집기, LLM·분석 | 초대 URL로 테스트 서버에 봇 추가 성공, 구글 동의 화면에 팀원 계정 로그인 가능 |
| 6 | 카톡 파서(부록 E) + 단위 테스트 + DynamoDB 저장 | 수집기, LLM·분석 | `cargo test kakao` 통과(부록 N 샘플 3형식 + CSV + `SYS_TIMED` 순서), 실제 단톡 파일 실패 줄 5% 이하, 같은 방 재업로드 시 기존 `category` 보존 및 신규만 저장 확인 |
| 7 | 디스코드 수집(부록 F) | 수집기 | 테스트 채널 250개 메시지 → 3페이지로 250개 저장, 다시 INCREMENTAL 실행 시 새 메시지만 추가, 진행률 화면 갱신 |
| 8 | 깃허브 수집(부록 G) | 수집기 | 이 프로젝트 레포에서 머지 커밋·lock 파일이 제외되어 `git_daily_stats` 합계가 `git log --no-merges --numstat`과 일치, 레포 2개 연결 시 서로 덮어쓰지 않고 합산 확인 |
| 9 | 드라이브 수집(부록 H) | LLM·분석 | 팀 폴더 테스트 파일 업로드·수정·댓글 각 1회 → `drive_activities`에 CREATE/EDIT/COMMENT 3건, 같은 커서 경계로 INCREMENTAL 재실행 시 중복 0건 |
| 10 | 계정 매핑 API·화면, `identity_candidates` | 프론트, 백엔드·DB | 후보 목록에서 연결하면 원천 데이터 `member_id`가 채워지고 후보에서 사라짐 |
| 11 | LLM 분류·요약(부록 I), `llm_usage` 상한, 대화 집계(`chat_message_stats`) | LLM·분석 | 샘플 40개 메시지 수동 정답과 비교해 일치율 80% 이상, `LLM` 완료 메시지 재실행 시 호출 0건, `FAILED` 건만 `/chat/analyze`로 재분류 확인 |
| 12 | 점수 계산(부록 J), 8장 SQL, 대시보드·근거 API | 백엔드·DB, LLM·분석 | `cargo test scoring`이 J.4 예시 값과 소수 첫째 자리까지 일치, 8.3·8.4(드라이브 포함) 쿼리 결과가 API와 같음 |
| 13 | 동료평가 API·폼 | 프론트, 백엔드·DB | 규칙 5가지 위반 케이스(3명 미만 포함) 각각 422, 정상 제출 201, DB CHECK가 자기 평가 INSERT를 거부, 사유 공개 3조건(본인·전원 완료·3건 이상) 동작 확인 |
| 14 | 대시보드·근거 화면, 마스킹, 안내 문구 | 프론트·보고서 | 4명 데이터로 표·차트 표시, 마스킹 토글 동작, 원문이 어떤 응답에도 없음 |
| 15 | EC2 배포(부록 O) | 백엔드·DB | 외부에서 `http://<EC2>/` 접속, 재부팅 후에도 자동 실행 |
| 16 | 실제 팀 데이터로 시험, SQL 결과 캡처, 보고서·발표 | 전원 | 14번 목차 항목별 캡처 확보, 제출 체크리스트 완료 |

---

## 부록 N. 테스트 계획과 샘플 데이터

### N.1 카톡 샘플 파일 (`tests/fixtures/`)

`kakao_android.txt`:

```text
B2 DB팀플 님과 카카오톡 대화
저장한 날짜 : 2026-12-01 23:00:00

2026년 11월 28일 토요일
2026년 11월 28일 오후 2:03, 홍길동 : ERD 초안 드라이브에 올렸어요
확인 부탁해요
2026년 11월 28일 오후 2:10, 김철수 : 확인했어요 users에 email unique 넣으면 좋을 듯
2026년 11월 28일 오후 2:11, 이영희 : 사진
2026년 11월 28일 오후 2:15, 홍길동 : @박민수 내일 7시 회의 가능?
2026년 11월 28일 오후 11:58, 박민수 : 삭제된 메시지입니다.
2026년 11월 29일 일요일
2026년 11월 29일 오전 12:05, 박민수님이 나갔습니다.
```

기대 결과: TEXT 메시지 3개(첫 메시지는 `"ERD 초안 드라이브에 올렸어요\n확인 부탁해요"` 두 줄), PHOTO 1, DELETED 1, SYSTEM 1, `failed_lines = 0`, 마지막 SYSTEM 시각 `2026-11-29T00:05:00+09:00`, 멘션 `["박민수"]`, 홍길동 멘션 질문 뒤 6시간 내 박민수의 TEXT 없음 → 박민수 `unanswered = 1`.

`kakao_ios.txt`: 같은 내용을 `2026. 11. 28. 오후 2:03, 홍길동 : ...` 형식으로. 기대 결과 동일.

`kakao_windows.txt`:

```text
B2 DB팀플 님과 카카오톡 대화
저장한 날짜 : 2026-12-01 23:00:00

--------------- 2026년 11월 28일 토요일 ---------------
[홍길동] [오후 2:03] ERD 초안 드라이브에 올렸어요
확인 부탁해요
[김철수] [오후 2:10] 확인했어요 users에 email unique 넣으면 좋을 듯
[이영희] [오후 2:11] 사진
[홍길동] [오후 2:15] @박민수 내일 7시 회의 가능?
```

`kakao_mac.csv`:

```text
Date,User,Message
2026-11-28 14:03:00,"홍길동","ERD 초안 드라이브에 올렸어요
확인 부탁해요"
2026-11-28 14:10:00,"김철수","확인했어요 users에 email unique 넣으면 좋을 듯"
```

경계 케이스 테스트: `오전 12:30` → 00:30, `오후 12:30` → 12:30, 이름에 ` : `가 포함된 메시지 본문(첫 ` : `에서만 분리), `SYS_TIMED`가 `ANDROID`/`IOS` 패턴보다 뒤에 검사되는지 확인, 빈 파일 → 422, UTF-8 BOM, CP949 인코딩 파일. (참고: 윈도우 형식은 여러 줄 본문 중간이 `[이름] [오전 9:00]` 형태와 우연히 겹치면 새 메시지로 분리되는 포맷 한계가 있음)

### N.2 개발용 시드 데이터 (`backend/seeds/dev_seed.sql`, 운영 DB에는 넣지 않음 — `migrations/` 밖에 보관)

```sql
INSERT INTO users (user_id, email, display_name, password_hash) VALUES
 (1,'m1@test.local','팀원1','$argon2id$dev'),(2,'m2@test.local','팀원2','$argon2id$dev'),
 (3,'m3@test.local','팀원3','$argon2id$dev'),(4,'m4@test.local','팀원4','$argon2id$dev');
INSERT INTO teams (team_id, name, course_code, leader_user_id) VALUES (1,'테스트팀','DB-B2',1);
INSERT INTO team_settings (team_id, project_start, project_end) VALUES (1,'2026-11-28','2026-12-09');
INSERT INTO team_members (member_id, team_id, user_id, role, consent_at) VALUES
 (1,1,1,'LEADER',NOW()),(2,1,2,'MEMBER',NOW()),(3,1,3,'MEMBER',NOW()),(4,1,4,'MEMBER',NOW());
INSERT INTO data_sources (source_id, team_id, provider, external_ref, display_name) VALUES
 (1,1,'GOOGLE_DRIVE','test-folder-id','테스트 팀 폴더'),
 (2,1,'GITHUB','team/contrib-eval','메인 레포');

INSERT INTO git_daily_stats (source_id, member_id, stat_date, commits, lines_added, lines_deleted, prs, issues, reviews) VALUES
 (2,1,'2026-12-01',5,400,50,1,1,2),(2,1,'2026-12-03',4,300,40,1,0,1),(2,1,'2026-12-05',3,120,30,0,0,1),
 (2,2,'2026-12-02',3,200,20,1,0,1),(2,2,'2026-12-04',2,100,10,0,1,0),
 (2,3,'2026-12-03',2,150,15,0,0,0),
 (2,4,'2026-12-08',1,10,2,0,0,0);

INSERT INTO chat_message_stats (member_id, stat_date, provider, category_id, msg_count, char_count, reply_sec_sum, reply_count, mentioned_questions, unanswered) VALUES
 (1,'2026-11-28','KAKAO',1,30,1800,3000,10,0,0),(1,'2026-11-28','KAKAO',2,8,300,960,4,0,0),(1,'2026-11-28','KAKAO',5,20,200,0,0,0,0),
 (2,'2026-11-28','KAKAO',1,18,1000,4800,8,0,0),(2,'2026-11-29','DISCORD',4,12,500,2520,6,0,0),
 (3,'2026-11-29','KAKAO',1,10,500,4500,5,1,0),(3,'2026-11-29','KAKAO',5,25,250,0,0,0,0),
 (4,'2026-11-30','KAKAO',3,0,0,0,0,2,2),(4,'2026-11-30','KAKAO',5,6,40,0,0,0,0);

INSERT INTO drive_activities (source_id, member_id, actor_key, file_id, file_title, action, occurred_at) VALUES
 (1,1,'people/1','f1','중간보고서.docx','CREATE','2026-11-29 14:00:00'),(1,2,'people/2','f1','중간보고서.docx','EDIT','2026-11-30 10:00:00'),
 (1,2,'people/2','f2','ERD초안.drawio','CREATE','2026-12-01 11:00:00'),(1,2,'people/2','f2','ERD초안.drawio','COMMENT','2026-12-01 12:00:00'),
 (1,3,'people/3','f1','중간보고서.docx','EDIT','2026-12-02 15:00:00');

INSERT INTO peer_evaluations (team_id, evaluator_id, evaluatee_id, grade) VALUES
 (1,1,2,'A'),(1,1,3,'B'),(1,1,4,'C'),
 (1,2,1,'A'),(1,2,3,'B'),(1,2,4,'C'),
 (1,3,1,'A'),(1,3,2,'A'),(1,3,4,'C'),
 (1,4,1,'B'),(1,4,2,'B'),(1,4,3,'B');   -- 팀원4는 등급 1종류 → INVALID
```

기대 결과:

- 8.5 규칙 검사: evaluator 1·2·3 `OK`, evaluator 4 `INVALID`(SINGLE_GRADE).
- 동료평가 점수(INVALID 평가자 4 제외): 팀원1 3.0(100), 팀원2 3.0(100), 팀원3 2.0(50), 팀원4 1.0(0). 8.5의 5번 쿼리는 원문 그대로면 INVALID 평가자까지 포함해 팀원1 2.6667, 팀원2 2.6667, 팀원3 2.0, 팀원4 1.0이 나오므로, 구현에서는 `WHERE evaluator_id IN (규칙 검사 OK인 평가자)` 조건을 더합니다.
- 점수 계산 후 예상: 팀원4가 `FREE_RIDER`(모든 영역 최하위), 팀원1이 `LEADER`. 정확한 값은 `tests/scoring.rs`에서 J장 공식으로 계산해 고정합니다.
- 8.2 집계 쿼리 결과(검증함):
  - 팀원1: msgs 58 / sub_ratio 0.6552 / avg_reply_sec 282.9초 / mentioned_q 0 / unanswered 0 / commits 12 / active_days 3 / drive 1
  - 팀원2: msgs 30 / sub_ratio 1.0000 / avg_reply_sec 522.9초 / mentioned_q 0 / unanswered 0 / commits 5 / active_days 2 / drive 3
  - 팀원3: msgs 35 / sub_ratio 0.2857 / avg_reply_sec 900.0초 / mentioned_q 1 / unanswered 0 / commits 2 / active_days 1 / drive 1
  - 팀원4: msgs 6 / sub_ratio 0.0000 / avg_reply_sec NULL / mentioned_q 2 / unanswered 2 / commits 1 / active_days 1 / drive 0
- 8.4 무임승차 후보 쿼리(수정본 HAVING, `CURDATE()` = 2026-12-09 가정 시 팀원4 마지막 활동 12/8이므로 7일 조건 불충족 → 0행. `CURDATE()` = 2026-12-16이면 팀원4만 1행)로 날짜 조건 동작 확인.
- `INSERT INTO peer_evaluations (team_id, evaluator_id, evaluatee_id, grade) VALUES (1,1,1,'A');` → CHECK 위반 오류.
- `... grade 'D'` → CHECK 위반 오류.

### N.3 테스트 종류

| 종류 | 대상 | 방법 |
|---|---|---|
| 단위 | 카톡 파서, 시각 변환, 제외 규칙, 점수 공식, 동료평가 규칙(서버·`peerRules.ts`) | `cargo test`, `npm test`(vitest) |
| DB | DDL 실행, CHECK·UNIQUE·FK, 8장 쿼리 | 로컬 MySQL 8(또는 RDS 테스트 DB)에 `migrations/0001_schema.sql` + `seeds/dev_seed.sql` 실행 후 기대 결과 비교 |
| 통합 | API 흐름: 가입 → 팀 → 초대 → 동의 → 업로드 → 매핑 → 재계산 → 대시보드 | 스크립트(curl) 또는 `tests/api_flow.rs` |
| 외부 연동 | 디스코드 테스트 서버, 테스트 레포, 테스트 드라이브 폴더 | 부록 M 7~9단계 완료 기준 |
| 권한 | 다른 팀 API 접근 403, 팀장 전용 403, 원문 미노출 | 다른 계정으로 호출 |
| 수동 시연 | 우리 팀 실제 데이터(동의 후) | 12/5 일정 |

---

## 부록 O. EC2 배포

1. **인스턴스**: Amazon Linux 2023, `t3.small`(Rust 릴리스 빌드에 메모리 2GB 권장. `t2.micro`/`t3.micro`면 스왑 2GB 추가: `sudo dd if=/dev/zero of=/swapfile bs=1M count=2048 && sudo chmod 600 /swapfile && sudo mkswap /swapfile && sudo swapon /swapfile`).
2. **보안 그룹**: 인바운드 22(팀원 IP만), 80(전체). RDS 보안 그룹 3306 인바운드에 이 EC2 보안 그룹 추가.
3. **IAM 역할**: B.3 DynamoDB 권한을 가진 역할을 인스턴스에 연결(액세스 키를 서버에 두지 않음).
4. **설치**:

```bash
sudo dnf install -y git gcc openssl-devel
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y && source ~/.cargo/env
curl -fsSL https://rpm.nodesource.com/setup_20.x | sudo bash - && sudo dnf install -y nodejs
sudo timedatectl set-timezone Asia/Seoul
git clone <레포 주소> ~/contrib-eval
```

5. **빌드**:

```bash
cd ~/contrib-eval/frontend && npm ci && npm run build          # → frontend/dist
cd ~/contrib-eval/backend && cargo build --release            # → target/release/contrib-backend
```

6. **환경변수**: `/etc/contrib-eval.env`에 부록 C 값 작성(`PUBLIC_BASE_URL=http://<EC2 퍼블릭 DNS>`, `FRONTEND_URL=http://<EC2 퍼블릭 DNS>`, `BIND_ADDR=0.0.0.0:80`은 root 권한이 필요하므로 아래 서비스에서 capability를 줌, `STATIC_DIR=/home/ec2-user/contrib-eval/frontend/dist`). `chmod 600`.
7. **systemd** `/etc/systemd/system/contrib-eval.service`:

```ini
[Unit]
Description=Contribution evaluation backend
After=network-online.target

[Service]
User=ec2-user
WorkingDirectory=/home/ec2-user/contrib-eval/backend
EnvironmentFile=/etc/contrib-eval.env
ExecStart=/home/ec2-user/contrib-eval/backend/target/release/contrib-backend
AmbientCapabilities=CAP_NET_BIND_SERVICE
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

```bash
sudo systemctl daemon-reload && sudo systemctl enable --now contrib-eval
sudo journalctl -u contrib-eval -f      # 로그 확인
```

8. **외부 서비스 주소 갱신**:
   - **디스코드**: Redirects에 `http://<EC2 퍼블릭 DNS>/api/discord/callback` 추가.
   - **구글 OAuth 주의**: 구글은 `localhost` 외의 주소에서 **HTTP를 차단**하며 `amazonaws.com` 도메인도 OAuth 동의 화면의 승인된 도메인에 넣기 까다롭습니다. 둘 중 하나를 선택합니다.
     - **방법 A (EC2 직접 연동)**: 무료 도메인(예: DuckDNS) + Caddy 리버스 프록시로 자동 HTTPS를 붙이고 `https://<도메인>/api/google/callback` 등록.
     - **방법 B (일정 우선 대안)**: 드라이브 수집만 로컬 PC(`http://localhost:8080`, 같은 RDS 바라봄)에서 실행해 DB에 적재하고, EC2에서는 적재된 결과·대시보드만 서빙.
9. **업데이트**: `git pull && npm run build && cargo build --release && sudo systemctl restart contrib-eval`.
10. **확인**: `curl http://<EC2>/api/health` → 200, 브라우저 접속 후 부록 N.3 통합 흐름 한 번.
11. **발표 후**: EC2 중지, RDS 스냅샷 후 삭제(과금 방지), DynamoDB 원문은 TTL 또는 테이블 삭제.
