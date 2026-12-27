use super::store::{read, Result, Store, ERR};
use crate::core::day::due;
use chrono::{Duration, Local, NaiveDate, TimeZone};
use std::sync::{
    mpsc::{sync_channel, SyncSender},
    Mutex, OnceLock,
};
use tauri::{AppHandle, Emitter, Manager};
static WAKE: OnceLock<SyncSender<bool>> = OnceLock::new();
pub fn wake(resume: bool) {
    if let Some(tx) = WAKE.get() {
        let _ = tx.try_send(resume);
    }
}
pub fn boundary(s: &Store) -> i64 {
    read(s.root.join("settings.json")).unwrap_or_default()["boundary"]
        .as_i64()
        .filter(|n| (0..1440).contains(n))
        .unwrap_or(240)
}
pub fn check(s: &mut Store) -> Result<bool> {
    check_at(s, Local::now().naive_local())
}
fn check_at(s: &mut Store, now: chrono::NaiveDateTime) -> Result<bool> {
    let min = boundary(s);
    if let Some(d) = due(&s.day, now, min) {
        let start = s
            .day
            .parse::<NaiveDate>()
            .map_err(|_| ERR)?
            .and_hms_opt(0, 0, 0)
            .unwrap()
            + Duration::minutes(min);
        s.roll(
            &d,
            Local
                .from_local_datetime(&start)
                .earliest()
                .ok_or(ERR)?
                .timestamp(),
        )?;
        return Ok(true);
    }
    Ok(false)
}
pub fn start(app: AppHandle) {
    let (tx, rx) = sync_channel(1);
    let _ = WAKE.set(tx);
    std::thread::spawn(move || {
        let mut resume = true;
        let mut idle = std::time::Instant::now();
        loop {
            let db = app.state::<Mutex<Store>>();
            let Ok(mut s) = db.lock() else { break };
            let changed = check(&mut s);
            let tidy = changed.is_ok().then(|| super::ai::tidy::kick(&app, &s)).flatten();
            let now = Local::now().naive_local();
            let edge = Duration::minutes(boundary(&s));
            let next = (now - edge)
                .date()
                .succ_opt()
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                + edge;
            let boundary = Local
                .from_local_datetime(&next)
                .earliest()
                .map_or(Local::now().timestamp() + 86400, |t| t.timestamp());
            if idle <= std::time::Instant::now() {
                let _ = super::update::check(&app, false);
                super::alarm::check_idle(&app, &s);
                idle = std::time::Instant::now() + std::time::Duration::from_secs(30)
            }
            let alarm = super::alarm::tick(&app, &mut s, resume, boundary).unwrap_or(boundary);
            let wait = std::time::Duration::from_millis(
                (alarm.min(tidy.unwrap_or(boundary)) * 1000 - Local::now().timestamp_millis()).max(1) as u64,
            );
            let root = s.root.clone();
            drop(s);
            super::backup::later(&app, root);
            match changed {
                Ok(true) => {
                    let _ = app.emit("day_changed", ());
                }
                Err(e) => {
                    let _ = app.emit("store_error", format!("새 날로 넘기지 못했어요 · 어제 보드에 이어서 쓸 수 있고, 다시 시도할게요 ({e})"));
                }
                _ => {}
            }
            resume = rx
                .recv_timeout(wait.min(idle.saturating_duration_since(std::time::Instant::now())))
                .unwrap_or(false);
        }
    });
}

#[test]
#[allow(non_snake_case)]
fn FR20_timer_restart_resume_unlock() {
    for (source, now) in [
        ("timer", "2026-12-15T04:00:00"),
        ("restart", "2026-12-15T08:00:00"),
        ("resume", "2026-12-15T12:00:00"),
        ("unlock", "2026-12-17T12:00:00"),
    ] {
        let root = std::env::temp_dir().join(ulid::Ulid::new().to_string());
        super::store::write(
            &root.join(".deskboard/state.json"),
            &serde_json::json!({"day":"2026-12-14"}),
        )
        .unwrap();
        let mut s = Store::open(root.clone()).unwrap();
        assert!(!check_at(&mut s, "2026-12-15T03:59:59".parse().unwrap()).unwrap());
        if source == "restart" {
            s = Store::open(root.clone()).unwrap()
        }
        assert!(check_at(&mut s, now.parse().unwrap()).unwrap());
        assert!(!check_at(&mut s, now.parse().unwrap()).unwrap());
        assert_eq!(s.day, &now[..10]);
        assert_eq!(s.dates().len(), 2);
        super::backup::finish(&s.root).unwrap();
        assert!(s.root.join("백업/2026-12-14.zip").exists());
        std::fs::remove_dir_all(root).unwrap()
    }
}
