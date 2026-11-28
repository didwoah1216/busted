use contrib_backend::collectors::kakao::{decode_kakao_bytes, parse_kakao, MsgType};

#[test]
fn test_kakao_android_fixture() {
    let raw = include_str!("fixtures/kakao_android.txt");
    let res = parse_kakao(raw);
    assert_eq!(res.format, "ANDROID");
    assert_eq!(res.room_name.as_deref(), Some("B2 DB팀플"));
    assert_eq!(res.failed_lines, 0);
    assert_eq!(res.messages.len(), 6);

    let text_cnt = res.messages.iter().filter(|m| m.msg_type == MsgType::Text).count();
    let photo_cnt = res.messages.iter().filter(|m| m.msg_type == MsgType::Photo).count();
    let del_cnt = res.messages.iter().filter(|m| m.msg_type == MsgType::Deleted).count();
    let sys_cnt = res.messages.iter().filter(|m| m.msg_type == MsgType::System).count();
    assert_eq!(text_cnt, 3);
    assert_eq!(photo_cnt, 1);
    assert_eq!(del_cnt, 1);
    assert_eq!(sys_cnt, 1);

    assert_eq!(res.messages[0].text, "ERD 초안 드라이브에 올렸어요\n확인 부탁해요");
    assert_eq!(res.messages[3].mentions, vec!["박민수"]);
    assert_eq!(
        res.messages[5].at.to_rfc3339(),
        "2026-11-29T00:05:00+09:00"
    );
}

#[test]
fn test_kakao_ios_fixture() {
    let raw = include_str!("fixtures/kakao_ios.txt");
    let res = parse_kakao(raw);
    assert_eq!(res.format, "IOS");
    assert_eq!(res.failed_lines, 0);
    assert_eq!(res.messages.len(), 6);
    assert_eq!(res.messages[0].text, "ERD 초안 드라이브에 올렸어요\n확인 부탁해요");
    assert_eq!(res.messages[3].mentions, vec!["박민수"]);
    assert_eq!(
        res.messages[5].at.to_rfc3339(),
        "2026-11-29T00:05:00+09:00"
    );
}

#[test]
fn test_kakao_windows_fixture() {
    let raw = include_str!("fixtures/kakao_windows.txt");
    let res = parse_kakao(raw);
    assert_eq!(res.format, "WINDOWS");
    assert_eq!(res.failed_lines, 0);
    assert_eq!(res.messages.len(), 4);
    assert_eq!(res.messages[0].text, "ERD 초안 드라이브에 올렸어요\n확인 부탁해요");
    assert_eq!(res.messages[2].msg_type, MsgType::Photo);
    assert_eq!(res.messages[3].mentions, vec!["박민수"]);
}

#[test]
fn test_kakao_csv_fixture() {
    let raw = include_str!("fixtures/kakao_mac.csv");
    let res = parse_kakao(raw);
    assert_eq!(res.format, "CSV");
    assert_eq!(res.failed_lines, 0);
    assert_eq!(res.messages.len(), 2);
    assert_eq!(res.messages[0].text, "ERD 초안 드라이브에 올렸어요\n확인 부탁해요");
}

#[test]
fn test_kakao_edge_cases() {
    // 오전 12:30 -> 00:30, 오후 12:30 -> 12:30, 본문에 " : " 포함, BOM 처리
    let sample = "\u{feff}2026년 11월 28일 오전 12:30, 홍길동 : 키 : 값 테스트\n2026년 11월 28일 오후 12:30, 김철수 : 점심 시간\n";
    let res = parse_kakao(sample);
    assert_eq!(res.messages.len(), 2);
    assert_eq!(res.messages[0].at.to_rfc3339(), "2026-11-28T00:30:00+09:00");
    assert_eq!(res.messages[0].author, "홍길동");
    assert_eq!(res.messages[0].text, "키 : 값 테스트");
    assert_eq!(res.messages[1].at.to_rfc3339(), "2026-11-28T12:30:00+09:00");

    // CP949(EUC-KR) 디코딩
    let (encoded, _, _) = encoding_rs::EUC_KR.encode("2026년 11월 28일 오후 2:00, 홍길동 : 안녕하세요");
    let decoded = decode_kakao_bytes(&encoded);
    let cp949_res = parse_kakao(&decoded);
    assert_eq!(cp949_res.messages.len(), 1);
    assert_eq!(cp949_res.messages[0].text, "안녕하세요");

    // 빈 파일 -> 0건
    assert!(parse_kakao("").messages.is_empty());
}

#[test]
fn test_discord_paste_parser() {
    let sample = "\
자크 [ZTMY],  — 2026-11-16 오후 9:18
부짜 ㄷ
비가 와이? 비와이 — 2026-11-19 오후 5:36
내가 음식점을 잘못 고르나 일본 음식 짜
상 — 2026-11-19 오후 10:06
난
여객선 타고 후쿠오카 다녀왔거덩
아 좋더라
제키가 와이? 제키와이 — 2026-11-21 오후 7:59
ㅋ
NEE6
앱
 — 오전 4:04
@Buster가 pc방에 들어왔다!
";
    let msgs = contrib_backend::collectors::discord::parse_discord_paste(sample);
    // NEE6 봇 메시지는 제외되고 4개만 파싱
    assert_eq!(msgs.len(), 4);
    assert_eq!(msgs[0].author, "자크 [ZTMY]");
    assert_eq!(msgs[0].text, "부짜 ㄷ");
    assert_eq!(msgs[0].at.to_rfc3339(), "2026-11-16T21:18:00+09:00");
    assert_eq!(msgs[2].author, "상");
    assert_eq!(msgs[2].text, "난\n여객선 타고 후쿠오카 다녀왔거덩\n아 좋더라");
    assert_eq!(msgs[3].author, "제키가 와이? 제키와이");
    assert_eq!(msgs[3].text, "ㅋ");
}
