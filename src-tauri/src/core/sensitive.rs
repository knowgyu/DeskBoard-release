//! FR-64. 원문은 검사하는 동안만 빌리고 확인 상태에는 지문만 남긴다.
use regex::Regex;
use serde_json::{json, Value as V};
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

static RULES: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    [
    ("token",r"\b((?:sk-|gh[pousr]_|github_pat_|glpat-|xox[baprs]-)[A-Za-z0-9_-]{8,}|(?:AKIA|ASIA)[A-Z0-9]{16})"),
    // 형식이 알려진 개발 토큰. 접두사가 흔한 말(hf_hub_download)과 겹치지 않게 길이와 글자 종류를 맞춘다.
    ("token",r"\b(hf_[A-Za-z0-9]{30,}|npm_[A-Za-z0-9]{36}|pypi-[A-Za-z0-9_-]{50,}|AIza[0-9A-Za-z_-]{35}|(?:sk|rk)_(?:live|test)_[A-Za-z0-9]{16,}|dop_v1_[a-f0-9]{64})"),
    // 이름에 token·secret·key·password가 든 설정값(HF_TOKEN=…, CLIENT_SECRET: …). 값은 아래 real()로 거른다.
    ("named",r#"(?i)\b[A-Za-z0-9_.-]*(?:token|secret|passw(?:or)?d|api[_-]?key|access[_-]?key|private[_-]?key|auth[_-]?key|credential)[A-Za-z0-9_.-]*["']?[ \t]*[:=][ \t]*("[^"\n]+"|'[^'\n]+'|[^\s,;"']+)"#),
    ("flag",r#"(?i)(?:^|\s)--(?:token|password|passwd|secret|api-?key|access-token|auth-token)(?:=|[ \t]+)("[^"\n]+"|'[^'\n]+'|[^\s"']+)"#),
    // 주소 속 사용자:비밀번호@ (git, DB 연결)
    ("url",r"\b[a-zA-Z][a-zA-Z0-9+.-]*://[^\s:/@]+:([^\s@/]+)@"),
    ("auth",r#"(?i)\bauthorization["']?[ \t]*:[ \t]*(?:basic|token)[ \t]+([A-Za-z0-9._~+/=-]{8,})"#),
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

fn digest(salt: &[u8], kind: &str, part: &str) -> String {
    let d = Sha256::new()
        .chain_update(salt)
        .chain_update(kind.as_bytes())
        .chain_update(part.as_bytes())
        .finalize();
    format!("{d:x}")[..16].to_owned()
}

/// 자리표시자(`$TOKEN`, `${…}`, `<your-key>`, `****`)와 숫자 설정값(`max_tokens=4096`)은 비밀이 아니다.
fn real(kind: &str, raw: &str) -> bool {
    if !matches!(kind, "named" | "flag" | "url" | "password") {
        return true;
    }
    let v = raw.trim_matches(|c| c == '"' || c == '\'');
    if v.starts_with(['$', '%', '<', '{', '[']) || v.contains("${") || v.contains("{{") {
        return false;
    }
    if v.chars().all(|c| matches!(c, '*' | 'x' | 'X' | '•' | '.' | '…')) {
        return false;
    }
    match kind {
        "named" | "flag" => {
            v.chars().count() >= 8
                && !v.chars().all(|c| c.is_ascii_digit())
                && !matches!(v.to_ascii_lowercase().as_str(), "true" | "false" | "none" | "null")
        }
        _ => !v.is_empty(),
    }
}

#[cfg(test)]
pub fn fingerprints(text: &str, salt: &[u8]) -> Vec<String> {
    fingerprints_with(text, salt, &[])
}

/// `words`: 설정의 "이 글자가 들어간 메모는 AI에 보내지 않기"(대소문자 무시).
pub fn fingerprints_with(text: &str, salt: &[u8], words: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for (kind, rule) in RULES.iter() {
        for captures in rule.captures_iter(text) {
            let raw = &captures[1];
            let normalized;
            if !real(kind, raw) {
                continue;
            }
            let part = if matches!(*kind, "card" | "resident" | "account") {
                normalized = raw.replace([' ', '-'], "");
                if *kind == "card" && !luhn(&normalized) {
                    continue;
                }
                normalized.as_str()
            } else {
                raw
            };
            found.push(digest(salt, kind, part));
        }
    }
    let lower = text.to_lowercase();
    for word in words {
        let w = word.trim().to_lowercase();
        if !w.is_empty() && lower.contains(&w) {
            found.push(digest(salt, "word", &w));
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
    fn FR64_detect_dev_tokens_env_flags_and_urls() {
        let samples = [
            "hf_AbCdEfGhIjKlMnOpQrStUvWxYz01234567",
            "AIzaSyA1234567890abcdefghijklmnopqrstuv",
            "npm_abcdefghijklmnopqrstuvwxyz0123456789",
            "pypi-AgEIcHlwaS5vcmcCJGFiY2RlZmdoLWlqa2wtbW5vcC1xcnN0LXV2d3h5ejAxMjM0",
            "sk_live_abcdefghijklmnop1234",
            "export HF_TOKEN=abcd1234efgh",
            "GITHUB_TOKEN: ghx9abcdefgh12",
            "CLIENT_SECRET=s3cr3tvalue99",
            "docker run -e WANDB_API_KEY=abcdef0123456789 img",
            "x-api-key: abcdef123456",
            "huggingface-cli login --token abcdefgh1234",
            "curl --password 'pa ss word'",
            "git clone https://kim:Passw0rd@git.example.com/repo.git",
            "postgres://app:Sup3rS3cret@db:5432/main",
            "Authorization: Basic dXNlcjpwYXNzd29yZA==",
            "Server=db;User Id=sa;Password=Pa55word;",
        ];
        for (i, sample) in samples.iter().enumerate() {
            assert!(!fingerprints(sample, b"test").is_empty(), "sample {i}: {sample}");
        }
    }
    #[test]
    fn FR64_skip_code_config_and_placeholders() {
        for text in [
            "from huggingface_hub import hf_hub_download",
            "HF_HUB_ENABLE_HF_TRANSFER=1",
            "max_tokens=4096",
            "max_new_tokens: 512",
            "export HF_TOKEN=$HF_TOKEN",
            "password: ${DB_PASSWORD}",
            "API_KEY=<your-api-key>",
            "GITHUB_TOKEN=********",
            "--token \"$TOKEN\"",
            "token_type: bearer",
            "https://github.com/org/repo",
            "git@github.com:org/repo.git",
            "use_auth_token=True",
            "secret: true",
        ] {
            assert!(fingerprints(text, b"test").is_empty(), "{text}");
        }
    }
    #[test]
    fn FR64_user_words() {
        let text = "서버 corp-vault-01 접속";
        assert!(fingerprints(text, b"t").is_empty());
        let a = fingerprints_with(text, b"t", &["CORP-VAULT".into(), " ".into()]);
        assert_eq!(a.len(), 1);
        assert!(fingerprints_with("다른 서버", b"t", &["CORP-VAULT".into()]).is_empty());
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
