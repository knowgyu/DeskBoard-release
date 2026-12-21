use crate::core::{layout::*, sensitive, todos};
use chrono::Local;
use serde_json::{json, Value as V};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use ulid::Ulid;

pub type Result<T> = std::result::Result<T, String>;
pub const ERR: &str = "저장할 수 없어요";
pub const EDIT_LOCK: &str = "편집 잠금을 먼저 풀어 주세요";
pub fn editable(m: &V) -> Result<()> {
    if m["editLock"] == true { Err(EDIT_LOCK.into()) } else { Ok(()) }
}
pub fn read(path: impl AsRef<Path>) -> Result<V> {
    serde_json::from_slice(&fs::read(path).map_err(|_| "파일을 읽을 수 없어요")?)
        .map_err(|_| "파일 형식을 확인해 주세요".into())
}
pub fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().ok_or(ERR)?;
    fs::create_dir_all(dir).map_err(|_| ERR)?;
    let tmp = dir.join(format!("{}.tmp", Ulid::new()));
    let mut f = fs::File::create_new(&tmp).map_err(|_| ERR)?;
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .map_err(|_| ERR)?;
    drop(f);
    fs::rename(&tmp, path).map_err(|_| ERR.into())
}
pub fn write(path: &Path, v: &V) -> Result<()> {
    atomic(path, v.to_string().as_bytes())
}
pub(super) fn hash(md: &str) -> String {
    hash_bytes(md.as_bytes())
}
pub(super) fn hash_bytes(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}
/// Bytes a new memo is made from.
pub(super) enum Attach {
    Image(Vec<u8>),
    /// Preview PNG, PowerPoint clipboard package and its slide count (FR-73).
    Slide(Vec<u8>, Vec<u8>, usize),
}
pub struct Store {
    pub root: PathBuf,
    pub day: String,
    pub board: V,
}
impl Store {
    pub fn file_path(&self, id: &str) -> Result<PathBuf> {
        let path = PathBuf::from(self.item(id)?["file"]["path"].as_str().ok_or(ERR)?);
        if !path.is_absolute() || !path.is_file() {
            return Err("파일을 찾을 수 없음".into());
        }
        Ok(path)
    }
    pub fn open_file(&self, id: &str) -> Result<()> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let path = self.file_path(id).or_else(|_| -> Result<PathBuf> {
            let path = PathBuf::from(self.item(id)?["file"]["path"].as_str().ok_or(ERR)?);
            let dir = path
                .parent()
                .filter(|p| p.is_absolute() && p.is_dir())
                .ok_or(ERR)?;
            Ok(dir.to_owned())
        })?;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let success = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                std::ptr::null(),
                wide.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        } as isize;
        if success <= 32 {
            return Err("파일을 찾을 수 없음".into());
        }
        Ok(())
    }
    pub fn save_image(&self, id: &str, bytes: &[u8]) -> Result<String> {
        let m = self.item(id)?;
        let home = m["home"].as_str().filter(|s| valid_day(s)).ok_or(ERR)?;
        self.copy_image(home, id, bytes)
    }
    fn copy_image(&self, home: &str, id: &str, bytes: &[u8]) -> Result<String> {
        let ext = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "png"
        } else if bytes.starts_with(b"\xff\xd8\xff") {
            "jpg"
        } else if bytes.starts_with(b"GIF8") {
            "gif"
        } else if bytes.starts_with(b"BM") {
            "bmp"
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            "webp"
        } else {
            return Err("이미지 파일을 확인해 주세요".into());
        };
        let dir = self.dir(home).join("images");
        for n in 1..=u32::MAX {
            let name = format!("{id}-{n}.{ext}");
            let path = dir.join(&name);
            if !path.exists() {
                atomic(&path, bytes)?;
                return Ok(format!("../images/{name}"));
            }
        }
        Err(ERR.into())
    }
    pub fn image(&self, id: &str, url: &str) -> Result<Vec<u8>> {
        let m = self.item(id)?;
        self.image_of(m, id, url)
    }
    /// The image file's bytes. The page makes a blob: URL; no base64 data URL on the way out.
    pub fn image_of(&self, m: &V, id: &str, url: &str) -> Result<Vec<u8>> {
        let name = url
            .strip_prefix("../images/")
            .filter(|n| {
                n.starts_with(&format!("{id}-"))
                    && n.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
            })
            .ok_or(ERR)?;
        if !matches!(name.rsplit('.').next(), Some("jpg" | "png" | "gif" | "bmp" | "webp")) {
            return Err(ERR.into());
        }
        let home = m["home"].as_str().filter(|s| valid_day(s)).ok_or(ERR)?;
        fs::read(self.dir(home).join("images").join(name)).map_err(|_| ERR.into())
    }
    pub fn open(root: PathBuf) -> Result<Self> {
        if let Ok(entries) = fs::read_dir(root.join("trash")) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path
                    .file_stem()
                    .and_then(|v| v.to_str())
                    .is_some_and(valid_id)
                {
                    continue;
                }
                if let Ok(v) = read(&path) {
                    if v["deleted"]
                        .as_str()
                        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                        .is_some_and(|t| Local::now().signed_duration_since(t).num_days() >= 30)
                    {
                        let _ = fs::remove_file(path);
                    }
                }
            }
        }
        let state = root.join(".deskboard/state.json");
        let day = if state.exists() {
            read(&state)?["day"].as_str().ok_or(ERR)?.to_owned()
        } else {
            let d = (Local::now() - chrono::Duration::hours(4))
                .date_naive()
                .to_string();
            write(&state, &json!({"day":d}))?;
            d
        };
        if !valid_day(&day) {
            return Err(ERR.into());
        }
        let path = root.join("days").join(&day).join("board.json");
        let mut board = if path.exists() {
            read(path)?
        } else {
            json!({"v":1,"day":day,"view":{"x":0,"y":0,"zoom":1},"memos":[]})
        };
        for m in board["memos"].as_array_mut().ok_or(ERR)? {
            if m["locked"] == true && m["lockedBy"] != "auto" {
                m["lockedBy"] = json!("user");
            }
        }
        let s = Self { root, day, board };
        if !s.board["memos"].is_array() {
            return Err(ERR.into());
        }
        s.commit()?;
        let _ = s.scan_todos();
        Ok(s)
    }
    pub fn dir(&self, day: &str) -> PathBuf {
        self.root.join("days").join(day)
    }
    pub fn commit(&self) -> Result<()> {
        write(&self.dir(&self.day).join("board.json"), &self.board)
    }
    pub fn items(&self) -> &Vec<V> {
        self.board["memos"].as_array().expect("memos")
    }
    pub fn item(&self, id: &str) -> Result<&V> {
        self.items()
            .iter()
            .find(|m| m["id"] == id)
            .ok_or(ERR.into())
    }
    pub(super) fn path(&self, m: &V) -> Result<PathBuf> {
        let id = m["id"].as_str().filter(|s| valid_id(s)).ok_or(ERR)?;
        let home = m["home"].as_str().filter(|s| valid_day(s)).ok_or(ERR)?;
        Ok(self.dir(home).join("memos").join(id))
    }
    pub fn memo(&self, m: &V) -> Result<V> {
        let p = self.path(m)?;
        let pending = p.with_extension("pending");
        if pending.exists() {
            let j = read(&pending)?;
            atomic(
                &p.with_extension("md"),
                j["md"].as_str().ok_or(ERR)?.as_bytes(),
            )?;
            write(&p.with_extension("blocks.json"), &j["doc"])?;
            fs::remove_file(pending).map_err(|_| ERR)?;
        }
        let mut doc = read(p.with_extension("blocks.json"))?;
        let md = fs::read_to_string(p.with_extension("md")).map_err(|_| ERR)?;
        doc["md_changed"] = json!(hash(&md) != doc["mdHash"]);
        doc["md"] = json!(md);
        doc.as_object_mut()
            .ok_or(ERR)?
            .extend(m.as_object().ok_or(ERR)?.clone());
        if doc["locked"] == true && doc["lockedBy"] != "auto" {
            doc["lockedBy"] = json!("user");
        }
        Ok(doc)
    }
    pub fn load(&self, day: Option<String>) -> Result<V> {
        let day = day.unwrap_or(self.day.clone());
        if !valid_day(&day) {
            return Err(ERR.into());
        }
        let mut b = if day == self.day {
            self.board.clone()
        } else {
            read(self.dir(&day).join("board.json"))?
        };
        if b["memos"].as_array().ok_or(ERR)?.len() <= 200 {
            for m in b["memos"].as_array_mut().ok_or(ERR)? {
                *m = self.memo(m)?
            }
        }
        b["today"] = json!(self.day);
        Ok(b)
    }
    pub fn create(&mut self, at: V, kind: &str, payload: V) -> Result<V> {
        self.create_from(at, kind, payload, None)
    }
    pub fn create_from(&mut self, at: V, kind: &str, payload: V, source: Option<&str>) -> Result<V> {
        self.insert(at, kind, payload, source, None)
    }
    /// A pasted image, as raw bytes: no JSON number array on the way in.
    pub fn create_image(&mut self, at: V, bytes: Vec<u8>) -> Result<V> {
        self.insert(at, "image", V::Null, None, Some(Attach::Image(bytes)))
    }
    pub(super) fn insert(&mut self, at: V, kind: &str, payload: V, source: Option<&str>, attach: Option<Attach>) -> Result<V> {
        let id = format!("m_{}", Ulid::new());
        let mut m = json!({"id":id,"home":self.day,"x":at["x"].as_f64().ok_or(ERR)?,"y":at["y"].as_f64().ok_or(ERR)?,"w":240,"h":null,"z":self.items().iter().filter_map(|m| m["z"].as_f64()).fold(0.0, f64::max) as i64 + 1,"color":"white","pinned":false,"locked":false,"carried":false,"kind":kind,"torn":null,"alarm":null});
        if let Some(source) = source {
            let original = self.item(source)?;
            if original["locked"] == true {
                m["locked"] = json!(true);
                m["lockedBy"] = if original["lockedBy"] == "auto" { json!("auto") } else { json!("user") };
            }
        }
        let mut text = payload.as_str().unwrap_or("").to_owned();
        let mut data = None;
        if let Some(Attach::Image(bytes)) = attach {
            data = Some(bytes);
        } else if let Some(Attach::Slide(png, package, count)) = attach {
            // Next to the preview: images are left out of daily backups and kept on restore (FR-62).
            let path = self.dir(&self.day).join("images").join(format!("{id}.pptclip"));
            atomic(&path, &package)?;
            m["slide"] = json!(hash_bytes(&package));
            m["slides"] = json!(count);
            m["w"] = json!(360);
            data = Some(png);
        } else if kind == "file" {
            let path = PathBuf::from(&text);
            let meta = path.metadata().map_err(|_| "파일을 찾을 수 없음")?;
            if !path.is_absolute() || !meta.is_file() {
                return Err("파일을 찾을 수 없음".into());
            }
            let ext = path
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            if matches!(
                ext.as_str(),
                "jpg" | "png" | "jpeg" | "gif" | "bmp" | "webp"
            ) {
                data = Some(fs::read(path).map_err(|_| ERR)?);
            } else {
                m["file"] = json!({"path":path,"size":meta.len(),"name":path.file_name().ok_or(ERR)?.to_string_lossy()});
                text = m["file"]["name"].as_str().unwrap().into()
            }
        } else if kind == "text" && !text.is_empty() {
            // FR-54: pasted text can get a split suggestion.
            m["pasted"] = json!(true)
        } else if kind == "link" {
            m["url"] = json!(text)
        } else if kind != "text" {
            return Err(ERR.into());
        }
        let bid = Ulid::new().to_string();
        let blocks = if let Some(bytes) = data {
            let url = self.copy_image(&self.day, &id, &bytes)?;
            m["kind"] = json!("image");
            text = format!("![이미지]({url})");
            json!([{"id":bid,"type":"image","props":{"url":url}}])
        } else {
            json!([{"id":bid,"type":"paragraph","content":text}])
        };
        sensitive::protect(&mut m, &self.parts(&text)?);
        self.save_doc(&m, blocks, &text, None)?;
        self.board["memos"]
            .as_array_mut()
            .ok_or(ERR)?
            .push(m.clone());
        self.commit()?;
        super::index::maintain(self, Some(&id));
        self.memo(&m)
    }
    fn save_doc(&self, m: &V, blocks: V, md: &str, previous: Option<&V>) -> Result<()> {
        let p = self.path(m)?;
        let now = json!(Local::now().to_rfc3339());
        // FR-21: 체크박스만 바꾼 저장은 "글을 쓴 시각"(written)을 그대로 둔다.
        let unchecked = |s: &str| s.replace("[x]", "[ ]").replace("[X]", "[ ]");
        let written = match previous {
            Some(p) if p["md"].as_str().map(unchecked) == Some(unchecked(md)) => {
                [&p["written"], &p["edited"]].into_iter().find(|v| v.is_string()).unwrap_or(&now).clone()
            }
            _ => now.clone(),
        };
        let doc = json!({"v":1,"id":m["id"],"created":previous.map(|v| &v["created"]).unwrap_or(&now),"edited":now,"written":written,"mdHash":hash(md),"blocks":blocks});
        let journal = p.with_extension("pending");
        write(&journal, &json!({"doc":doc,"md":md}))?;
        atomic(&p.with_extension("md"), md.as_bytes())?;
        write(&p.with_extension("blocks.json"), &doc)?;
        fs::remove_file(journal).map_err(|_| ERR)?;
        self.track(m, &doc["blocks"]);
        Ok(())
    }
    // ---------- FR-71·FR-72: 할 일 기록 ----------
    pub(super) fn todos_path(&self) -> PathBuf {
        self.root.join(".deskboard/todos.json")
    }
    pub fn todos(&self) -> V {
        read(self.todos_path()).ok().filter(|v| v["todos"].is_object()).unwrap_or_else(todos::empty)
    }
    fn track(&self, m: &V, blocks: &V) {
        let Some(id) = m["id"].as_str() else { return };
        if m["home"].as_str().is_some_and(|h| h > self.day.as_str()) {
            return;
        }
        let mut t = self.todos();
        if todos::observe(&mut t, id, &self.day, &self.day, &todos::items(blocks)) {
            let _ = write(&self.todos_path(), &t);
        }
    }
    /// 오늘 판의 남은 할 일 블록 id.
    pub fn open_todos(&self) -> Vec<(String, String, bool)> {
        let mut out = vec![];
        for m in self.items() {
            let Ok(doc) = self.memo(m) else { continue };
            for it in todos::items(&doc["blocks"]).into_iter().filter(|i| !i.checked) {
                out.push((it.id, m["id"].as_str().unwrap_or("").to_owned(), m["editLock"] == true));
            }
        }
        out
    }
    /// 시작할 때와 하루 넘길 때 오늘 판의 할 일을 훑는다. 기록이 처음이면 메모를 처음 쓴 날부터 센다.
    pub fn scan_todos(&self) -> Result<()> {
        let fresh = !self.todos_path().exists();
        let mut t = self.todos();
        let mut open = vec![];
        for m in self.items() {
            let Ok(doc) = self.memo(m) else { continue };
            let found = todos::items(&doc["blocks"]);
            let first = if fresh { m["home"].as_str().filter(|h| valid_day(h)).unwrap_or(&self.day) } else { &self.day };
            todos::observe(&mut t, m["id"].as_str().unwrap_or(""), first, &self.day, &found);
            open.extend(found.into_iter().filter(|i| !i.checked).map(|i| i.id));
        }
        todos::prune(&mut t, &self.day, &open);
        write(&self.todos_path(), &t)
    }
    /// AI로 가는 짧은 글(주간 요약 줄, 질문) 검사. 사용자 규칙 포함.
    pub fn secret(&self, text: &str, salt: &[u8]) -> bool {
        !sensitive::fingerprints_with(text, salt, &super::settings::words(&self.root)).is_empty()
    }
    fn parts(&self, md: &str) -> Result<Vec<String>> {
        let file = self.root.join(".deskboard/sensitive.salt");
        let salt = match fs::read(&file) {
            Ok(bytes) if bytes.len() == 32 => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut bytes = vec![0; 32];
                getrandom::fill(&mut bytes).map_err(|_| ERR)?;
                atomic(&file, &bytes)?;
                bytes
            }
            _ => return Err(ERR.into()),
        };
        Ok(sensitive::fingerprints_with(md, &salt, &super::settings::words(&self.root)))
    }

    // 제외를 먼저 저장한다. 문서 저장이 중단되어도 새 본문이 무방비로 남지 않는다.
    fn protect_current(&mut self, id: &str, md: &str) -> Result<()> {
        let mut m = self.item(id)?.clone();
        sensitive::protect(&mut m, &self.parts(md)?);
        if self.item(id)? != &m {
            self.set_protection(id, m)?;
        }
        Ok(())
    }

    fn set_protection(&mut self, id: &str, m: V) -> Result<()> {
        let mut board = self.board.clone();
        let item = board["memos"].as_array_mut().ok_or(ERR)?.iter_mut()
            .find(|x| x["id"] == id).ok_or(ERR)?;
        *item = m;
        write(&self.dir(&self.day).join("board.json"), &board)?;
        self.board = board;
        Ok(())
    }

    pub fn release_sensitive(&mut self, id: &str) -> Result<V> {
        let mut m = self.item(id)?.clone();
        let doc = self.memo(&m)?;
        if m["locked"] != true || doc["md_changed"] == true {
            return Err("메모를 다시 연 뒤 확인해 주세요".into());
        }
        let parts = self.parts(doc["md"].as_str().ok_or(ERR)?)?;
        sensitive::release(&mut m, &parts);
        self.set_protection(id, m)?;
        self.memo(self.item(id)?)
    }

    // 이월된 메모는 오늘 판의 최신 보호 상태를 따른다. 같은 본문을 검사하고 전송한다.
    pub fn for_ai(&mut self, source: &V) -> Result<V> {
        let id = source["id"].as_str().ok_or(ERR)?;
        let current = self.item(id).ok().cloned();
        let mut doc = self.memo(current.as_ref().unwrap_or(source))?;
        let md = doc["md"].as_str().ok_or(ERR)?;
        if current.is_some() {
            self.protect_current(id, md)?;
            let meta = self.item(id)?;
            doc.as_object_mut().ok_or(ERR)?.extend(meta.as_object().ok_or(ERR)?.clone());
        } else {
            let parts = self.parts(md)?;
            sensitive::protect(&mut doc, &parts);
        }
        Ok(doc)
    }
    pub fn save(&mut self, id: &str, blocks: V, md: &str, expected: &str) -> Result<V> {
        let m = self.item(id)?;
        let old = self.memo(m)?;
        // FR-61: 외부 Markdown 재해석은 원문을 바꾸지 않는다.
        if old["md_changed"] != true || md != expected {
            editable(m)?;
        }
        if old["md"] != expected {
            return Err("밖에서 고친 메모가 있어요".into());
        }
        self.protect_current(id, md)?;
        let m = self.item(id)?;
        self.save_doc(m, blocks, md, Some(&old))?;
        super::index::update(self, id, md);
        self.memo(m)
    }
    pub fn patch(&mut self, changes: Vec<V>) -> Result<()> {
        let mut b = self.board.clone();
        for change in changes {
            let m = b["memos"]
                .as_array_mut()
                .ok_or(ERR)?
                .iter_mut()
                .find(|m| m["id"] == change["id"])
                .ok_or(ERR)?;
            if change.as_object().ok_or(ERR)?.keys().any(|k| !matches!(k.as_str(), "id" | "editLock" | "locked")) {
                editable(m)?;
            }
            for (k, v) in change.as_object().ok_or(ERR)? {
                if k == "id" {
                    continue;
                }
                if !valid_patch(k, v) {
                    return Err(ERR.into());
                }
                if k == "locked" {
                    if v != true { return Err("AI 제외는 직접 확인 후 풀어 주세요".into()); }
                    m["lockedBy"] = json!("user");
                }
                m[k] = v.clone()
            }
        }
        write(&self.dir(&self.day).join("board.json"), &b)?;
        self.board = b;
        Ok(())
    }
    pub fn trash(&mut self, id: &str, restore: bool) -> Result<()> {
        if !valid_id(id) {
            return Err(ERR.into());
        }
        let file = self.root.join("trash").join(format!("{id}.json"));
        if restore {
            let entry = read(&file)?;
            if self.item(id).is_ok() || entry["day"] != self.day {
                return Err(ERR.into());
            }
            self.board["memos"]
                .as_array_mut()
                .ok_or(ERR)?
                .push(entry["memo"].clone());
            self.commit()?;
            super::index::maintain(self, Some(&id));
            fs::remove_file(file).map_err(|_| ERR.into())
        } else {
            let m = self.item(id)?;
            editable(m)?;
            write(
                &file,
                &json!({"day":self.day,"deleted":Local::now().to_rfc3339(),"memo":m}),
            )?;
            self.board["memos"]
                .as_array_mut()
                .ok_or(ERR)?
                .retain(|m| m["id"] != id);
            self.commit()?;
            super::index::maintain(self, Some(id));
            Ok(())
        }
    }
}
#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    #[test]
    fn FR15_image_copy_and_file_link() {
        let dir = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let at = json!({"x":1,"y":2});
        for name in ["sample.xlsx", "sample.pdf"] {
            let file = dir.join(name);
            fs::write(&file, "test").unwrap();
            let a = s.create(at.clone(), "file", json!(file)).unwrap();
            assert_eq!(a["file"]["size"], 4);
            fs::remove_file(&file).unwrap();
            assert!(s.file_path(a["id"].as_str().unwrap()).is_err());
            assert_eq!(a["file"]["name"], name);
        }
        assert_eq!(
            s.create_image(at.clone(), b"\x89PNG\r\n\x1a\n".to_vec())
                .unwrap()["kind"],
            "image"
        );
        let img = dir.join("image.png");
        fs::write(&img, b"\x89PNG\r\n\x1a\n").unwrap();
        let b = s.create(at.clone(), "file", json!(img)).unwrap();
        fs::remove_file(img).unwrap();
        assert_eq!(b["kind"], "image");
        assert!(s
            .image(
                b["id"].as_str().unwrap(),
                b["blocks"][0]["props"]["url"].as_str().unwrap()
            )
            .is_ok());
        assert_eq!(
            s.create(at, "link", json!("https://example.org")).unwrap()["url"],
            "https://example.org"
        );
        fs::remove_dir_all(dir).unwrap()
    }
    #[test]
    fn FR64_user_words_exclude_memo_before_ai() {
        let root = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(root.clone()).unwrap();
        let m = s.create(json!({"x":0,"y":0}), "text", json!("ssh corp-vault-01 로그 확인")).unwrap();
        assert_eq!(m["locked"], false);
        // 규칙은 나중에 추가해도 보내기 직전 검사(for_ai)에서 걸린다.
        write(&root.join("settings.json"), &json!({"aiBlock":["CORP-VAULT"]})).unwrap();
        let sent = s.for_ai(&m).unwrap();
        assert_eq!(sent["lockedBy"], "auto");
        assert!(s.secret("corp-vault 질문", b"question"));
        assert!(!s.secret("다른 질문", b"question"));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn FR64_store_recheck_release_and_legacy() {
        let root = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(root.clone()).unwrap();
        let text = "password: fakevalue";
        let m = s.create(json!({"x":0,"y":0}), "text", json!(text)).unwrap();
        let id = m["id"].as_str().unwrap();
        assert_eq!(m["lockedBy"],"auto");
        for key in ["locked", "lockedBy", "sensitiveOk"] {
            assert!(s.patch(vec![json!({"id":id,(key):false})]).is_err());
        }
        let released = s.release_sensitive(id).unwrap();
        assert_eq!(released["locked"],false);
        let mut s = Store::open(root.clone()).unwrap();
        let same = "password: fakevalue\nother line";
        assert_eq!(s.save(id,json!([]),same,text).unwrap()["locked"],false);
        assert_eq!(s.save(id,json!([]),"password: another",same).unwrap()["lockedBy"],"auto");
        s.patch(vec![json!({"id":id,"locked":true})]).unwrap();
        assert_eq!(s.save(id,json!([]),"safe","password: another").unwrap()["lockedBy"],"user");
        s.board["memos"][0].as_object_mut().unwrap().remove("lockedBy");
        s.commit().unwrap();
        let mut s = Store::open(root.clone()).unwrap();
        assert_eq!(s.item(id).unwrap()["lockedBy"],"user");
        let copy = s.create_from(json!({"x":0,"y":0}),"text",json!("safe"),Some(id)).unwrap();
        assert_eq!(copy["lockedBy"],"user");
        assert_eq!(copy["locked"],true);
        s.release_sensitive(id).unwrap();
        fs::write(s.path(&m).unwrap().with_extension("md"),"password: external").unwrap();
        assert_eq!(s.for_ai(&m).unwrap()["lockedBy"],"auto");
        assert!(s.release_sensitive(id).is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn FR63_lock_persists_and_blocks_writes() {
        let dir = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let m = s.create(json!({"x":1,"y":2}), "text", json!("test")).unwrap();
        let id = m["id"].as_str().unwrap();
        assert!(m.get("editLock").is_none());
        s.patch(vec![json!({"id":id,"editLock":true})]).unwrap();
        let mut s = Store::open(dir.clone()).unwrap();
        assert!(s.patch(vec![json!({"id":id,"editLock":false,"x":3})]).is_err());
        assert!(s.save(id,json!([]),"new","test").is_err());
        assert!(s.trash(id,false).is_err());
        s.patch(vec![json!({"id":id,"locked":true})]).unwrap();
        assert_eq!(s.item(id).unwrap()["editLock"],true);
        fs::write(s.path(&m).unwrap().with_extension("md"),"outside").unwrap();
        s.save(id,json!([]),"outside","outside").unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn FR21_check_keeps_written_time() {
        let dir = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let m = s
            .create(json!({"x":1,"y":2}), "text", json!("- [ ] 보고서"))
            .unwrap();
        let id = m["id"].as_str().unwrap();
        let checked = s.save(id, json!([]), "- [x] 보고서", "- [ ] 보고서").unwrap();
        assert_eq!(checked["written"], m["written"]);
        let wrote = s.save(id, json!([]), "- [x] 보고서 보내기", "- [x] 보고서").unwrap();
        assert!(wrote["written"].as_str() >= m["written"].as_str());
        assert_eq!(wrote["written"], wrote["edited"]);
        fs::remove_dir_all(dir).unwrap()
    }
    #[test]
    fn FR08_recover_pair_and_FR02_image() {
        let dir = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let m = s
            .create(json!({"x":1,"y":2}), "text", json!("이전"))
            .unwrap();
        let id = m["id"].as_str().unwrap();
        let path = s.path(&m).unwrap();
        let mut doc = read(path.with_extension("blocks.json")).unwrap();
        doc["mdHash"] = json!(hash("다음"));
        doc["blocks"][0]["content"] = json!("다음");
        write(
            &path.with_extension("pending"),
            &json!({"md":"다음","doc":doc}),
        )
        .unwrap();
        let new = s.load(None).unwrap();
        assert_eq!(new["memos"][0]["md"], "다음");
        assert_eq!(new["memos"][0]["md_changed"], false);
        let url = s.save_image(id, b"GIF89a").unwrap();
        assert_eq!(s.image(id, &url).unwrap(), b"GIF89a");
        assert!(s.image(id, "../images/../../secret.png").is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn FR61_restart_external_md_and_FR09_restore() {
        let dir = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let m = s
            .create(json!({"x":20,"y":32}), "text", json!("처음"))
            .unwrap();
        let id = m["id"].as_str().unwrap();
        s.patch(vec![json!({"id":id,"color":"green","x":45})])
            .unwrap();
        s.save(
            id,
            json!([{"type":"paragraph","content":"한글"}]),
            "한글",
            "처음",
        )
        .unwrap();
        let mut s = Store::open(dir.clone()).unwrap();
        let m = &s.load(None).unwrap()["memos"][0];
        assert_eq!(m["color"], "green");
        assert_eq!(m["x"], 45);
        assert_eq!(m["blocks"][0]["content"], "한글");
        let md = s.path(m).unwrap().with_extension("md");
        assert_eq!(fs::read_to_string(&md).unwrap(), "한글");
        fs::write(md, "# 바깥").unwrap();
        assert_eq!(
            Store::open(dir.clone()).unwrap().load(None).unwrap()["memos"][0]["md_changed"],
            true
        );
        assert!(s.save(id, json!([]), "", "한글").is_err());
        s.trash(id, false).unwrap();
        assert!(s.items().is_empty());
        s.trash(id, true).unwrap();
        assert_eq!(s.items().len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
}
