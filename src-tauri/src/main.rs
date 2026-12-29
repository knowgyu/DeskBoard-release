#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod commands;
mod core;
mod host;
use commands::*;
use std::{env, path::PathBuf, sync::Mutex};
use tauri::Manager;
fn main() {
    if host::dock::guard() {
        return;
    }
    // Retain Tauri's installer marker when linking without the updater plugin.
    std::hint::black_box(tauri::utils::platform::bundle_type());
    let mut args = env::args_os();
    let custom = args.any(|a| a == "--data-dir");
    let root = if custom {
        PathBuf::from(args.next().expect("--data-dir"))
    } else {
        assert!(!cfg!(debug_assertions), "--data-dir required");
        PathBuf::from(env::var_os("USERPROFILE").unwrap()).join("DeskBoard")
    };
    let builder = tauri::Builder::default().plugin(tauri_plugin_drag::init());
    // One app per user, but a run with its own data folder (tests, measurements) may sit beside it.
    let builder = if custom {
        builder
    } else {
        builder.plugin(tauri_plugin_single_instance::init(|app, _, _| host::windows::show(app)))
    };
    builder
        .invoke_handler(tauri::generate_handler![
            host::tray::tray_action,
            host::update::update_status,
            host::update::install_update,
            host::settings::preferences,
            host::settings::change_folder,
            release_sensitive,
            save_view,
            save_groups,
            open_file,
            open_url,
            start_file_drag,
            host::windows::tear,
            host::dock::dock,
            create_image,
            save_image,
            image,
            load_day,
            calendar,
            calendar_day,
            host::alarm::timetable,
            host::notices::notices,
            host::alarm::awake,
            host::alarm::is_idle,
            search_all,
            archive_action,
            bodies,
            host::slides::paste_slide,
            host::slides::clipboard_files,
            host::slides::copy_slide,
            create_memo,
            save_memo,
            hold_unsaved,
            unsaved,
            host::leave::left,
            update_layout,
            delete_memos,
            restore_memos,
            set_titlebar_regions,
            control,
            maximized,
            snap_layout,
            host::probe::metric,
            host::ai::connect::ai_settings,
            host::ai::connect::ai_models,
            host::ai::connect::ai_test,
            host::ai::connect::ai_login,
            host::ai::tidy::ai_suggestions,
            host::ai::tidy::ai_tidy,
            host::ai::split::ai_split,
            host::ai::question::ai_ask,
            host::morning::morning,
            host::ai::question::ai_week,
            host::ai::split::ai_split_apply
        ])
        .setup(move |app| {
            let root = if custom {
                root
            } else {
                host::settings::root(app.handle(), root).map_err(std::io::Error::other)?
            };
            let mut db = host::store::Store::open(root).map_err(std::io::Error::other)?;
            if !custom {
                let _ = host::settings::startup(host::settings::current(&db)["startup"] == true);
            }
            // 새 날로 넘기지 못해도 어제 판으로 연다. 까닭은 clock이 알리고, 될 때까지 다시 한다.
            let _ = host::clock::check(&mut db);
            app.manage(host::probe::Probe(
                custom.then(|| db.root.join(".deskboard")),
            ));
            let notes: Vec<_> = db
                .items()
                .iter()
                .filter(|m| m["torn"].is_object())
                .cloned()
                .collect();
            let root = db.root.clone();
            host::update::Updates::init(app.handle(), custom, host::settings::current(&db)["autoUpdate"] == true);
            let docking = host::settings::current(&db)["dock"] == true;
            app.manage(Mutex::new(db));
            host::windows::init(app.handle(), root.clone(), notes, custom)?;
            host::dock::init(app.handle(), &root, docking);
            host::clock::start(app.handle().clone());
            host::tray::init(app.handle())?;
            #[cfg(feature = "qa")]
            {
                let mut args = env::args_os();
                if custom && args.any(|a| a == "--verify") {
                    host::verify::run(
                        app.handle().clone(),
                        args.next().unwrap().to_string_lossy().into_owned(),
                    );
                }
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("DeskBoard")
        .run(|_, event| {
            if let tauri::RunEvent::Exit = event {
                host::dock::release_all();
            }
        });
}
