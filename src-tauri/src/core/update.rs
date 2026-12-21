use sha2::{Digest, Sha256};

pub const FILE: &str = "DeskBoard-win-x64-setup.exe";

pub fn due(enabled: bool, last: Option<i64>, now: i64, hour: u32) -> bool {
    enabled
        && (8..18).contains(&hour)
        && last.is_none_or(|t| now < t || now.saturating_sub(t) >= 7200)
}

pub fn version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.split('.');
    let mut v = [0; 3];
    for n in &mut v {
        let part = parts.next()?;
        *n = part.parse().ok()?;
        if n.to_string() != part {
            return None;
        }
    }
    parts.next().is_none().then_some(v)
}

pub fn checksum(s: &str) -> Option<&str> {
    let mut words = s.split_whitespace();
    let hash = words.next()?;
    (hash.len() == 64
        && hash.bytes().all(|c| c.is_ascii_hexdigit())
        && words.next()? == FILE
        && words.next().is_none())
    .then_some(hash)
}

pub fn verified(bytes: &[u8], hash: &str) -> bool {
    format!("{:x}", Sha256::digest(bytes)).eq_ignore_ascii_case(hash)
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;

    #[test]
    fn Q31_auto_window_and_opt_out() {
        assert!(due(true, None, 100, 8));
        assert!(!due(false, None, 100, 8));
        assert!(!due(true, None, 100, 7));
        assert!(!due(true, None, 100, 18));
        assert!(!due(true, Some(100), 7299, 12));
        assert!(due(true, Some(100), 7300, 17));
        assert!(due(true, Some(200), 100, 12));
    }

    #[test]
    fn Q31_only_stable_newer_tags_and_matching_installer() {
        assert!(version("1.10.0") > version("1.9.9"));
        for invalid in [
            "1.2",
            "1.2.3.4",
            "1.2.3-rc",
            "01.2.3",
            "1.2.3/other",
            "+1.2.3",
        ] {
            assert!(version(invalid).is_none());
        }
        let digest = format!("{:x}", Sha256::digest(b"fixture"));
        assert_eq!(
            checksum(&format!("{digest}  {FILE}\r\n")),
            Some(digest.as_str())
        );
        assert!(checksum(&format!("{digest}  other.exe")).is_none());
        assert!(checksum(&format!("1234  {FILE}")).is_none());
        assert!(verified(b"fixture", &digest));
        assert!(!verified(b"changed", &digest));
    }
}
