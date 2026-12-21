//! #10 전체 찾기 결과 한 줄: Markdown 기호를 걷어낸 본문에서 찾은 자리 앞뒤만 보여 준다.
use regex::Regex;
use std::sync::LazyLock;

/// `text`의 글자 위치 `start..end`가 찾은 말이다. 찾지 못했으면 둘이 같다.
#[derive(Debug, PartialEq)]
pub struct Snippet {
    pub text: String,
    pub start: usize,
    pub end: usize,
}
const BEFORE: usize = 16;
const WIDTH: usize = 60;
static LEAD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:#{1,6}\s+|>\s?|(?:[-*+]|\d+[.)])\s+)*(?:\[[ xX]\]\s+)?").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!?\[([^\]]*)\]\(([^)]*)\)").unwrap());
static MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\*\*|__|~~|`").unwrap());

/// Markdown 한 메모를 한 줄 글로: 제목·목록·체크박스·인용 기호, 굵게·코드 표시, 링크 주소를 걷는다.
pub fn plain(md: &str) -> String {
    md.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("```"))
        .map(|l| {
            let l = LEAD.replace(l, "");
            let l = LINK.replace_all(&l, "$1");
            MARK.replace_all(&l, "").trim().to_string()
        })
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Q59: 링크 주소만 모은다. 찾기 색인에 보이는 글과 따로 넣어 주소로도 찾게 한다.
pub fn links(md: &str) -> String {
    LINK.captures_iter(md).map(|c| c[2].trim().to_string()).filter(|u| !u.is_empty()).collect::<Vec<_>>().join(" ")
}

/// 이미 한 줄 글로 만든 메모에서 찾은 말 앞뒤를 자른다.
pub fn window(text: &str, q: &str) -> Snippet {
    let text: Vec<char> = text.chars().collect();
    let low = |c: &char| c.to_lowercase().next().unwrap_or(*c);
    let needle: Vec<char> = q.trim().chars().map(|c| low(&c)).collect();
    let hay: Vec<char> = text.iter().map(low).collect();
    let found = (!needle.is_empty() && needle.len() <= hay.len())
        .then(|| (0..=hay.len() - needle.len()).find(|&i| hay[i..i + needle.len()] == needle[..]))
        .flatten();
    let (ms, me) = found.map_or((0, 0), |i| (i, i + needle.len()));
    let from = if me - ms >= WIDTH { ms } else { ms.saturating_sub(BEFORE) };
    let to = text.len().min((from + WIDTH).max(me));
    let lead = usize::from(from > 0);
    let mut out = String::new();
    if from > 0 {
        out.push('…')
    }
    out.extend(&text[from..to]);
    if to < text.len() {
        out.push('…')
    }
    Snippet { text: out, start: ms - from + lead, end: me - from + lead }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    fn snippet(md: &str, q: &str) -> Snippet {
        window(&plain(md), q)
    }
    fn mark(s: &Snippet) -> String {
        let c: Vec<char> = s.text.chars().collect();
        c[s.start..s.end].iter().collect()
    }
    #[test]
    fn FR13_snippet_shows_match_near_end() {
        let md = format!("## 회의 자료 정리\n\n{}\n\n마지막 줄 파인애플납기 확인", "앞부분 내용 ".repeat(40));
        let s = snippet(&md, "파인애플납기");
        assert!(s.text.starts_with('…'), "{}", s.text);
        assert_eq!(mark(&s), "파인애플납기");
        assert!(s.text.chars().count() <= 64, "{}", s.text);
    }
    #[test]
    fn FR13_snippet_strips_markdown() {
        let s = snippet("## 오늘 할 일\n\n* [ ] 견적서 보내기\n* [x] **단가표** 확인\n> 인용 `코드`\n[회의록](https://example.com/a)", "단가");
        assert!(!s.text.contains('#') && !s.text.contains("[ ]") && !s.text.contains("[x]") && !s.text.contains("**"), "{}", s.text);
        assert!(!s.text.contains("https") && !s.text.contains('`') && !s.text.contains('>'), "{}", s.text);
        assert!(s.text.contains("견적서 보내기 · 단가표 확인"), "{}", s.text);
        assert_eq!(
            plain("## 오늘 할 일\n\n* [ ] 견적서 보내기\n* [x] **단가표** 확인\n> 인용 `코드`\n[회의록](https://example.com/a)"),
            "오늘 할 일 · 견적서 보내기 · 단가표 확인 · 인용 코드 · 회의록"
        );
        assert_eq!(mark(&s), "단가");
        let s = snippet("[회의록](https://example.com/a) 링크", "회의록");
        assert_eq!(mark(&s), "회의록");
        assert!(s.text.starts_with("회의록 링크"), "{}", s.text);
    }
    #[test]
    fn FR13_snippet_case_and_long_query() {
        let s = snippet("Weekly Report draft", "report");
        assert_eq!(mark(&s), "Report");
        let long = "아주 긴 검색어를 그대로 넣어서 찾는 경우에도 잘리지 않아야 한다";
        let s = snippet(&format!("{}{long} 끝", "가".repeat(100)), long);
        assert_eq!(mark(&s), long);
    }
    #[test]
    fn FR13_snippet_without_match_in_text() {
        // 찾은 말이 링크 주소에만 있으면 앞부분을 보여 주고 표시는 없다.
        let s = snippet("[자료](https://example.com/report) 정리", "example");
        assert_eq!(s.start, s.end);
        assert!(s.text.starts_with("자료 정리"), "{}", s.text);
    }
}
