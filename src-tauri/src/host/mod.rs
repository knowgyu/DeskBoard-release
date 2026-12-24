pub mod archive;
pub mod backup;
pub mod clock;
pub mod dock;
pub mod index;
pub mod leave;
pub mod probe;
pub mod store;
pub mod titlebar;
pub mod tray;
#[cfg(feature = "qa")]
#[path = "../../../tests/verify.rs"]
pub mod verify;
pub mod windows;

pub mod ai;
pub mod alarm;
pub mod notices;
pub mod morning;

pub mod slides;
pub mod settings;
mod net;
pub mod update;
