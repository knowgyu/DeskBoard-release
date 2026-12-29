use super::{backup, store::{read, write, Result, Store, ERR}};
use crate::core::{
    day::{blank, keep, last},
    layout::valid_day,
};
use serde_json::{json, Value as V};
use std::{fs, io, path::Path};
use zip::ZipArchive;

const BROKEN: &str = "새 날의 보드를 읽을 수 없어요";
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
            .filter_map(|(i, d)| self.calendar_day(d, i < 60))
            .collect();
        json!({"days":entries,"backups":self.backups(),"undo":self.undo_info().is_ok()})
    }
    /// 달력의 하루. 글을 저장한 뒤에는 모든 날 대신 오늘 하루만 다시 읽는다(#32).
    pub fn calendar_day(&self, d: &str, titled: bool) -> Option<V> {
        if !valid_day(d) {
            return None;
        }
        let b = read(self.dir(d).join("board.json")).ok()?;
        let slots = read(self.dir(d).join("timetable.json")).unwrap_or_default();
        let memos = b["memos"].as_array()?;
        let titles: Vec<String> = if titled {
            memos.iter().filter_map(|m| self.title(m)).take(3).collect()
        } else {
            vec![]
        };
        Some(json!({"day":d,"count":memos.len(),"slots":slots["blocks"].as_array().map_or(0,Vec::len),"titles":titles}))
    }
    pub fn roll(&mut self, next: &str, start: i64) -> Result<()> {
        if !valid_day(next) || next <= self.day.as_str() {
            return Err(ERR.into());
        }
        // 압축은 창이 뜬 뒤에 한다. 여기서는 지금 모습을 백업하기로 적기만 한다.
        backup::plan(&self.root, &self.day)?;
        let docs = self
            .items()
            .iter()
            .map(|m| self.memo(m))
            .collect::<Result<Vec<_>>>()?;
        let at = last(&docs, start);
        let mut kept: Vec<V> = vec![];
        for (m, doc) in self.items().iter().zip(&docs) {
            if keep(doc, start, at) {
                let mut item = m.clone();
                item["carried"] = json!(true);
                kept.push(item)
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
        let mut board = json!({"v":1,"day":next,"view":self.board["view"],"memos":kept,"groups":groups});
        let dest = self.dir(next).join("board.json");
        // 넘기기 전부터 있던 새 날의 판. 사용자가 쓴 판일 수 있으니 그대로 두고 빠진 메모만 더한다.
        let mut base = V::Null;
        if dest.exists() {
            let mut there = read(&dest)?;
            let old = there.as_object_mut().ok_or(BROKEN)?;
            let ours = old.remove("rolling").is_some_and(|d| d == self.day.as_str());
            base = match old.remove("base") {
                // 지난번에 상태를 쓰지 못해 넘기다 만 판이다. 그때 적어 둔 원래 판(없었으면 null)에서 다시 한다.
                Some(first) if ours => first,
                _ => there,
            };
            if !base.is_null() {
                board = self.join(base.clone(), &board)?;
            }
        }
        let on = |id: &V| board["memos"].as_array().is_some_and(|a| a.iter().any(|m| m["id"] == *id));
        let moved = self.items().iter().zip(&docs).filter(|(m, doc)| !on(&m["id"]) && !blank(doc)).count();
        let mut draft = board.clone();
        draft["rolling"] = json!(self.day);
        draft["base"] = base;
        write(&dest, &draft)?;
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
    /// 이미 있는 판에 넘어온 메모와 그룹을 더한다. 양쪽에 다 있으면 이미 있는 판의 것을 쓴다.
    fn join(&self, mut there: V, new: &V) -> Result<V> {
        let memos = there["memos"].as_array_mut().ok_or(BROKEN)?;
        // 넘기다 만 뒤에 어제 판에서 지운 메모는 되살리지 않는다.
        memos.retain(|m| {
            m["carried"] != true || !m["id"].as_str().is_some_and(|id| self.item(id).is_err() && self.root.join("trash").join(format!("{id}.json")).is_file())
        });
        for (key, extra) in [("memos", &new["memos"]), ("groups", &new["groups"])] {
            if !there[key].is_array() {
                there[key] = json!([]);
            }
            let have = there[key].as_array_mut().ok_or(ERR)?;
            for v in extra.as_array().into_iter().flatten() {
                if !have.iter().any(|h| h["id"] == v["id"]) {
                    have.push(v.clone());
                }
            }
        }
        Ok(there)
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
        backup::clear(&self.root)?;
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
        backup::now(&self.root, &format!("{}-복원전", self.day))?;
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
    fn FR20_rolls_after_a_stop_between_the_board_and_the_state() {
        let dir = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let day = s.day.clone();
        let mut make = |t: &str| s.create(json!({"x":1,"y":2}), "text", json!(t)).unwrap()["id"].as_str().unwrap().to_owned();
        let (pin, gone, late) = (make("고정"), make("보관"), make("나중에 고정"));
        s.patch(vec![json!({"id":pin,"pinned":true})]).unwrap();
        let next = (day.parse::<chrono::NaiveDate>().unwrap() + chrono::Duration::days(1)).to_string();
        let state = dir.join(".deskboard/state.json");
        let board = dir.join("days").join(&next).join("board.json");
        let lock = |on: bool| {
            let mut p = state.metadata().unwrap().permissions();
            p.set_readonly(on);
            fs::set_permissions(&state, p).unwrap();
        };
        let ids = |s: &Store| s.items().iter().map(|m| m["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        lock(true);
        for _ in 0..2 {
            assert!(s.roll(&next, i64::MAX).is_err());
            assert_eq!((s.day.as_str(), board.exists()), (day.as_str(), true));
        }
        // 실패한 뒤에도 어제 판에서 계속 쓴다: 옮기고, 고정하고, 지운다.
        s.set_view(&day, json!({"x":2,"y":0,"zoom":1})).unwrap();
        s.patch(vec![json!({"id":late,"pinned":true}), json!({"id":pin,"x":77})]).unwrap();
        lock(false);
        let mut s = Store::open(dir.clone()).unwrap();
        s.roll(&next, i64::MAX).unwrap();
        assert_eq!(ids(&s), [pin.clone(), late.clone()]);
        assert_eq!((&s.board["view"]["x"], &s.items()[0]["x"]), (&json!(2), &json!(77)));
        assert_eq!(read(&state).unwrap()["moved"], 1);
        assert!(s.board.get("rolling").is_none());
        let s = Store::open(dir.clone()).unwrap();
        assert_eq!((s.day.as_str(), ids(&s).len()), (next.as_str(), 2));
        assert_eq!(read(&board).unwrap().get("rolling"), None);

        // 표시가 없는 판(전 버전이 만들었거나 사용자가 쓴 판)은 덮지 않는다. 빠진 것만 더하고, 지운 것은 되살리지 않는다.
        write(&state, &json!({"day":day})).unwrap();
        let mut s = Store::open(dir.clone()).unwrap();
        let mine = json!({"id":"m_mine","home":next,"x":5,"y":5,"w":240,"carried":false,"pinned":false});
        let mut old = s.item(&pin).unwrap().clone();
        old["carried"] = json!(true);
        old["x"] = json!(9);
        let mut dead = s.item(&gone).unwrap().clone();
        dead["carried"] = json!(true);
        write(&board, &json!({"v":1,"day":next,"view":{"x":8,"y":8,"zoom":1},"memos":[mine, old, dead]})).unwrap();
        s.trash(&[&gone], false).unwrap();
        s.roll(&next, i64::MAX).unwrap();
        assert_eq!(ids(&s), ["m_mine".to_owned(), pin.clone(), late.clone()]);
        assert_eq!((&s.board["view"]["x"], &s.items()[1]["x"]), (&json!(8), &json!(9)));
        assert_eq!(read(&state).unwrap()["moved"], 0);
        assert_eq!(read(s.dir(&day).join("board.json")).unwrap()["memos"].as_array().unwrap().len(), 2);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn FR20_retrying_a_rollover_keeps_the_board_that_was_already_there() {
        // 이미 있던 새 날의 판 유무 × 상태를 못 쓴 횟수 × 바로 다시·껐다 켜서 다시.
        for (there, fails, restart) in [true, false].into_iter().flat_map(|t| (0..3).flat_map(move |f| [false, true].map(|r| (t, f, r)))) {
            let case = format!("there {there}, fails {fails}, restart {restart}");
            let dir = std::env::temp_dir().join(Ulid::new().to_string());
            let mut s = Store::open(dir.clone()).unwrap();
            let day = s.day.clone();
            let mut make = |t: &str| s.create(json!({"x":1,"y":2}), "text", json!(t)).unwrap()["id"].as_str().unwrap().to_owned();
            let (pin, both, dead) = (make("고정"), make("양쪽"), make("나중에 지움"));
            s.patch([&pin, &both, &dead].iter().map(|id| json!({"id":id,"pinned":true})).collect()).unwrap();
            s.set_view(&day, json!({"x":1,"y":0,"zoom":1})).unwrap();
            let next = (day.parse::<chrono::NaiveDate>().unwrap() + chrono::Duration::days(1)).to_string();
            let board = s.dir(&next).join("board.json");
            let groups = json!([{"id":"g_mine","title":"새 날 묶음","color":"blue"}]);
            if there {
                let mine = json!({"id":"m_mine","home":next,"x":5,"y":5,"w":240,"carried":false,"pinned":false,"group":"g_mine"});
                let mut old = s.item(&both).unwrap().clone();
                old["carried"] = json!(true);
                old["x"] = json!(9);
                write(&board, &json!({"v":1,"day":next,"view":{"x":8,"y":8,"zoom":1},"memos":[mine, old],"groups":groups})).unwrap();
            }
            let state = dir.join(".deskboard/state.json");
            let lock = |on: bool| {
                let mut p = state.metadata().unwrap().permissions();
                p.set_readonly(on);
                fs::set_permissions(&state, p).unwrap();
            };
            for _ in 0..fails {
                lock(true);
                assert!(s.roll(&next, i64::MAX).is_err(), "{case}");
                lock(false);
                if restart {
                    s = Store::open(dir.clone()).unwrap();
                }
                assert_eq!(s.day, day, "{case}");
            }
            // 넘기지 못한 뒤 어제 판에서 지우고 옮긴 것이 그대로 간다.
            s.trash(&[&dead], false).unwrap();
            s.patch(vec![json!({"id":pin,"x":77})]).unwrap();
            s.roll(&next, i64::MAX).unwrap();
            for s in [s, Store::open(dir.clone()).unwrap()] {
                let at = |id: &str| s.item(id).ok().and_then(|m| m["x"].as_f64());
                assert_eq!((s.day.as_str(), s.items().len()), (next.as_str(), if there { 3 } else { 2 }), "{case}");
                assert_eq!((at(&pin), at(&both)), (Some(77.), Some(if there { 9. } else { 1. })), "{case}");
                assert_eq!(s.board["view"]["x"], if there { 8 } else { 1 }, "{case}");
                if there {
                    assert_eq!((at("m_mine"), &s.board["groups"]), (Some(5.), &groups), "{case}");
                }
                assert!(s.board.get("rolling").is_none() && s.board.get("base").is_none(), "{case}");
            }
            assert!(read(&board).unwrap().get("base").is_none(), "{case}");
            fs::remove_dir_all(dir).unwrap();
        }
    }
    #[test]
    fn FR24_one_day_of_the_calendar_shows_the_latest_first_lines() {
        let dir = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let mut make = |t: &str| s.create(json!({"x":0,"y":0}), "text", json!(t)).unwrap()["id"].as_str().unwrap().to_owned();
        let ids = [make(""), make("- [ ] 둘"), make("셋"), make("넷")];
        let titles = |s: &Store| s.calendar_day(&s.day, true).unwrap()["titles"].clone();
        assert_eq!(titles(&s), json!(["둘", "셋", "넷"]));
        s.save(&ids[0], json!([]), "처음 쓴 줄\n다음 줄", "").unwrap();
        assert_eq!(titles(&s), json!(["처음 쓴 줄", "둘", "셋"]));
        assert_eq!(s.calendar()["days"][0], s.calendar_day(&s.day, true).unwrap());
        assert!(s.calendar_day("../x", true).is_none() && s.calendar_day("2001-01-01", true).is_none());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn FR16_late_view_goes_to_the_day_it_was_moved_on() {
        let dir = std::env::temp_dir().join(Ulid::new().to_string());
        let mut s = Store::open(dir.clone()).unwrap();
        let day = s.day.clone();
        let next = (day.parse::<chrono::NaiveDate>().unwrap() + chrono::Duration::days(1)).to_string();
        s.roll(&next, i64::MAX).unwrap();
        let view = |s: &Store, d: &str| read(s.dir(d).join("board.json")).unwrap()["view"]["x"].clone();
        // 새 판이 아직 어제 자리 그대로면 함께 옮긴다.
        s.set_view(&day, json!({"x":3,"y":0,"zoom":1})).unwrap();
        assert_eq!((view(&s, &day), view(&s, &next)), (json!(3), json!(3)));
        // 새 판을 이미 옮겼으면 어제 것만 바꾼다.
        s.set_view(&next, json!({"x":4,"y":0,"zoom":1})).unwrap();
        s.set_view(&day, json!({"x":5,"y":0,"zoom":1})).unwrap();
        assert_eq!((view(&s, &day), view(&s, &next)), (json!(5), json!(4)));
        s.set_view("2001-01-01", json!({"x":6,"y":0,"zoom":1})).unwrap();
        assert_eq!(s.board["view"]["x"], 4);
        fs::remove_dir_all(dir).unwrap();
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
        s.trash(&[img["id"].as_str().unwrap()], false).unwrap();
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
