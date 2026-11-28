use once_cell::sync::Lazy;
use regex::Regex;

pub const SYSTEM_PROMPT: &str = r#"너는 대학생 팀 프로젝트 단체 대화방의 메시지를 분류하는 도우미다.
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
5. 반드시 JSON 형식 {"labels":[{"i":0,"category":"업무","reply_to":null}],"summary":[{"a":"M1","text":"..."}]} 만 출력한다."#;

static PHONE_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"01[0-9]-?\d{3,4}-?\d{4}").unwrap());
static EMAIL_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap());
static URL_QUERY_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"https?://[^\s?]+\?[^\s]+").unwrap());

static RULE_QUESTION_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(어때|가능|할까|있어|뭐|언제|어디)").unwrap());
static RULE_SCHEDULE_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(회의|미팅|시|요일|마감|까지|모이|줌|디코)").unwrap());
static RULE_WORK_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(올렸|커밋|푸시|PR|완료|수정했|정리했|작성|자료|코드|ERD|SQL|보고서|발표)").unwrap()
});
static RULE_LAUGH_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^[ㅋㅎㅠㅜ\s!?.~]+$").unwrap());

/// LLM 전송 전 전화번호·이메일·URL 쿼리 마스킹 + 200자 제한
pub fn mask_for_llm(text: &str) -> String {
    let s = PHONE_RE.replace_all(text, "[전화]");
    let s = EMAIL_RE.replace_all(&s, "[이메일]");
    let s = URL_QUERY_RE.replace_all(&s, "[링크]");
    s.chars().take(200).collect()
}

/// 부록 I.4 규칙 기반 대체 분류
pub fn classify_by_rule(text: &str, prev_other_question_within_30m: bool) -> &'static str {
    let trimmed = text.trim();
    let char_len = trimmed.chars().count();

    if (trimmed.ends_with('?') || RULE_QUESTION_RE.is_match(trimmed)) && char_len >= 10 {
        return "질문";
    }
    if RULE_SCHEDULE_RE.is_match(trimmed) {
        return "일정";
    }
    if RULE_WORK_RE.is_match(trimmed) {
        return "업무";
    }
    if prev_other_question_within_30m {
        return "답변";
    }
    if char_len <= 5 || RULE_LAUGH_RE.is_match(trimmed) {
        return "잡담";
    }
    "기타"
}

pub fn category_name_to_id(name: &str) -> i8 {
    match name {
        "업무" => 1,
        "일정" => 2,
        "질문" => 3,
        "답변" => 4,
        "잡담" => 5,
        _ => 6,
    }
}
