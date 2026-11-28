use chrono::{DateTime, FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use once_cell::sync::Lazy;
use regex::Regex;

// 메시지 패턴 (부록 E.2)
static ANDROID: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^(\d{4})년 (\d{1,2})월 (\d{1,2})일 (오전|오후) (\d{1,2}):(\d{2}), (.+?) : (.*)$")
        .unwrap()
});
static IOS: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^(\d{4})\. (\d{1,2})\. (\d{1,2})\. (오전|오후) (\d{1,2}):(\d{2}), (.+?) : (.*)$")
        .unwrap()
});
static WIN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^\[(.+?)\] \[(오전|오후) (\d{1,2}):(\d{2})\] (.*)$").unwrap());

// 날짜 구분선 (안드로이드·아이폰·윈도우)
static DATE_LINE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^-*\s*(\d{4})년 (\d{1,2})월 (\d{1,2})일 [월화수목금토일]요일\s*-*$").unwrap()
});

// 시스템 메시지 (시각 있는 안드로이드/아이폰 형식 — 반드시 ANDROID/IOS 뒤에 검사)
static SYS_TIMED: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"^(\d{4})(?:년 |\. )(\d{1,2})(?:월 |\. )(\d{1,2})(?:일|\.) (오전|오후) (\d{1,2}):(\d{2}), (.+)$",
    )
    .unwrap()
});

// 헤더
static HEADER: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^(.+) 님과 카카오톡 대화$|^저장한 날짜 ?: ").unwrap());

// 본문 종류 판별
static SYS_BODY: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"님이 (들어왔습니다|나갔습니다|.+님을 초대했습니다|.+님을 내보냈습니다)\.?$")
        .unwrap()
});
static PHOTO_BODY: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(사진( \d+장)?|동영상)$").unwrap());
static MENTION: Lazy<Regex> = Lazy::new(|| Regex::new(r"@([^\s@]{1,20})").unwrap());

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MsgType {
    Text,
    Photo,
    File,
    Emoticon,
    Deleted,
    System,
}

impl MsgType {
    pub fn as_str(&self) -> &'static str {
        match self {
            MsgType::Text => "TEXT",
            MsgType::Photo => "PHOTO",
            MsgType::File => "FILE",
            MsgType::Emoticon => "EMOTICON",
            MsgType::Deleted => "DELETED",
            MsgType::System => "SYSTEM",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ParsedMsg {
    pub at: DateTime<FixedOffset>,
    pub author: String,
    pub text: String,
    pub msg_type: MsgType,
    pub mentions: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ParseResult {
    pub format: String,
    pub room_name: Option<String>,
    pub messages: Vec<ParsedMsg>,
    pub failed_lines: usize,
    pub total_lines: usize,
}

pub fn kst_offset() -> FixedOffset {
    FixedOffset::east_opt(9 * 3600).expect("valid KST offset")
}

/// UTF-8(BOM 제거) 우선, 실패 시 CP949(EUC-KR)로 디코딩
pub fn decode_kakao_bytes(bytes: &[u8]) -> String {
    let text = match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => {
            let (cow, _, _) = encoding_rs::EUC_KR.decode(bytes);
            cow.into_owned()
        }
    };
    text.trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

fn to_kst_datetime(
    y: i32,
    m: u32,
    d: u32,
    ampm: &str,
    hour12: u32,
    min: u32,
) -> Option<DateTime<FixedOffset>> {
    let date = NaiveDate::from_ymd_opt(y, m, d)?;
    let hour24 = match (ampm, hour12) {
        ("오전", 12) => 0,
        ("오전", h) if h <= 11 => h,
        ("오후", 12) => 12,
        ("오후", h) if h <= 11 => h + 12,
        _ => return None,
    };
    let time = NaiveTime::from_hms_opt(hour24, min, 0)?;
    let naive = NaiveDateTime::new(date, time);
    kst_offset().from_local_datetime(&naive).single()
}

fn classify_body(text: &str) -> MsgType {
    let trimmed = text.trim();
    if trimmed == "삭제된 메시지입니다." {
        MsgType::Deleted
    } else if trimmed == "이모티콘" {
        MsgType::Emoticon
    } else if PHOTO_BODY.is_match(trimmed) {
        MsgType::Photo
    } else if trimmed.starts_with("파일: ") {
        MsgType::File
    } else if SYS_BODY.is_match(trimmed) {
        MsgType::System
    } else {
        MsgType::Text
    }
}

fn extract_mentions(text: &str) -> Vec<String> {
    MENTION
        .captures_iter(text)
        .map(|c| c[1].to_string())
        .collect()
}

fn finalize_msg(mut msg: ParsedMsg) -> ParsedMsg {
    // 여러 줄 합친 뒤 끝의 불필요한 개행 정리 및 msg_type/mentions 확정
    while msg.text.ends_with('\n') {
        msg.text.pop();
    }
    if msg.msg_type != MsgType::System {
        msg.msg_type = classify_body(&msg.text);
    }
    if msg.msg_type == MsgType::Text {
        msg.mentions = extract_mentions(&msg.text);
    } else {
        msg.mentions.clear();
    }
    msg
}

/// CSV 내보내기 파싱 (Date,User,Message)
pub fn parse_kakao_csv(input: &str) -> ParseResult {
    let normalized = input
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let total_lines = normalized.lines().count();
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(normalized.as_bytes());

    let mut messages = Vec::new();
    let mut failed_lines = 0usize;
    let kst = kst_offset();

    for rec in rdr.records() {
        let Ok(record) = rec else {
            failed_lines += 1;
            continue;
        };
        if record.len() < 3 {
            failed_lines += 1;
            continue;
        }
        let date_str = record[0].trim();
        let author = record[1].trim().to_string();
        let text = record[2].to_string();

        let Ok(naive) = NaiveDateTime::parse_from_str(date_str, "%Y-%m-%d %H:%M:%S") else {
            failed_lines += 1;
            continue;
        };
        let Some(at) = kst.from_local_datetime(&naive).single() else {
            failed_lines += 1;
            continue;
        };

        let msg = finalize_msg(ParsedMsg {
            at,
            author,
            text,
            msg_type: MsgType::Text,
            mentions: Vec::new(),
        });
        messages.push(msg);
    }

    ParseResult {
        format: "CSV".to_string(),
        room_name: None,
        messages,
        failed_lines,
        total_lines,
    }
}

/// 텍스트(.txt) 또는 CSV 자동 판별 파싱
pub fn parse_kakao(input: &str) -> ParseResult {
    let normalized = input
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    let first_non_empty = normalized.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    if first_non_empty.starts_with("Date,User,Message")
        || first_non_empty.starts_with("\"Date\",\"User\",\"Message\"")
    {
        return parse_kakao_csv(&normalized);
    }

    let mut room_name: Option<String> = None;
    let mut detected_format: Option<&'static str> = None;
    let mut current_date: Option<NaiveDate> = None;
    let mut last: Option<ParsedMsg> = None;
    let mut messages: Vec<ParsedMsg> = Vec::new();
    let mut failed_lines = 0usize;
    let mut total_lines = 0usize;

    for line in normalized.lines() {
        total_lines += 1;

        // 1. HEADER
        if let Some(cap) = HEADER.captures(line) {
            if let Some(m) = cap.get(1) {
                if room_name.is_none() {
                    room_name = Some(m.as_str().trim().to_string());
                }
            }
            continue;
        }

        // 2. 빈 줄
        if line.trim().is_empty() {
            if let Some(ref mut msg) = last {
                msg.text.push('\n');
            }
            continue;
        }

        // 3. DATE_LINE
        if let Some(cap) = DATE_LINE.captures(line.trim()) {
            if let (Ok(y), Ok(m), Ok(d)) = (
                cap[1].parse::<i32>(),
                cap[2].parse::<u32>(),
                cap[3].parse::<u32>(),
            ) {
                if let Some(date) = NaiveDate::from_ymd_opt(y, m, d) {
                    if let Some(prev) = last.take() {
                        messages.push(finalize_msg(prev));
                    }
                    current_date = Some(date);
                    continue;
                }
            }
        }

        // 4. ANDROID
        if let Some(cap) = ANDROID.captures(line) {
            if let (Ok(y), Ok(m), Ok(d), Ok(h), Ok(min)) = (
                cap[1].parse::<i32>(),
                cap[2].parse::<u32>(),
                cap[3].parse::<u32>(),
                cap[5].parse::<u32>(),
                cap[6].parse::<u32>(),
            ) {
                if let Some(at) = to_kst_datetime(y, m, d, &cap[4], h, min) {
                    if let Some(prev) = last.take() {
                        messages.push(finalize_msg(prev));
                    }
                    detected_format.get_or_insert("ANDROID");
                    current_date = Some(at.date_naive());
                    last = Some(ParsedMsg {
                        at,
                        author: cap[7].trim().to_string(),
                        text: cap[8].to_string(),
                        msg_type: MsgType::Text,
                        mentions: Vec::new(),
                    });
                    continue;
                }
            }
        }

        // 4b. IOS
        if let Some(cap) = IOS.captures(line) {
            if let (Ok(y), Ok(m), Ok(d), Ok(h), Ok(min)) = (
                cap[1].parse::<i32>(),
                cap[2].parse::<u32>(),
                cap[3].parse::<u32>(),
                cap[5].parse::<u32>(),
                cap[6].parse::<u32>(),
            ) {
                if let Some(at) = to_kst_datetime(y, m, d, &cap[4], h, min) {
                    if let Some(prev) = last.take() {
                        messages.push(finalize_msg(prev));
                    }
                    detected_format.get_or_insert("IOS");
                    current_date = Some(at.date_naive());
                    last = Some(ParsedMsg {
                        at,
                        author: cap[7].trim().to_string(),
                        text: cap[8].to_string(),
                        msg_type: MsgType::Text,
                        mentions: Vec::new(),
                    });
                    continue;
                }
            }
        }

        // 5. WIN
        if let Some(cap) = WIN.captures(line) {
            if let Some(date) = current_date {
                if let (Ok(h), Ok(min)) = (cap[3].parse::<u32>(), cap[4].parse::<u32>()) {
                    if let Some(at) = to_kst_datetime(
                        date.year_ce().1 as i32,
                        date.month(),
                        date.day(),
                        &cap[2],
                        h,
                        min,
                    ) {
                        if let Some(prev) = last.take() {
                            messages.push(finalize_msg(prev));
                        }
                        detected_format.get_or_insert("WINDOWS");
                        last = Some(ParsedMsg {
                            at,
                            author: cap[1].trim().to_string(),
                            text: cap[5].to_string(),
                            msg_type: MsgType::Text,
                            mentions: Vec::new(),
                        });
                        continue;
                    }
                }
            } else {
                failed_lines += 1;
                continue;
            }
        }

        // 6. SYS_TIMED (ANDROID/IOS 뒤에 검사!)
        if let Some(cap) = SYS_TIMED.captures(line) {
            if let (Ok(y), Ok(m), Ok(d), Ok(h), Ok(min)) = (
                cap[1].parse::<i32>(),
                cap[2].parse::<u32>(),
                cap[3].parse::<u32>(),
                cap[5].parse::<u32>(),
                cap[6].parse::<u32>(),
            ) {
                if let Some(at) = to_kst_datetime(y, m, d, &cap[4], h, min) {
                    if let Some(prev) = last.take() {
                        messages.push(finalize_msg(prev));
                    }
                    current_date = Some(at.date_naive());
                    messages.push(ParsedMsg {
                        at,
                        author: String::new(),
                        text: cap[7].trim().to_string(),
                        msg_type: MsgType::System,
                        mentions: Vec::new(),
                    });
                    continue;
                }
            }
        }

        // 7. 윈도우 형식에서 SYS_BODY만 있는 줄
        if detected_format == Some("WINDOWS") && SYS_BODY.is_match(line.trim()) {
            if let Some(date) = current_date {
                if let Some(prev) = last.take() {
                    messages.push(finalize_msg(prev));
                }
                let naive = NaiveDateTime::new(date, NaiveTime::from_hms_opt(0, 0, 0).unwrap());
                if let Some(at) = kst_offset().from_local_datetime(&naive).single() {
                    messages.push(ParsedMsg {
                        at,
                        author: String::new(),
                        text: line.trim().to_string(),
                        msg_type: MsgType::System,
                        mentions: Vec::new(),
                    });
                    continue;
                }
            }
        }

        // 8. 여러 줄 이어 붙이기
        if let Some(ref mut msg) = last {
            msg.text.push('\n');
            msg.text.push_str(line);
        } else {
            failed_lines += 1;
        }
    }

    if let Some(prev) = last.take() {
        messages.push(finalize_msg(prev));
    }

    ParseResult {
        format: detected_format.unwrap_or("UNKNOWN").to_string(),
        room_name,
        messages,
        failed_lines,
        total_lines,
    }
}

use chrono::Datelike;
