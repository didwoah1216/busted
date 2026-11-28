use contrib_backend::{
    analysis::scoring::{combine_area_scores, MemberAreaScores, ScoreWeights},
    auth::jwt::mask_name,
    collectors::github::{evaluate_commit, CommitFileStat},
    llm::prompt::{classify_by_rule, mask_for_llm},
    routes::peer::{validate_peer_submission, EvalInput},
};

#[test]
fn test_scoring_appendix_j4_example() {
    let areas = vec![
        MemberAreaScores { member_id: 1, chat: 80.0, git: 75.0, drive: 60.0, consistency: 55.0, peer: 70.0 },
        MemberAreaScores { member_id: 2, chat: 50.0, git: 45.0, drive: 40.0, consistency: 40.0, peer: 50.0 },
        MemberAreaScores { member_id: 3, chat: 30.0, git: 25.0, drive: 35.0, consistency: 20.0, peer: 25.0 },
        MemberAreaScores { member_id: 4, chat: 10.0, git: 5.0,  drive: 10.0, consistency: 20.0, peer: 15.0 },
    ];

    let res = combine_area_scores(&areas, ScoreWeights::default(), (true, true, true, true, true));
    assert_eq!(res.len(), 4);

    assert!((res[0].total_score - 70.50).abs() < 0.05);
    assert!((res[0].ratio_to_avg - 183.1).abs() < 0.1);
    assert_eq!(res[0].label, "LEADER");

    assert!((res[1].total_score - 45.50).abs() < 0.05);
    assert!((res[1].ratio_to_avg - 118.2).abs() < 0.1);
    assert_eq!(res[1].label, "CONTRIBUTOR");

    assert!((res[2].total_score - 27.75).abs() < 0.05);
    assert!((res[2].ratio_to_avg - 72.1).abs() < 0.1);
    assert_eq!(res[2].label, "PASSIVE");

    assert!((res[3].total_score - 10.25).abs() < 0.05);
    assert!((res[3].ratio_to_avg - 26.6).abs() < 0.1);
    assert_eq!(res[3].label, "FREE_RIDER");
}

#[test]
fn test_scoring_weight_redistribution_without_drive_and_peer() {
    let areas = vec![
        MemberAreaScores { member_id: 1, chat: 100.0, git: 100.0, drive: 0.0, consistency: 100.0, peer: 0.0 },
        MemberAreaScores { member_id: 2, chat: 50.0, git: 50.0, drive: 0.0, consistency: 50.0, peer: 0.0 },
    ];
    let res = combine_area_scores(&areas, ScoreWeights::default(), (true, true, false, true, false));
    assert!((res[0].total_score - 100.0).abs() < 0.05);
    assert!((res[1].total_score - 50.0).abs() < 0.05);
}

#[test]
fn test_github_exclusion_rules() {
    // 머지 커밋
    let m = evaluate_commit(2, Some("User"), Some("alice"), "Merge PR #1", &[]);
    assert!(m.excluded && m.exclude_reason == Some("MERGE"));

    // 봇 커밋
    let b = evaluate_commit(1, Some("Bot"), Some("dependabot[bot]"), "bump deps", &[]);
    assert!(b.excluded && b.exclude_reason == Some("BOT"));

    // lock 파일만 변경
    let l = evaluate_commit(
        1,
        Some("User"),
        Some("alice"),
        "update lock",
        &[CommitFileStat {
            filename: "package-lock.json".into(),
            additions: 500,
            deletions: 300,
            changes: 800,
            has_patch: true,
        }],
    );
    assert!(l.excluded && l.exclude_reason == Some("LOCK_ONLY"));

    // 포맷팅 커밋
    let fmt = evaluate_commit(
        1,
        Some("User"),
        Some("alice"),
        "style: run prettier",
        &[CommitFileStat {
            filename: "src/app.ts".into(),
            additions: 20,
            deletions: 10,
            changes: 30,
            has_patch: true,
        }],
    );
    assert!(fmt.excluded && fmt.exclude_reason == Some("FORMAT"));

    // 2,000줄 초과 시 2,000줄로 캡
    let big = evaluate_commit(
        1,
        Some("User"),
        Some("alice"),
        "feat: huge import",
        &[CommitFileStat {
            filename: "src/main.rs".into(),
            additions: 3000,
            deletions: 1000,
            changes: 4000,
            has_patch: true,
        }],
    );
    assert!(!big.excluded);
    assert_eq!(big.lines_added + big.lines_deleted, 2000);
}

#[test]
fn test_peer_evaluation_rules() {
    // 1. 3명 미만
    let err = validate_peer_submission(1, &[1, 2], &[EvalInput { evaluatee_id: 2, grade: "A".into(), comment: None }]).unwrap_err();
    assert_eq!(err.details.unwrap()["rule"], "MIN_MEMBERS_REQUIRED");

    // 2. 자기 평가
    let err = validate_peer_submission(
        1,
        &[1, 2, 3],
        &[
            EvalInput { evaluatee_id: 1, grade: "A".into(), comment: None },
            EvalInput { evaluatee_id: 2, grade: "B".into(), comment: None },
        ],
    ).unwrap_err();
    assert_eq!(err.details.unwrap()["rule"], "SELF_EVAL");

    // 3. 중복 평가
    let err = validate_peer_submission(
        1,
        &[1, 2, 3],
        &[
            EvalInput { evaluatee_id: 2, grade: "A".into(), comment: None },
            EvalInput { evaluatee_id: 2, grade: "B".into(), comment: None },
        ],
    ).unwrap_err();
    assert_eq!(err.details.unwrap()["rule"], "DUPLICATE");

    // 4. 누락
    let err = validate_peer_submission(
        1,
        &[1, 2, 3],
        &[EvalInput { evaluatee_id: 2, grade: "A".into(), comment: None }],
    ).unwrap_err();
    assert_eq!(err.details.unwrap()["rule"], "MISSING_MEMBER");

    // 5. 단일 등급
    let err = validate_peer_submission(
        1,
        &[1, 2, 3],
        &[
            EvalInput { evaluatee_id: 2, grade: "A".into(), comment: None },
            EvalInput { evaluatee_id: 3, grade: "A".into(), comment: None },
        ],
    ).unwrap_err();
    assert_eq!(err.details.unwrap()["rule"], "SINGLE_GRADE");

    // 정상
    assert!(validate_peer_submission(
        1,
        &[1, 2, 3],
        &[
            EvalInput { evaluatee_id: 2, grade: "A".into(), comment: Some("좋음".into()) },
            EvalInput { evaluatee_id: 3, grade: "B".into(), comment: Some("무난".into()) },
        ],
    ).is_ok());
}

#[test]
fn test_masking_and_rule_classifier() {
    assert_eq!(mask_name("홍길동"), "홍*동");
    assert_eq!(mask_name("홍길"), "홍*");
    assert_eq!(
        mask_for_llm("연락처 010-1234-5678 test@ac.kr https://ex.com/a?tok=1"),
        "연락처 [전화] [이메일] [링크]"
    );
    assert_eq!(classify_by_rule("내일 7시 회의 가능할까요?", false), "질문");
    assert_eq!(classify_by_rule("ERD 초안 올렸어요", false), "업무");
    assert_eq!(classify_by_rule("ㅋㅋㅋ", false), "잡담");
    assert_eq!(classify_by_rule("네 알겠습니다", true), "답변");
}
