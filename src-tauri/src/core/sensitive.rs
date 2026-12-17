//! FR-64. 원문은 검사하는 동안만 빌리고 확인 상태에는 지문만 남긴다.
use regex::Regex;
use serde_json::{json, Value as V};
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

static RULES: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    [
    ("token",r"\b((?:sk-|gh[pousr]_|github_pat_|glpat-|xox[baprs]-)[A-Za-z0-9_-]{8,}|(?:AKIA|ASIA)[A-Z0-9]{16})"),
    ("jwt",r"\b(eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+)"),
    ("bearer",r"(?i)\bbearer[ \t]+([A-Za-z0-9._~+/=-]+)"),
    ("pem",r"(?s)(-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|\z))"),
    ("password",r#"(?i)(?:비밀번호|비번|\b(?:password|passwd|pwd|api[_ -]?key|access[_ -]?token))["']?\s*[:=]\s*("[^"\n]+"|'[^'\n]+'|[^\s,;]+)"#),
    ("resident",r"\b([0-9]{2}(?:0[1-9]|1[012])(?:0[1-9]|[12][0-9]|3[01])[- ]?[1-8][0-9]{6})\b"),
    // 카드: 15~16자리, 카드 회사 첫 자리(3·4·5·6·9)와 Luhn이 모두 맞을 때만. 주문·송장 번호 오탐을 줄인다.
    ("card",r"\b([3-69](?:[ -]?[0-9]){14,15})\b"),
    // 계좌: 숫자 모양만으로는 사업자등록번호·관리번호와 구별할 수 없어 계좌·은행 이름이 앞에 있을 때만.
    ("account",r"(?:계좌(?:번호)?|은행|뱅크|국민|신한|우리|하나|농협|기업|수협|새마을|우체국|신협|씨티|SC제일|IBK|KB|NH)[^\n0-9]{0,8}([0-9](?:[ -]?[0-9]){9,13})\b"),
].into_iter().map(|(k,r)|(k,Regex::new(r).unwrap())).collect()
});

fn luhn(value: &str) -> bool {
    value
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, b)| {
            let n = (b - b'0') as usize;
            if i % 2 == 0 {
                n
            } else if n > 4 {
                2 * n - 9
            } else {
                2 * n
            }
        })
        .sum::<usize>()
        .is_multiple_of(10)
}

pub fn fingerprints(text: &str, salt: &[u8]) -> Vec<String> {
    let mut found = Vec::new();
    for (kind, rule) in RULES.iter() {
        for captures in rule.captures_iter(text) {
            let raw = &captures[1];
            let normalized;
            let part = if matches!(*kind, "card" | "resident" | "account") {
                normalized = raw.replace([' ', '-'], "");
                if *kind == "card" && !luhn(&normalized) {
                    continue;
                }
                normalized.as_str()
            } else {
                raw
            };
            let digest = Sha256::new()
                .chain_update(salt)
                .chain_update(kind.as_bytes())
                .chain_update(part.as_bytes())
                .finalize();
            found.push(format!("{digest:x}")[..16].to_owned());
        }
    }
    found.sort_unstable();
    found.dedup();
    found
}

pub fn protect(m: &mut V, parts: &[String]) {
    if m["locked"] == true {
        if m["lockedBy"] != "auto" {
            m["lockedBy"] = json!("user");
        }
        return;
    }
    let allowed = m["sensitiveOk"].as_array();
    if parts
        .iter()
        .any(|p| !allowed.is_some_and(|a| a.iter().any(|v| v == p)))
    {
        m["locked"] = json!(true);
        m["lockedBy"] = json!("auto");
    }
}

pub fn release(m: &mut V, parts: &[String]) {
    m["sensitiveOk"] = json!(parts);
    m["locked"] = json!(false);
    m.as_object_mut().unwrap().remove("lockedBy");
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    #[test]
    fn FR64_detect_secrets_and_identifiers() {
        let samples = [
            "sk-test1234567890",
            "ghp_FAKEabcdefghijk",
            "AKIA0000000000000000",
            "eyJhbGciOiJub25lIn0.eyJzdWIiOiJ4In0.fakesignature",
            "Bearer dummy12345",
            "-----BEGIN RSA PRIVATE KEY-----\ndummy\n-----END RSA PRIVATE KEY-----",
            "비밀번호: 가짜문자",
            "password = 'test word'",
            "api_key=fakeVALUE",
            "901201-1234567",
            "4111 1111 1111 1111",
            "신한 110-123-456789",
            "국민은행 123456-01-234567",
            "378282246310005",
            "계좌번호 123456789012",
        ];
        for (i, sample) in samples.iter().enumerate() {
            assert!(!fingerprints(sample, b"test").is_empty(), "sample {i}");
        }
    }
    #[test]
    fn FR64_skip_ordinary_text() {
        for text in [
            "회의는 12월 17일",
            "010-1234-5678",
            "02-123-4567",
            "2026-12-17",
            "1,230,000원",
            "비밀번호 변경 안내",
            "4111 1111 1111 1112",
            "사업자등록번호 123-45-67890",
            "주문번호 2026-1217-00123",
            "송장 2026121700012340",
            "1234567812345670",
            "관리번호 110-123-456789",
        ] {
            assert!(fingerprints(text, b"test").is_empty());
        }
    }
    #[test]
    fn FR64_confirm_piece_only() {
        let a = fingerprints("4111-1111-1111-1111", b"first");
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].len(), 16);
        assert_eq!(a, fingerprints("내용 수정 4111111111111111", b"first"));
        assert_ne!(a, fingerprints("4111111111111111", b"second"));
        let mut m = serde_json::json!({});
        protect(&mut m, &a);
        assert_eq!(m["lockedBy"], "auto");
        protect(&mut m, &[]);
        assert_eq!(m["locked"], true);
        release(&mut m, &a);
        protect(&mut m, &a);
        assert_eq!(m["locked"], false);
        protect(&mut m, &fingerprints("password: fakevalue", b"first"));
        assert_eq!(m["lockedBy"], "auto");
        let mut old = serde_json::json!({"locked":true});
        protect(&mut old, &a);
        assert_eq!(old["lockedBy"], "user");
    }
}
