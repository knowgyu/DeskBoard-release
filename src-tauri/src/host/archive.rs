use super::store::{read, write, Result, Store, ERR};
use crate::core::{
    day::{blank, keep, last},
    layout::valid_day,
};
use serde_json::{json, Value as V};
use std::{fs, io, path::Path};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

fn pack(root: &Path, dir: &Path, z: &mut ZipWriter<fs::File>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let e = entry?;
        if root == dir && matches!(e.file_name().to_str(), Some(".deskboard" | "백업")) {
            continue;
        }
        if e.file_type()?.is_dir() {
            // 이미지는 한 번 쓰면 바뀌지 않고 지워지지도 않는 파일이라 매일 백업에 넣지 않는다.
            // 복원할 때 지금 폴더의 이미지를 그대로 옮겨 온다(restore_zip).
            if e.file_name() == "images" && dir.parent() == Some(&root.join("days")) {
                continue;
            }
            pack(root, &e.path(), z)?
        } else if e.file_type()?.is_file() {
            let path = e.path();
            z.start_file(
                path.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
                SimpleFileOptions::default(),
            )?;
            io::copy(&mut fs::File::open(path)?, z)?;
        }
    }
    Ok(())
}
fn unpack(path: &Path, stage: &Path) -> io::Result<()> {
    let mut z = ZipArchive::new(fs::File::open(path)?)?;
    for i in 0..z.len() {
        let mut f = z.by_index(i)?;
        let name = f.enclosed_name().ok_or(io::ErrorKind::InvalidData)?;
        if !matches!(
            name.iter().next().and_then(|s| s.to_str()),
            Some("days" | "trash" | "settings.json")
        ) {
            continue;
        }
        if !name
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let path = stage.join(name);
        if !f.is_dir() {
            fs::create_dir_all(path.parent().unwrap())?;
            io::copy(&mut f, &mut fs::File::create_new(path)?)?;
        }
    }
    Ok(())
}
impl Store {
    pub fn dates(&self) -> Vec<String> {
        let mut dates = vec![];
        if let Ok(entries) = fs::read_dir(self.root.join("days")) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if valid_day(&name) && e.path().join("board.json").is_file() {
                    dates.push(name)
                }
            }
        }
        dates.sort_by(|a, b| b.cmp(a));
        dates
    }
    /// 메모의 첫 글 줄. 목록 기호와 체크박스는 뗀다.
    pub(super) fn title(&self, m: &V) -> Option<String> {
        if let Some(name) = m["file"]["name"].as_str() {
            return Some(name.into());
        }
        let p = self.path(m).ok()?;
        let md = fs::read_to_string(format!("{}.md", p.display())).ok()?;
        let line = md.lines().map(heading).find(|l| !l.is_empty())?;
        Some(line.chars().take(40).collect())
    }
    fn backups(&self) -> Vec<String> {
        let mut days = vec![];
        if let Ok(entries) = fs::read_dir(self.root.join("백업")) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if let Some(day) = name.strip_suffix(".zip") {
                    if valid_day(day.trim_end_matches("-복원전")) {
                        days.push(day.to_string())
                    }
                }
            }
        }
        days.sort_by(|a, b| b.cmp(a));
        days
    }
    pub fn calendar(&self) -> V {
        // 최근 60일만 메모 제목 세 개를 읽어 목록에 보인다(나머지는 개수만).
        let entries: Vec<_> = self
            .dates()
            .iter()
            .enumerate()
            .filter_map(|(i, d)| {
                let b = read(self.dir(d).join("board.json")).ok()?;
                let slots = read(self.dir(d).join("timetable.json")).unwrap_or_default();
                let memos = b["memos"].as_array()?;
                let titles: Vec<String> = if i < 60 {
                    memos.iter().filter_map(|m| self.title(m)).take(3).collect()
                } else {
                    vec![]
                };
                Some(json!({"day":d,"count":memos.len(),"slots":slots["blocks"].as_array().map_or(0,Vec::len),"titles":titles}))
            })
            .collect();
        json!({"days":entries,"backups":self.backups(),"undo":self.undo_info().is_ok()})
    }
    fn backup(&self, name: &str) -> Result<()> {
        let dir = self.root.join("백업");
        fs::create_dir_all(&dir).map_err(|_| ERR)?;
        let tmp = self.root.join(".deskboard/backup.tmp");
        let mut z = ZipWriter::new(fs::File::create(&tmp).map_err(|_| ERR)?);
        pack(&self.root, &self.root, &mut z).map_err(|_| ERR)?;
        z.finish()
            .and_then(|f| Ok(f.sync_all()?))
            .map_err(|_| ERR)?;
        fs::rename(tmp, dir.join(format!("{name}.zip"))).map_err(|_| ERR)?;
        for day in self.backups().iter().filter(|d| valid_day(d)).skip(14) {
            fs::remove_file(dir.join(format!("{day}.zip"))).map_err(|_| ERR)?
        }
        Ok(())
    }
    pub fn roll(&mut self, next: &str, start: i64) -> Result<()> {
        if !valid_day(next) || next <= self.day.as_str() {
            return Err(ERR.into());
        }
        self.backup(&self.day)?;
        let docs = self
            .items()
            .iter()
            .map(|m| self.memo(m))
            .collect::<Result<Vec<_>>>()?;
        let at = last(&docs, start);
        let mut kept = vec![];
        let mut moved = 0;
        for (m, doc) in self.items().iter().zip(&docs) {
            if keep(doc, start, at) {
                let mut item = m.clone();
                item["carried"] = json!(true);
                kept.push(item)
            } else if !blank(doc) {
                moved += 1;
            }
        }
        // 남은 메모가 하나라도 있는 그룹만 다음 날로 넘어간다.
        let groups: Vec<V> = self.board["groups"]
            .as_array()
            .map(|gs| {
                gs.iter()
                    .filter(|g| kept.iter().any(|m| m["group"] == g["id"]))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let board = json!({"v":1,"day":next,"view":self.board["view"],"memos":kept,"groups":groups});
        let dest = self.dir(next);
        if dest.join("board.json").exists() && read(&dest.join("board.json"))? != board {
            return Err("이미 저장된 판이 있어요".into());
        }
        write(&dest.join("board.json"), &board)?;
        write(
            &self.root.join(".deskboard/state.json"),
            &json!({"day":next,"previous":self.day,"moved":moved,"told":self.told() + u64::from(moved > 0)}),
        )?;
        self.day = next.into();
        self.board = board;
        super::index::maintain(self, None);
        let _ = self.scan_todos();
        Ok(())
    }
    /// 지난 판으로 간 메모를 알려 준 날 수. 처음 며칠만 알려 주려고 센다.
    fn told(&self) -> u64 {
        read(self.root.join(".deskboard/state.json")).unwrap_or_default()["told"].as_u64().unwrap_or(0)
    }
    fn undo_info(&self) -> Result<String> {
        let v = read(self.root.join(".deskboard/state.json"))?;
        if v["day"] != self.day {
            return Err(ERR.into());
        }
        Ok(v["previous"]
            .as_str()
            .filter(|d| valid_day(d))
            .ok_or(ERR)?
            .into())
    }
    pub fn undo_roll(&mut self) -> Result<()> {
        self.bring(&self.undo_info()?, None)?;
        write(
            &self.root.join(".deskboard/state.json"),
            &json!({"day":self.day,"told":self.told()}),
        )
    }
    pub fn bring(&mut self, day: &str, id: Option<&str>) -> Result<()> {
        if !valid_day(day) || day >= self.day.as_str() {
            return Err(ERR.into());
        }
        let old = read(self.dir(day).join("board.json"))?;
        let mut b = self.board.clone();
        for m in old["memos"].as_array().ok_or(ERR)? {
            let key = m["id"].as_str().ok_or(ERR)?;
            if id.is_some_and(|i| i != key) || self.item(key).is_ok() {
                continue;
            }
            if id.is_none() && m["torn"].is_object() {
                continue;
            }
            let mut item = m.clone();
            item["torn"] = V::Null;
            item["carried"] = json!(true);
            b["memos"].as_array_mut().ok_or(ERR)?.push(item)
        }
        write(&self.dir(&self.day).join("board.json"), &b)?;
        self.board = b;
        super::index::maintain(self, None);
        Ok(())
    }
    pub fn restore_zip(&mut self, name: &str) -> Result<()> {
        if !self.backups().iter().any(|d| d == name) {
            return Err(ERR.into());
        }
        let day = name.trim_end_matches("-복원전");
        let scratch = self
            .root
            .join(".deskboard")
            .join(ulid::Ulid::new().to_string());
        let stage = scratch.join("new");
        let old = scratch.join("old");
        fs::create_dir_all(&old).map_err(|_| ERR)?;
        unpack(&self.root.join("백업").join(format!("{name}.zip")), &stage).map_err(|_| ERR)?;
        let b = read(stage.join("days").join(day).join("board.json"))?;
        if b["day"] != day || !b["memos"].is_array() {
            return Err(ERR.into());
        }
        self.backup(&format!("{}-복원전", self.day))?;
        let mut moves = vec![];
        let result = (|| -> Result<()> {
            for part in ["days", "trash", "settings.json"] {
                let path = self.root.join(part);
                for (a, b) in [(path.clone(), old.join(part)), (stage.join(part), path)] {
                    if a.exists() {
                        fs::rename(&a, &b).map_err(|_| ERR)?;
                        moves.push((a, b))
                    }
                }
            }
            write(
                &self.root.join(".deskboard/state.json"),
                &json!({"day":day}),
            )
        })();
        if result.is_err() {
            for (a, b) in moves.iter().rev() {
                let _ = fs::rename(b, a);
            }
            return result;
        }
        keep_images(&old.join("days"), &self.root.join("days"));
        self.board = b;
        self.day = day.into();
        super::index::invalidate(self);
        let _ = fs::remove_dir_all(scratch);
        Ok(())
    }
}
fn keep_images(from: &Path, to: &Path) {
    let Ok(days) = fs::read_dir(from) else { return };
    for d in days.flatten() {
        let Ok(files) = fs::read_dir(d.path().join("images")) else { continue };
        let dest = to.join(d.file_name()).join("images");
        for f in files.flatten() {
            let target = dest.join(f.file_name());
            if !target.exists() && fs::create_dir_all(&dest).is_ok() {
                let _ = fs::rename(f.path(), target);
            }
        }
    }
}
#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use ulid::Ulid;
    #[test]
    fn groups_follow_carried_memos() {
        let dir = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let day = s.day.clone();
        let a = s.create(json!({"x":0,"y":0}), "text", json!("남는 것")).unwrap();
        let b = s.create(json!({"x":0,"y":0}), "text", json!("가는 것")).unwrap();
        s.patch(vec![
            json!({"id":a["id"],"pinned":true,"group":"g_keep"}),
            json!({"id":b["id"],"group":"g_gone"}),
        ])
        .unwrap();
        s.board["groups"] = json!([{"id":"g_keep","title":"고정 묶음","color":"blue"},{"id":"g_gone","title":"어제 회의","color":"green"}]);
        s.commit().unwrap();
        let next = (day.parse::<chrono::NaiveDate>().unwrap() + chrono::Duration::days(1)).to_string();
        s.roll(&next, i64::MAX).unwrap();
        let today = s.load(None).unwrap();
        assert_eq!(today["groups"], json!([{"id":"g_keep","title":"고정 묶음","color":"blue"}]));
        assert_eq!(today["memos"][0]["group"], "g_keep");
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn FR62_restore_FR23_undo_FR25_bring_back() {
        let dir = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let day = s.day.clone();
        let a = s
            .create(json!({"x":45,"y":33}), "text", json!("단가표"))
            .unwrap();
        let id = a["id"].as_str().unwrap();
        let b = s
            .create(json!({"x":20,"y":40}), "text", json!("고정"))
            .unwrap();
        s.patch(vec![json!({"id":b["id"],"pinned":true})]).unwrap();
        let img = s
            .create_image(json!({"x":0,"y":0}), b"\x89PNG\r\n\x1a\n".to_vec())
            .unwrap();
        s.trash(img["id"].as_str().unwrap(), false).unwrap();
        write(&dir.join("settings.json"), &json!({"autoUpdate":false})).unwrap();
        let saved = s.load(None).unwrap();
        let date = day.parse::<chrono::NaiveDate>().unwrap();
        let next = (date + chrono::Duration::days(3)).to_string();
        s.roll(&next, i64::MAX).unwrap();
        assert_eq!(s.items().len(), 1);
        assert!(!s.dir(&date.succ_opt().unwrap().to_string()).exists());
        assert_eq!(
            s.load(Some(day.clone())).unwrap()["memos"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        s.patch(vec![json!({"id":b["id"],"x":123})]).unwrap();
        s.create(json!({"x":5,"y":22}), "text", json!("새 메모"))
            .unwrap();
        s.bring(&day, Some(id)).unwrap();
        s.undo_roll().unwrap();
        assert_eq!(s.items().len(), 3);
        assert_eq!(s.item(id).unwrap()["x"].as_f64(), Some(45.));
        assert_eq!(s.items()[0]["x"], 123);
        assert!(s.undo_roll().is_err());
        write(&dir.join("settings.json"), &json!({"autoUpdate":true})).unwrap();
        s.restore_zip(&day).unwrap();
        assert_eq!(super::super::settings::current(&s)["autoUpdate"], false);
        assert_eq!(s.load(None).unwrap(), saved);
        assert!(dir.join("백업").join(format!("{next}-복원전.zip")).exists());
        let zip = fs::File::open(dir.join("백업").join(format!("{day}.zip"))).unwrap();
        let names: Vec<String> = ZipArchive::new(zip).unwrap().file_names().map(String::from).collect();
        assert!(!names.iter().any(|n| n.contains("/images/")), "{names:?}");
        assert_eq!(fs::read_dir(s.dir(&day).join("images")).unwrap().count(), 1);
        assert!(s.restore_zip("../bad").is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}

/// "## 제목", "- [ ] 할 일", "1. 항목" → 글만.
fn heading(line: &str) -> String {
    let mut t = line.trim();
    if t.starts_with('|') {
        // 표 줄은 칸만 남긴다. 구분선은 빈 줄이 된다.
        let cells = t.split('|').map(str::trim).filter(|c| c.chars().any(|c| !matches!(c, '-' | ':')));
        return cells.collect::<Vec<_>>().join(" · ");
    }
    for p in ["#", ">", "*", "-", "+"] {
        while let Some(r) = t.strip_prefix(p) {
            t = r.trim_start();
        }
    }
    for p in ["[ ]", "[x]", "[X]"] {
        if let Some(r) = t.strip_prefix(p) {
            t = r.trim_start();
        }
    }
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && t[digits..].starts_with(". ") {
        t = &t[digits + 2..];
    }
    t.replace("**", "").replace('`', "").trim().to_string()
}

#[cfg(test)]
mod title_tests {
    #[test]
    fn heading() {
        assert_eq!(super::heading("## 주간 회의"), "주간 회의");
        assert_eq!(super::heading("* [ ] 보고서"), "보고서");
        assert_eq!(super::heading("- [x] 끝남"), "끝남");
        assert_eq!(super::heading("12. 열두째"), "열두째");
        assert_eq!(super::heading("```"), "");
        assert_eq!(super::heading("| 품목 | 수량 |"), "품목 · 수량");
        assert_eq!(super::heading("| --- | :-: |"), "");
        assert_eq!(super::heading("**결정:** 금요일"), "결정: 금요일");
    }
}
