//! AI를 부르다 실패한 까닭과 사용자에게 보일 말.
use crate::host::net;

#[derive(Debug, PartialEq)]
pub enum Fail {
    Http(u32),
    Net,
    Timeout,
    Missing,
    Auth,
    Model,
    Quota,
    Denied,
    Unreadable,
}

impl Fail {
    pub fn say(&self, kind: &str) -> String {
        let app = match kind {
            "codex" => "Codex 앱",
            "claude" => "Claude 앱",
            "gemini" => "Gemini CLI",
            _ => "서버",
        };
        match self {
            // Claude 데스크톱 앱의 로그인은 Claude Code(CLI)와 공유되지 않는다. Codex는 앱과 CLI가 같이 쓴다.
            Fail::Auth if kind == "claude" => "Claude Code에 한 번 따로 로그인해야 해요(데스크톱 앱 로그인과 별개예요)".into(),
            Fail::Http(401) | Fail::Auth => format!("{app}에 로그인이 필요하거나 키가 맞지 않아요"),
            Fail::Http(403) | Fail::Denied => format!("{app}에서 요청을 거절했어요. 회사 정책을 확인해 주세요"),
            Fail::Http(404) | Fail::Model => "모델 이름을 확인해 주세요".into(),
            Fail::Http(429) | Fail::Quota => "사용 한도를 넘었어요. 잠시 뒤 다시 시도해 주세요".into(),
            Fail::Http(n) => format!("서버에서 오류가 났어요 ({n})"),
            Fail::Net => "서버에 연결할 수 없어요. 주소와 네트워크를 확인해 주세요".into(),
            Fail::Timeout => "60초 안에 답이 오지 않았어요".into(),
            Fail::Missing => format!("{app} 설치 여부를 확인해 주세요"),
            Fail::Unreadable => "AI의 답을 읽을 수 없어요".into(),
        }
    }
}

impl From<net::Fail> for Fail {
    fn from(error: net::Fail) -> Self {
        match error {
            net::Fail::Net => Self::Net,
            net::Fail::Timeout => Self::Timeout,
            net::Fail::Unreadable => Self::Unreadable,
        }
    }
}
