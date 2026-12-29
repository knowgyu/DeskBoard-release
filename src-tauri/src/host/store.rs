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
    super::backup::keep(path);
    let tmp = dir.join(format!("{}.tmp", Ulid::new()));
    let done = (|| {
        let mut f = fs::File::create_new(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        patient(|| fs::rename(&tmp, path))
    })();
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done.map_err(|_| ERR.into())
}
/// 백신·동기화 프로그램이 파일을 잠깐 잡고 있으면 조금 기다렸다 다시 한다(모두 0.3초 안).
pub(super) fn patient<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    // 5: 거부됨(바꿔 넣을 파일을 누가 열고 있음), 32·33: 다른 프로그램이 쓰는 중.
    let busy = |e: &std::io::Error| matches!(e.raw_os_error(), Some(5 | 32 | 33));
    for ms in [10, 20, 40, 80, 150] {
        match f() {
            Err(e) if busy(&e) => std::thread::sleep(std::time::Duration::from_millis(ms)),
            r => return r,
        }
    }
    f()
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
/// 없어진 파일은 None, 있는데 못 여는 파일은 오류.
fn gone<T>(e: std::io::Error) -> Result<Option<T>> {
    if e.kind() == std::io::ErrorKind::NotFound { Ok(None) } else { Err(ERR.into()) }
}
/// 글 대신 안내 한 줄만 든 메모.
fn notice(m: &V, text: &str) -> V {
    let at = Local::now().to_rfc3339();
    json!({"v":1,"id":m["id"],"created":at,"edited":at,"written":at,"md":text,"md_changed":false,
        "blocks":[{"id":Ulid::new().to_string(),"type":"paragraph","content":text}]})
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
    /// 색인을 따로 만드는 동안 바뀐 것(index.rs).
    pub(super) indexing: std::cell::RefCell<Option<super::index::Changes>>,
    /// 잠깐 못 읽은 메모가 있는 색인이다. 한 번 쓰고 다시 만든다.
    pub(super) partial: std::cell::Cell<bool>,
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
    /// 판 없이 파일만 읽는 쪽(색인 만들기)이 쓴다. 저장하지 않는다.
    pub(super) fn reader(root: &Path) -> Self {
        Self { root: root.into(), day: String::new(), board: V::Null, indexing: Default::default(), partial: Default::default() }
    }
    pub fn open(root: PathBuf) -> Result<Self> {
        super::backup::resume(&root);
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
                        let _ = super::backup::remove(&path);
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
        let stored = if path.exists() { Some(read(path)?) } else { None };
        let mut board = stored.clone().unwrap_or_else(|| json!({"v":1,"day":day,"view":{"x":0,"y":0,"zoom":1},"memos":[]}));
        // 넘기다 만 판이라는 표시(archive.rs의 roll). 이제 이 판을 쓴다.
        for key in ["rolling", "base"] {
            board.as_object_mut().ok_or(ERR)?.remove(key);
        }
        for m in board["memos"].as_array_mut().ok_or(ERR)? {
            if m["locked"] == true && m["lockedBy"] != "auto" {
                m["lockedBy"] = json!("user");
            }
        }
        let mut s = Self { root, day, board, indexing: Default::default(), partial: Default::default() };
        if !s.board["memos"].is_array() {
            return Err(ERR.into());
        }
        let made = s.recover();
        if stored.as_ref() != Some(&s.board) {
            s.commit()?;
        }
        // 목록에 넣은 다음에 복구 기록을 마무리한다. 여기서 또 꺼져도 다음에 한 번 더 할 뿐이다.
        for m in &made {
            let _ = s.memo(m);
        }
        let _ = s.scan_todos();
        Ok(s)
    }
    /// FR-08: 새 메모의 글은 썼지만 판 목록에 넣기 전에 꺼졌으면, 복구 기록에 적힌 대로 판에 다시 넣는다.
    /// 복구 기록은 목록을 쓴 뒤 바로 지우므로, 지운 메모가 되살아나지는 않는다.
    fn recover(&mut self) -> Vec<V> {
        let mut made = vec![];
        for path in fs::read_dir(self.dir(&self.day).join("memos")).into_iter().flatten().flatten().map(|e| e.path()) {
            if path.extension().is_none_or(|e| e != "pending") {
                continue;
            }
            let Ok(j) = read(&path) else { continue };
            let m = &j["memo"];
            if !m.is_object() || self.path(m).ok().map(|p| p.with_extension("pending")) != Some(path) {
                continue;
            }
            if self.item(m["id"].as_str().unwrap_or("")).is_err() {
                self.board["memos"].as_array_mut().expect("memos").push(m.clone());
            }
            made.push(m.clone());
        }
        made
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
    /// 한 메모의 글. 파일이 없어졌으면 남은 쪽으로 채운다. 잠깐 못 여는 것(백신·동기화)은 없어진 것이 아니므로 오류다.
    /// - `.md`만 없음: 블록은 그대로 보이고 `md_missing`. 화면이 글을 다시 만들어 저장한다.
    /// - `.blocks.json`만 없거나 깨짐: 밖에서 고친 `.md`처럼 다시 읽는다.
    /// - 둘 다 없음: 못 찾았다고 적힌 메모가 된다.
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
            super::backup::remove(&pending).map_err(|_| ERR)?;
        }
        let md = patient(|| fs::read_to_string(p.with_extension("md"))).map(Some).or_else(gone)?;
        let doc = patient(|| fs::read(p.with_extension("blocks.json"))).map(Some).or_else(gone)?;
        let doc = doc.and_then(|b| serde_json::from_slice::<V>(&b).ok()).filter(|d| d["blocks"].is_array());
        let mut doc = match (doc, md) {
            (Some(mut doc), Some(md)) => {
                doc["md_changed"] = json!(hash(&md) != doc["mdHash"]);
                doc["md"] = json!(md);
                doc
            }
            (Some(mut doc), None) => {
                doc["md_changed"] = json!(false);
                doc["md_missing"] = json!(true);
                doc["md"] = json!("");
                doc
            }
            (None, Some(md)) => {
                let at = p.with_extension("md").metadata().and_then(|v| v.modified()).map_or_else(|_| Local::now(), Into::into).to_rfc3339();
                json!({"v":1,"id":m["id"],"created":at,"edited":at,"written":at,"blocks":[],"md":md,"md_changed":true})
            }
            (None, None) => notice(m, "이 메모의 글 파일을 찾을 수 없어요"),
        };
        doc.as_object_mut()
            .ok_or(ERR)?
            .extend(m.as_object().ok_or(ERR)?.clone());
        if doc["locked"] == true && doc["lockedBy"] != "auto" {
            doc["lockedBy"] = json!("user");
        }
        Ok(doc)
    }
    /// 판에 그릴 메모. 하나를 못 읽어도 판은 열린다. 원래 글을 덮지 않게 편집은 잠가 보인다.
    pub fn shown(&self, m: &V) -> V {
        self.memo(m).unwrap_or_else(|_| {
            let mut doc = notice(m, "지금은 이 메모를 읽을 수 없어요. 잠시 뒤 다시 켜 보세요");
            for (k, v) in m.as_object().into_iter().flatten() {
                doc[k] = v.clone();
            }
            doc["editLock"] = json!(true);
            doc
        })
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
                *m = self.shown(m)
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
        sensitive::protect(&mut m, &self.parts_here(&text)?);
        // 판 목록까지 쓴 뒤에 복구 기록을 지운다. 그 전에 꺼지면 다음에 켤 때 되살린다(recover).
        self.save_doc(&m, blocks, &text, None)?;
        self.board["memos"]
            .as_array_mut()
            .ok_or(ERR)?
            .push(m.clone());
        self.commit()?;
        let _ = fs::remove_file(self.path(&m)?.with_extension("pending"));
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
        let new = previous.is_none();
        write(&journal, &if new { json!({"doc":doc,"md":md,"memo":m}) } else { json!({"doc":doc,"md":md}) })?;
        atomic(&p.with_extension("md"), md.as_bytes())?;
        write(&p.with_extension("blocks.json"), &doc)?;
        if !new {
            fs::remove_file(journal).map_err(|_| ERR)?;
        }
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
    pub fn secret(&self, text: &str, salt: &[u8]) -> Result<bool> {
        Ok(!sensitive::fingerprints_with(text, salt, &super::settings::words(&self.root)?).is_empty())
    }
    /// 이 PC에 저장할 때의 검사. 사용자 규칙을 못 읽어도 글은 저장한다. 보내기 직전에 `parts`로 다시 본다.
    fn parts_here(&self, md: &str) -> Result<Vec<String>> {
        self.parts_with(md, &super::settings::words(&self.root).unwrap_or_default())
    }
    /// AI로 보내거나 제외를 풀 때의 검사. 사용자 규칙을 못 읽으면 오류다.
    fn parts(&self, md: &str) -> Result<Vec<String>> {
        self.parts_with(md, &super::settings::words(&self.root)?)
    }
    fn parts_with(&self, md: &str, words: &[String]) -> Result<Vec<String>> {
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
        Ok(sensitive::fingerprints_with(md, &salt, words))
    }

    // 제외를 먼저 저장한다. 문서 저장이 중단되어도 새 본문이 무방비로 남지 않는다.
    fn protect_current(&mut self, id: &str, parts: &[String]) -> Result<()> {
        let mut m = self.item(id)?.clone();
        sensitive::protect(&mut m, parts);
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
        // 검사할 글이 없으면 보내지 않는다.
        if doc["md_missing"] == true {
            return Err(ERR.into());
        }
        let md = doc["md"].as_str().ok_or(ERR)?;
        let parts = self.parts(md)?;
        if current.is_some() {
            self.protect_current(id, &parts)?;
            let meta = self.item(id)?;
            doc.as_object_mut().ok_or(ERR)?.extend(meta.as_object().ok_or(ERR)?.clone());
        } else {
            sensitive::protect(&mut doc, &parts);
        }
        Ok(doc)
    }
    fn unsaved_path(&self) -> PathBuf {
        self.root.join(".deskboard/unsaved.json")
    }
    /// 저장이 막힌 글을 옆 파일에 적는다. 앱이 꺼져도 다음에 켤 때 이어서 저장한다(화면의 keep.ts). null이면 지운다.
    pub fn hold(&self, id: &str, value: V) -> Result<()> {
        if !valid_id(id) {
            return Err(ERR.into());
        }
        let mut all = self.unsaved();
        let map = all.as_object_mut().ok_or(ERR)?;
        if value.is_null() {
            map.remove(id);
        } else {
            map.insert(id.into(), value);
        }
        if map.is_empty() {
            return patient(|| match fs::remove_file(self.unsaved_path()) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }).map_err(|_| ERR.into());
        }
        write(&self.unsaved_path(), &all)
    }
    pub fn unsaved(&self) -> V {
        read(self.unsaved_path()).ok().filter(V::is_object).unwrap_or_else(|| json!({}))
    }
    pub fn save(&mut self, id: &str, blocks: V, md: &str, expected: &str) -> Result<V> {
        let gone = |_| {
            let deleted = valid_id(id) && self.root.join("trash").join(format!("{id}.json")).exists();
            if deleted { "지운 메모예요" } else { "보드에 없는 메모예요" }
        };
        let m = self.item(id).map_err(gone)?;
        let old = self.memo(m)?;
        // FR-61: 외부 Markdown 재해석은 원문을 바꾸지 않는다.
        // 없어진 .md를 같은 블록으로 다시 쓰는 것도 마찬가지다.
        let same = (old["md_changed"] == true && md == expected) || (old["md_missing"] == true && blocks == old["blocks"]);
        if !same {
            editable(m)?;
        }
        if old["md"] != expected {
            return Err("밖에서 고친 메모가 있어요".into());
        }
        self.protect_current(id, &self.parts_here(md)?)?;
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
    /// 여러 메모를 한 번에 지우거나 되살린다. 모두 되거나, 하나라도 안 되면 아무것도 바뀌지 않는다.
    /// 다시 부르면 이미 된 것은 건너뛴다.
    pub fn trash<T: AsRef<str>>(&mut self, ids: &[T], restore: bool) -> Result<()> {
        let mut ids: Vec<&str> = ids.iter().map(AsRef::as_ref).collect();
        if !ids.iter().all(|id| valid_id(id)) {
            return Err(ERR.into());
        }
        let file = |s: &Self, id: &str| s.root.join("trash").join(format!("{id}.json"));
        // 한 번에 부른 목록에 같은 메모가 두 번 있어도 한 번만 다룬다.
        let mut seen = std::collections::HashSet::new();
        ids.retain(|id| seen.insert(*id) && (self.item(id).is_ok() != restore || !(restore || file(self, id).is_file())));
        let mut board = self.board.clone();
        let memos = board["memos"].as_array_mut().ok_or(ERR)?;
        if restore {
            for id in &ids {
                let entry = read(file(self, id))?;
                if entry["day"] != self.day || entry["memo"]["id"] != *id {
                    return Err(ERR.into());
                }
                memos.push(entry["memo"].clone());
            }
        } else {
            for id in &ids {
                editable(self.item(id)?)?;
            }
            memos.retain(|m| !ids.iter().any(|id| m["id"] == *id));
        }
        let mut made = vec![];
        let done = (|| {
            if !restore {
                let now = Local::now().to_rfc3339();
                for id in &ids {
                    let f = file(self, id);
                    write(&f, &json!({"day":self.day,"deleted":now,"memo":self.item(id)?}))?;
                    made.push(f);
                }
            }
            write(&self.dir(&self.day).join("board.json"), &board)
        })();
        if done.is_err() {
            // 판에 그대로 있는 메모의 휴지통 기록은 남기지 않는다.
            for f in made {
                let _ = fs::remove_file(f);
            }
            return done;
        }
        self.board = board;
        for id in &ids {
            super::index::maintain(self, Some(id));
            if restore {
                // 판에는 이미 돌아왔다. 남은 기록은 다음에 지울 때 덮이거나 30일 뒤 사라진다.
                let _ = super::backup::remove(&file(self, id));
            }
        }
        Ok(())
    }
    /// 판을 보던 자리. `day`는 그 자리를 움직인 날이다. 저장을 기다리는 사이 날이 넘어갔으면 그날 판에 남기고,
    /// 새 판이 아직 물려받은 자리 그대로면 함께 옮긴다.
    pub fn set_view(&mut self, day: &str, view: V) -> Result<()> {
        let mut board = self.board.clone();
        if day != self.day {
            let state = read(self.root.join(".deskboard/state.json"))?;
            if state["day"] != self.day || state["previous"] != day || !valid_day(day) {
                return Ok(());
            }
            let file = self.dir(day).join("board.json");
            let mut old = read(&file)?;
            let carried = old["view"] == board["view"];
            old["view"] = view.clone();
            write(&file, &old)?;
            if !carried {
                return Ok(());
            }
        }
        if board["view"] == view {
            return Ok(());
        }
        board["view"] = view;
        write(&self.dir(&self.day).join("board.json"), &board)?;
        self.board = board;
        Ok(())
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
        assert!(s.secret("corp-vault 질문", b"question").unwrap());
        assert!(!s.secret("다른 질문", b"question").unwrap());
        // 규칙을 못 읽는 동안: 보내는 길은 모두 막히고, 쓰기는 되고, 이미 걸린 제외는 그대로다.
        let other = s.create(json!({"x":0,"y":0}), "text", json!("평범한 글")).unwrap();
        fs::write(root.join("settings.json"), "{").unwrap();
        assert!(s.for_ai(&other).is_err() && s.for_ai(&m).is_err());
        assert!(s.secret("다른 질문", b"question").is_err());
        let id = other["id"].as_str().unwrap();
        s.save(id, json!([]), "corp-vault 새 글", "평범한 글").unwrap();
        assert_eq!(s.item(m["id"].as_str().unwrap()).unwrap()["lockedBy"], "auto");
        assert!(s.release_sensitive(m["id"].as_str().unwrap()).is_err());
        write(&root.join("settings.json"), &json!({"aiBlock":["CORP-VAULT"]})).unwrap();
        assert_eq!(s.for_ai(&other).unwrap()["lockedBy"], "auto");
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
        assert!(s.trash(&[id], false).is_err());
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
    fn FR08_new_memo_survives_a_stop_before_the_board_is_written() {
        let dir = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let a = s.create(json!({"x":1,"y":2}), "text", json!("먼저")).unwrap();
        assert!(!s.path(&a).unwrap().with_extension("pending").exists());
        // 목록을 쓰기 직전에 꺼진 모양: 글과 복구 기록만 있고 판에는 없다.
        let before = s.board.clone();
        let mut m = before["memos"][0].clone();
        let id = format!("m_{}", Ulid::new());
        m["id"] = json!(id);
        m["color"] = json!("green");
        s.save_doc(&m, json!([]), "꺼지기 직전", None).unwrap();
        for _ in 0..2 {
            let s = Store::open(dir.clone()).unwrap();
            let all = s.load(None).unwrap()["memos"].as_array().unwrap().clone();
            assert_eq!(all.len(), 2);
            assert_eq!((&all[1]["md"], &all[1]["color"]), (&json!("꺼지기 직전"), &json!("green")));
            assert!(!s.path(&m).unwrap().with_extension("pending").exists());
        }
        // 지운 메모는 돌아오지 않는다.
        Store::open(dir.clone()).unwrap().trash(&[&id], false).unwrap();
        assert_eq!(Store::open(dir.clone()).unwrap().items().len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn FR08_waits_for_a_file_someone_holds_for_a_moment() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let m = s.create(json!({"x":1,"y":2}), "text", json!("처음")).unwrap();
        let id = m["id"].as_str().unwrap();
        let md = s.path(&m).unwrap().with_extension("md");
        let hold = |ms| {
            let f = fs::OpenOptions::new().read(true).share_mode(0).open(&md).unwrap();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(ms));
                drop(f)
            })
        };
        let t = hold(60);
        s.save(id, json!([]), "하나", "처음").unwrap();
        t.join().unwrap();
        // 오래 잡고 있으면 실패하고, 풀린 뒤 같은 글을 기준으로 다시 저장된다. 임시 파일은 남기지 않는다.
        let t = hold(900);
        assert!(s.save(id, json!([]), "둘", "하나").is_err());
        t.join().unwrap();
        assert_eq!(s.save(id, json!([]), "셋", "하나").unwrap()["md"], "셋");
        assert_eq!(s.save("m_none", json!([]), "", "").unwrap_err(), "보드에 없는 메모예요");
        s.hold(id, json!({"md":"막힌 글"})).unwrap();
        assert_eq!(Store::open(dir.clone()).unwrap().unsaved()[id]["md"], "막힌 글");
        s.hold(id, V::Null).unwrap();
        assert!(!dir.join(".deskboard/unsaved.json").exists());
        s.trash(&[id], false).unwrap();
        assert_eq!(s.save(id, json!([]), "넷", "셋").unwrap_err(), "지운 메모예요");
        let left = fs::read_dir(md.parent().unwrap()).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "tmp")).count();
        assert_eq!(left, 0);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn FR09_many_memos_go_and_come_back_together_or_not_at_all() {
        let dir = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let mut make = |t: &str, x: i32| s.create(json!({"x":x,"y":2}), "text", json!(t)).unwrap()["id"].as_str().unwrap().to_owned();
        let ids = [make("하나", 10), make("둘", 20)];
        let bin = |i: usize| dir.join("trash").join(format!("{}.json", ids[i]));
        let board = s.dir(&s.day).join("board.json");
        let same = |s: &Store, n: usize| {
            let on_disk = read(&board).unwrap();
            assert_eq!(s.items().len(), n);
            assert_eq!(on_disk["memos"], s.board["memos"]);
            assert_eq!(Store::open(dir.clone()).unwrap().board["memos"], s.board["memos"]);
        };
        let before = s.board["memos"].clone();
        // 두 번째 휴지통 파일을 쓸 수 없다.
        fs::create_dir_all(bin(1)).unwrap();
        assert!(s.trash(&ids, false).is_err());
        same(&s, 2);
        assert!(!bin(0).exists());
        fs::remove_dir(bin(1)).unwrap();
        // 판 파일을 쓸 수 없다.
        let lock = |on: bool| {
            let mut p = board.metadata().unwrap().permissions();
            p.set_readonly(on);
            fs::set_permissions(&board, p).unwrap();
        };
        lock(true);
        assert!(s.trash(&ids, false).is_err());
        same(&s, 2);
        assert!(!bin(0).exists() && !bin(1).exists());
        lock(false);
        s.trash(&ids, false).unwrap();
        same(&s, 0);
        // 이미 지운 것을 다시 지워도 막히지 않는다. 모르는 메모는 오류다.
        s.trash(&ids, false).unwrap();
        assert!(s.trash(&["m_none"], false).is_err());
        // 하나를 되살릴 수 없으면 둘 다 그대로 있고, 원인이 없어지면 둘 다 온다.
        let away = dir.join("away.json");
        fs::rename(bin(1), &away).unwrap();
        assert!(s.trash(&ids, true).is_err());
        same(&s, 0);
        fs::rename(&away, bin(1)).unwrap();
        lock(true);
        assert!(s.trash(&ids, true).is_err());
        same(&s, 0);
        lock(false);
        for _ in 0..2 {
            s.trash(&ids, true).unwrap();
            same(&s, 2);
        }
        assert_eq!(s.board["memos"], before);
        assert_eq!(s.memo(s.item(&ids[1]).unwrap()).unwrap()["md"], "둘");
        assert!(!bin(0).exists() && !bin(1).exists());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn FR61_board_opens_without_a_memo_file() {
        let dir = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let mut make = |t: &str| s.create(json!({"x":1,"y":2}), "text", json!(t)).unwrap();
        let (a, b, c, d, e) = (make("하나"), make("둘"), make("셋"), make("넷"), make("다섯"));
        let file = |m: &V, ext: &str| s.path(m).unwrap().with_extension(ext);
        fs::remove_file(file(&a, "md")).unwrap();
        fs::remove_file(file(&b, "blocks.json")).unwrap();
        fs::write(file(&c, "blocks.json"), "{").unwrap();
        fs::remove_file(file(&d, "md")).unwrap();
        fs::remove_file(file(&d, "blocks.json")).unwrap();
        // 있는데 읽을 수 없는 파일.
        fs::remove_file(file(&e, "md")).unwrap();
        fs::create_dir(file(&e, "md")).unwrap();
        let mut s = Store::open(dir.clone()).unwrap();
        let all = s.load(None).unwrap()["memos"].as_array().unwrap().clone();
        assert_eq!(all.len(), 5);
        assert_eq!((&all[0]["md_missing"], &all[0]["blocks"]), (&json!(true), &a["blocks"]));
        for (m, t) in [(&all[1], "둘"), (&all[2], "셋")] {
            assert_eq!((&m["md"], &m["md_changed"]), (&json!(t), &json!(true)));
        }
        assert!(all[3]["md"].as_str().unwrap().contains("찾을 수 없어요"));
        assert_eq!(all[4]["editLock"], true);
        // 못 읽는 메모는 덮어쓰지 않고, AI에도 글 없는 메모를 보내지 않는다.
        assert!(s.save(e["id"].as_str().unwrap(), json!([]), "새 글", all[4]["md"].as_str().unwrap()).is_err());
        assert!(s.for_ai(&a).is_err());
        // 잠근 메모라도 없어진 .md는 같은 블록으로 다시 쓴다. 다른 글로는 못 바꾼다.
        let id = a["id"].as_str().unwrap();
        s.patch(vec![json!({"id":id,"editLock":true})]).unwrap();
        assert!(s.save(id, json!([]), "딴 글", "").is_err());
        let healed = s.save(id, a["blocks"].clone(), "하나", "").unwrap();
        assert_eq!((&healed["md"], healed.get("md_missing")), (&json!("하나"), None));
        // 하루도 넘어간다.
        fs::remove_dir(s.path(&e).unwrap().with_extension("md")).unwrap();
        let next = (chrono::NaiveDate::parse_from_str(&s.day, "%Y-%m-%d").unwrap() + chrono::Duration::days(1)).to_string();
        s.roll(&next, 240).unwrap();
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
        s.trash(&[id], false).unwrap();
        assert!(s.items().is_empty());
        s.trash(&[id], true).unwrap();
        assert_eq!(s.items().len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
}
