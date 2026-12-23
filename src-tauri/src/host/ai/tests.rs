#![allow(non_snake_case)]
use super::{api::*, cli::*, config::*, fail::Fail, tidy::*, undo::*};
use crate::{
    core::suggest,
    host::store::{read, write, Store},
};
use serde_json::{json, Value as V};
use std::io::Read;
use std::time::Instant;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

#[test]
fn FR53_schedule_and_restart() {
    let day = "2026-12-18";
    let at = |t: &str| format!("{day}T{t}:00").parse::<chrono::NaiveDateTime>().unwrap();
    let cfg = json!({});
    assert_eq!(tidy_at(day, 240, &cfg), Some(at("08:00")));
    assert_eq!(tidy_at(day, 240, &json!({"tidyMinute":-1})), None);
    assert_eq!(tidy_at(day, 240, &json!({"tidyMinute":510})), Some(at("08:30")));
    assert_eq!(tidy_at(day, 240, &json!({"tidyMinute":60})), Some(at("01:00") + chrono::Duration::days(1)));
    let path = std::env::temp_dir().join(format!("desk-tidy-{}.json", ulid::Ulid::new()));
    assert!(reserve(&path, day, "2026-12-17", false).unwrap());
    assert!(!reserve(&path, day, "2026-12-17", false).unwrap());
    assert!(reserve(&path, day, "2026-12-17", true).unwrap());
    write(&path, &json!({"closed":true,"items":[]})).unwrap();
    assert!(!reserve(&path, day, "2026-12-17", true).unwrap());
    assert_eq!(read(&path).unwrap()["closed"], false);
    std::fs::remove_file(path).unwrap();
}

/// A tiny fake OpenAI-compatible server. `plan` maps "endpoint" → (status, body).
fn serve(plan: Vec<(&'static str, u16, String)>) -> (String, std::thread::JoinHandle<Vec<(String, V, Option<String>)>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
    let h = std::thread::spawn(move || {
        let mut seen = vec![];
        for (want, status, body) in plan {
            let (mut c, _) = l.accept().unwrap();
            let mut r = BufReader::new(c.try_clone().unwrap());
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            let path = line.split(' ').nth(1).unwrap().to_string();
            let (mut len, mut auth) = (0, None);
            loop {
                let mut h = String::new();
                r.read_line(&mut h).unwrap();
                if h == "\r\n" {
                    break;
                }
                let (k, v) = h.split_once(':').unwrap();
                match k.to_ascii_lowercase().as_str() {
                    "content-length" => len = v.trim().parse().unwrap(),
                    "authorization" => auth = Some(v.trim().to_string()),
                    _ => {}
                }
            }
            let mut b = vec![0; len];
            r.read_exact(&mut b).unwrap();
            assert!(path.ends_with(want), "{path} != {want}");
            if path.ends_with("/models") {
                assert!(line.starts_with("GET ") && b.is_empty());
            }
            seen.push((path, if b.is_empty() { V::Null } else { serde_json::from_slice(&b).unwrap() }, auth));
            write!(c, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
        seen
    });
    (base, h)
}
#[test]
fn FR52_model_lists() {
    let (base, seen) = serve(vec![("/v1/models", 200, json!({"data":[{"id":"org/model"},{"id":"org/model"},{"id":""},{"id":"b"}]}).to_string())]);
    assert_eq!(api_models(&format!("{base}/v1/"), Some("fake")).unwrap(), ["org/model","b"]);
    assert_eq!(seen.join().unwrap()[0].2.as_deref(), Some("Bearer fake"));
    let (base, seen) = serve(vec![("/v1/models", 401, String::new())]);
    assert!(matches!(api_models(&base,None), Err(Fail::Http(401))));
    assert!(seen.join().unwrap()[0].2.is_none());
    assert_eq!(cli_models("codex", r#"{"models":[{"slug":"a","visibility":"list"},{"slug":"b","visibility":"hide"}]}"#).unwrap(), ["a"]);
    let out = r#"{"type":"other"}
{"type":"control_response","response":{"request_id":"models","subtype":"success","response":{"models":[{"value":"sonnet"}]}}}"#;
    assert_eq!(cli_models("claude",out).unwrap(), ["sonnet"]);
    assert!(cli_models("claude","{}").is_err());
}

fn answer() -> String {
    json!({"suggestions":[{"action":"pin","ids":["m_1"],"reason":"번호","title":null,"start":null,"end":null}]}).to_string()
}

#[test]
fn FR51_responses_with_key_and_schema() {
    let out = json!({"output":[{"type":"message","content":[{"type":"output_text","text":answer()}]}]}).to_string();
    let (base, h) = serve(vec![("/v1/responses", 200, out)]);
    let v = api(&format!("{base}/v1/"), Some("dummy"), "qwen", &suggest::tidy_schema(), "프롬프트", 5000).unwrap();
    assert_eq!(v["suggestions"][0]["ids"][0], "m_1");
    let seen = h.join().unwrap();
    assert_eq!(seen[0].2.as_deref(), Some("Bearer dummy"));
    assert_eq!(seen[0].1["store"], false);
    assert_eq!(seen[0].1["input"], "프롬프트");
    assert_eq!(seen[0].1["text"]["format"]["type"], "json_schema");
}
#[test]
fn FR51_chat_fallback_without_key_and_400_retry() {
    let chat = json!({"choices":[{"message":{"content":format!("```json\n{}\n```", answer())}}]}).to_string();
    let (base, h) = serve(vec![
        ("/v1/responses", 405, "{}".into()),
        ("/v1/chat/completions", 400, "{}".into()),
        ("/v1/chat/completions", 200, chat),
    ]);
    let v = api(&base, None, "m", &suggest::tidy_schema(), "p", 5000).unwrap();
    assert!(v["suggestions"].is_array());
    let seen = h.join().unwrap();
    assert!(seen.iter().all(|s| s.2.is_none()));
    assert!(seen[1].1["response_format"].is_object() && seen[2].1["response_format"].is_null());
}
#[test]
fn FR51_errors_are_classified() {
    let (base, h) = serve(vec![("/v1/responses", 401, "{}".into())]);
    assert_eq!(api(&base, Some("bad"), "m", &json!({}), "p", 5000), Err(Fail::Http(401)));
    h.join().unwrap();
    let (base, h) = serve(vec![("/v1/responses", 200, "{\"output\":[]}".into())]);
    assert_eq!(api(&base, None, "m", &json!({}), "p", 5000), Err(Fail::Unreadable));
    h.join().unwrap();
    assert_eq!(api("http://127.0.0.1:1", None, "m", &json!({}), "p", 2000), Err(Fail::Net));
    assert_eq!(classify("Error: Not logged in · Please run /login"), Fail::Auth);
}
#[test]
fn FR57_destination_words() {
    let d = |u: &str| destination(&json!({"kind":"api","url":u}));
    assert!(d("http://10.1.2.3:8000/v1").contains("사내"));
    assert!(d("http://llm-gw/v1").contains("사내"));
    assert!(d("https://api.openai.com/v1").contains("확인"));
    assert!(destination(&json!({"kind":"off"})).contains("나가지 않아요"));
    assert_eq!(host_of("https://user@Host.Example:8443/x"), Some("host.example".into()));
}
#[test]
fn FR55_apply_and_undo_tidy() {
    let root = std::env::temp_dir().join(ulid::Ulid::new().to_string());
    write(&root.join(".deskboard/state.json"), &json!({"day":"2026-12-14"})).unwrap();
    let mut s = Store::open(root.clone()).unwrap();
    let a = s.create(json!({"x":0,"y":0}), "text", json!("번호 4120")).unwrap()["id"].as_str().unwrap().to_string();
    let b = s.create(json!({"x":0,"y":0}), "text", json!("")).unwrap()["id"].as_str().unwrap().to_string();
    s.save(&b, json!([{"type":"checkListItem","props":{"checked":true},"content":"끝"},{"type":"checkListItem","props":{"checked":false},"content":"남음"}]), "* [x] 끝\n* [ ] 남음", "").unwrap();
    let c = s.create(json!({"x":0,"y":0}), "text", json!("회의 1")).unwrap()["id"].as_str().unwrap().to_string();
    // `a` was written in the morning, so the "last hour" rule does not carry it.
    let p = s.path(s.item(&a).unwrap()).unwrap().with_extension("blocks.json");
    let mut doc = read(&p).unwrap();
    doc["edited"] = json!("2000-01-01T09:00:00+09:00");
    doc["created"] = doc["edited"].clone();
    doc["written"] = doc["edited"].clone();
    write(&p, &doc).unwrap();
    s.roll("2026-12-15", 0).unwrap();
    assert!(s.item(&a).is_err() && s.item(&b).is_ok());
    let snap = apply_tidy(&mut s, &json!({"action":"pin","ids":[a]}), "2026-12-14").unwrap();
    assert_eq!(s.item(&a).unwrap()["pinned"], true);
    undo(&mut s, snap).unwrap();
    assert!(s.item(&a).is_err());
    let snap = apply_tidy(&mut s, &json!({"action":"remove_checked","ids":[b]}), "2026-12-14").unwrap();
    assert_eq!(s.memo(s.item(&b).unwrap()).unwrap()["md"], "* [ ] 남음");
    undo(&mut s, snap).unwrap();
    assert_eq!(s.memo(s.item(&b).unwrap()).unwrap()["md"], "* [x] 끝\n* [ ] 남음");
    let snap = apply_tidy(&mut s, &json!({"action":"merge","ids":[c,a],"title":"합침"}), "2026-12-14").unwrap();
    assert_eq!(s.memo(s.item(&c).unwrap()).unwrap()["md"], "### 합침\n\n회의 1\n\n번호 4120\n");
    assert!(s.item(&a).is_err());
    undo(&mut s, snap).unwrap();
    assert_eq!(s.memo(s.item(&c).unwrap()).unwrap()["md"], "회의 1");
    let snap = apply_tidy(&mut s, &json!({"action":"to_timetable","ids":[c],"start":"09:00","end":"10:00","title":"회의"}), "2026-12-14").unwrap();
    assert_eq!(slots_of(&s)["blocks"][0]["memo"], c.as_str());
    undo(&mut s, snap).unwrap();
    assert_eq!(slots_of(&s)["blocks"], json!([]));
    // FR-71 묶음 제안: 어제 판에만 있던 메모도 가져와 한 묶음으로. 되돌리면 묶음도 가져온 메모도 사라진다.
    let snap = apply_tidy(&mut s, &json!({"action":"group","ids":[c,a],"title":"장비 구매"}), "2026-12-14").unwrap();
    let gid = s.item(&c).unwrap()["group"].clone();
    assert!(crate::core::layout::valid_group(gid.as_str().unwrap()));
    assert_eq!(s.item(&a).unwrap()["group"], gid);
    assert_eq!(s.board["groups"], json!([{"id":gid,"title":"장비 구매","color":"blue"}]));
    assert_eq!(s.memo(s.item(&c).unwrap()).unwrap()["md"], "회의 1", "내용은 그대로");
    undo(&mut s, snap).unwrap();
    assert!(s.item(&c).unwrap()["group"].is_null() && s.item(&a).is_err());
    assert_eq!(s.board["groups"], json!([]));
    s.patch(vec![json!({"id":b,"pinned":true})]).unwrap();
    for bad in [json!({"action":"remove_checked","ids":[b]}), json!({"action":"merge","ids":[c,b]})] {
        assert!(apply_tidy(&mut s,&bad,"2026-12-14").is_err());
    }
    let snap = apply_tidy(&mut s,&json!({"action":"merge","ids":[b,c]}),"2026-12-14").unwrap();
    assert_eq!(s.item(&b).unwrap()["pinned"],true);
    s.patch(vec![json!({"id":b,"locked":true})]).unwrap();
    undo(&mut s,snap).unwrap();
    assert_eq!(s.item(&b).unwrap()["lockedBy"],"user");
    std::fs::remove_dir_all(root).unwrap();
}

/// Explicit smoke test. Only request model metadata, never send a prompt.
#[test]
#[ignore]
fn real_model_lists() {
    for kind in ["codex", "claude"] {
        let ids = installed_models(kind).unwrap();
        println!("{kind}: {} models", ids.len());
        assert!(!ids.is_empty());
    }
}

/// Real CLI calls with fake memos. Costs account usage: run by hand only.
/// `cargo test real_cli -- --ignored --nocapture`
#[test]
#[ignore]
fn real_cli() {
    let work = std::env::temp_dir().join(ulid::Ulid::new().to_string());
    let sent = vec![
        suggest::Sent { reference: false, id: "m_test1".into(), text: "자주 거는 번호\n총무팀 4120".into(), checked: false },
        suggest::Sent { reference: false, id: "m_test2".into(), text: "오늘 할 일\n* [x] 견적서 보내기\n* [ ] 단가표 확인".into(), checked: true },
    ];
    for kind in ["codex", "claude"] {
        let t = Instant::now();
        let exe = exe(kind);
        let r = cli(kind, &model(&json!({"kind":kind})), &suggest::tidy_schema(), &suggest::tidy_prompt(&sent), &work);
        let valid = r.as_ref().map(|v| suggest::validate_tidy(v, &sent));
        println!("{kind} found={} ms={} ok={} valid={:?}", exe.is_some(), t.elapsed().as_millis(), r.is_ok(), valid.as_ref().map(|v| v.iter().map(|s| s["action"].clone()).collect::<Vec<_>>()).map_err(|e| format!("{e:?}")));
    }
    let _ = std::fs::remove_dir_all(work);
}
