# Busted — 팀플 기여도 평가 시스템

팀 프로젝트에서 팀원이 실제로 남긴 활동 기록(카카오톡·디스코드 대화, 깃허브, 구글 드라이브, 동료평가)을 AWS RDS MySQL과 DynamoDB에 모아 팀원별 기여도 점수와 근거를 보여주는 웹 애플리케이션입니다.

> 상세 설계 및 구현 명세는 [docs/plan.md](docs/plan.md)를 참고하세요.

## 기술 스택

- **Backend**: Rust (Axum 0.7, tokio, sqlx 0.8 MySQL, aws-sdk-dynamodb, reqwest)
- **Frontend**: TypeScript, React 18, Vite, React Router, Recharts, TanStack Query
- **Database**: AWS RDS MySQL 8.0 (집계·점수·평가, 총 18개 테이블), AWS DynamoDB (`raw_messages`, 대화 원문 + TTL)

## 폴더 구조

```text
busted/
├── docs/plan.md               # 설계 및 구현 명세
├── .env.example               # 환경변수 템플릿 (부록 C)
├── backend/
│   ├── Cargo.toml
│   ├── migrations/
│   │   └── 0001_schema.sql    # 전체 DDL (서버 부팅 시 자동 마이그레이션)
│   ├── seeds/
│   │   └── dev_seed.sql       # 개발용 샘플 데이터 (수동 적용, 운영 DB 미적용)
│   ├── tests/fixtures/        # 테스트 샘플 파일
│   └── src/                   # Axum 백엔드 소스
└── frontend/
    └── src/                   # React + Vite 프론트엔드 소스
```

## 시작하기

### 1. 환경변수 설정

```bash
cp .env.example .env
# .env 파일에 RDS DATABASE_URL, 시크릿 키 등 값을 채워 넣습니다. (부록 C 참고)
```

### 2. 백엔드 실행

```bash
cd backend
cargo run
```

서버가 시작되면 다음이 자동으로 수행됩니다:
1. `backend/migrations/0001_schema.sql` 자동 마이그레이션
2. 이전 실행에서 `QUEUED` / `RUNNING` 상태로 고착된 `collection_jobs`를 `FAILED`로 복구
3. `GET /api/health` 헬스체크 엔드포인트 제공

### 3. 개발용 시드 데이터 적용 (선택, 개발 DB 전용)

```bash
mysql -h <RDS_ENDPOINT> -u <USER> -p <DB_NAME> < backend/seeds/dev_seed.sql
```
