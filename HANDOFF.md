# Busted — 작업 인수인계 문서 (HANDOFF)

> 작성일: 2026-11-28 (KST)
> 저장소 경로: `/home/ec2-user/busted`
> 서비스 주소 (HTTPS): `https://13-124-125-191.sslip.io`

---

## 1. 현재 서버 & 인프라 상태

- **EC2**: Amazon Linux 2023, EBS 20GB (여유 공간 약 13GB), `rustc 1.100.0`, `node v20.20.2`, `npm 10.8.2`
- **리버스 프록시 (HTTPS)**: **Caddy** (`systemd` 등록 완료, `/etc/caddy/Caddyfile`)
  - `https://13-124-125-191.sslip.io` → `127.0.0.1:8080` 자동 HTTPS(Let's Encrypt)
- **DB**: **AWS RDS Aurora MySQL 8.0.42** (`contrib` DB)
  - 자동 마이그레이션 2건 적용 완료 (총 **19개 테이블**):
    - `backend/migrations/0001_schema.sql`: 기본 18개 테이블
    - `backend/migrations/0002_raw_messages.sql`: 대화 원문 테이블 (`raw_messages`, JSON `mentions`, `PRIMARY KEY (room_id, ts_seq)`, `idx_team_ts`, `idx_ttl`)
  - 개발용 시드는 `backend/seeds/dev_seed.sql`에 별도 분리
- **환경변수 (`.env`)**: `/home/ec2-user/busted/.env` (`chmod 600`, `.gitignore`로 Git 제외)
  - 설정 완료: `DATABASE_URL`, 랜덤 보안 키 4종(`JWT_SECRET`, `STATE_SECRET`, `NAME_HASH_SECRET`, `TOKEN_ENC_KEY`), `PUBLIC_BASE_URL`/`FRONTEND_URL` (`https://13-124-125-191.sslip.io`), **Discord 봇**(`Buster`), **Google OAuth**
  - 미설정(선택): `GITHUB_TOKEN`(공개 레포는 토큰 없이도 수집 가능, 비공개·고용량 시 추가), `LLM_API_KEY` / `LLM_MODEL` (미설정 시 규칙 기반 자동 분류)

---

## 2. `docs/plan.md` 대비 변경·확정된 제품 사양

1. **DynamoDB → AWS RDS MySQL 통합**
   - 학교 AWS 계정 정책(`StudentSelfManagement`)으로 DynamoDB API가 차단되어, 원문 메시지(`raw_messages`)도 AWS RDS MySQL에 통합 (`backend/src/dynamo.rs`, `0002_raw_messages.sql`).
   - `INSERT IGNORE` + 250건 단위 멀티-로우 벌크 `INSERT` 및 250건 단위 `CASE` 벌크 `UPDATE` 적용. 부팅 시 TTL 만료 원문 자동 삭제 및 고착 `QUEUED`/`RUNNING` 작업 `FAILED` 복구.
2. **상호평가(동료평가) 제거 & 1인 대표 일괄 평가**
   - 동료평가 UI·라우트·점수 반영 제거.
   - 프로젝트 생성 시 소유자 자동 동의, 회원가입 없이도 `POST /api/teams/:id/members`로 가상 평가 대상 팀원(`virtual-*@local.busted`)을 바로 추가 가능.
3. **점수 2영역 단순화 (대화 40% · 결과물 60%)**
   - `대화(chat)` 40% + `결과물(deliverable: 코드·문서 통합)` 60% (둘 중 한쪽 데이터만 있으면 있는 영역 100%로 자동 재분배).
   - 프로젝트 시작/종료 날짜 입력 및 날짜 필터 제거 → 업로드·수집된 전체 기간 데이터 평가.
4. **카톡·디스코드 선택적 수집 기간 & 디스코드 복붙 파서**
   - 카톡 업로드 및 디스코드 수집 시 선택적 기간(`since` ~ `until`) 지정 가능 (디스코드는 종료일 Snowflake 커서부터 시작해 시작일 이전 도달 시 즉시 종료).
   - 디스코드 봇 초대 권한이 없을 때를 위해 **직접 붙여넣기 서브 팝업**(`POST /api/teams/:id/discord/paste`, `NEE6 / 앱` 등 봇 메시지 자동 제외) 지원.
   - **봇 우선 규칙**: 디스코드 봇이 연결되면 직접 붙여넣기 버튼 비활성화 + 기존 복붙 데이터 자동 삭제 및 `/paste` 요청 409 차단.
5. **UI/UX 구성**
   - **좌측 고정 사이드바** (`Layout.tsx`): 한 계정에서 여러 프로젝트 생성·전환·삭제.
   - **중앙 온보딩 위자드 팝업** (`ProjectWizardModal.tsx`, 전 단계 `580×580px` 통일, 내부 스크롤):
     - 이름 입력 → `1. 카카오톡` (드래그&드롭 + 기간 + 1~4 가이드) → `2. 디스코드` (봇 추가 / 직접 붙여넣기 서브팝업 + 가이드) → `3. 드라이브` → `4. GitHub`
     - 파일/연결 없으면 `다음 →` 비활성화, `건너뛰기` 단계는 상단 배지 빨간색 / 완료 단계는 초록색, `← 이전` 버튼 포함.
   - **데이터 연결 페이지** (`ConnectPage.tsx`): 상단에 연결된 링크·서비스, 하단에 미연결 자료 분리 (고정 2열 `.grid-2-fixed`로 카드 비율 유지).
   - **시각적 인물 매핑** (`MappingPage.tsx`, `VisualAccountMapper.tsx`): 드래그&드롭 또는 클릭-클릭으로 서로 다른 서비스 이름을 같은 팀원 카드에 연결/해제 (`DELETE /api/teams/:id/accounts/:aid`), `+ 새 인물로 등록` 1클릭 지원.
   - **대시보드** (`DashboardPage.tsx`): 2영역 점수표·막대차트 + **열람코드 공유 카드** (8자리 코드 발급·복사), `프로젝트 설정` 탭 제거.
   - **수집 진행률** (`JobsPage.tsx`): 2초 폴링 + 단계 메시지 + 실행 중 작업 **중단** 버튼 (`POST /api/jobs/:jobId/cancel`).

---

## 3. 최근 디버깅으로 수정 완료한 버그

- `routes/accounts.rs`: GitHub 계정 매핑/해제 직후 `git_daily_stats`를 `git_commits`에서 즉시 재집계(`rebuild_team_git_daily_stats`)해 `deliverable` 점수가 바로 반영되도록 수정
- `routes/teams.rs`: `DELETE /api/teams/:id` 시 소속 가상 팀원(`virtual-%@local.busted`)의 `users` 행까지 트랜잭션으로 정리
- `routes/teams.rs`: 열람코드 참여 인원 상한 5명 → 20명으로 확대
- `routes/jobs.rs`: MySQL `JSON` 컬럼(`result_json`)을 `CAST(j.result_json AS CHAR)`로 안전하게 디코딩

---

## 4. 자주 쓰는 명령어

```bash
# 프론트엔드 테스트 & 빌드 (빌드 결과는 backend가 ServeDir로 즉시 서빙)
cd /home/ec2-user/busted/frontend
npm test
npm run build

# 백엔드 테스트 & 빌드
cd /home/ec2-user/busted/backend
cargo test
cargo build

# 백엔드 실행 (개발용)
cd /home/ec2-user/busted/backend && ./target/debug/contrib-backend

# 헬스체크
curl -sS https://13-124-125-191.sslip.io/api/health

# Caddy 상태/로그
sudo systemctl status caddy
sudo journalctl -u caddy -n 50 --no-pager
```

---

## 5. 다음으로 진행할 만한 작업 (선택)

1. **Git 커밋 & 푸시**: 현재 작업물(`backend/`, `frontend/`, `deploy/`, `.env.example`, `HANDOFF.md`)을 GitHub에 커밋·푸시 (`.env`는 `.gitignore`로 제외됨).
2. **운영용 systemd 등록**: `cargo build --release` 후 `deploy/contrib-eval.service`를 `/etc/systemd/system/`에 등록해 SSH/CLI 종료 후에도 서버가 상시 실행되도록 구성.
3. **외부 키 보강 (선택)**: `.env`에 `LLM_API_KEY` + `LLM_MODEL`(예: `gpt-4o-mini`) 또는 `GITHUB_TOKEN` 추가.
4. **Discord Redirects 확인**: Discord 개발자 포털 → OAuth2 → Redirects에 `https://13-124-125-191.sslip.io/api/discord/callback` 등록 확인.
