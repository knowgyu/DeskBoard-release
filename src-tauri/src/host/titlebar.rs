use std::sync::Mutex;
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::ScreenToClient,
    UI::{
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
// CSS reports physical client rectangles, in order: maximize and drag region.
pub static REGIONS: Mutex<[[i32; 4]; 2]> = Mutex::new([[0; 4]; 2]);
pub fn install(win: &tauri::WebviewWindow) -> tauri::Result<()> {
    let h = win.hwnd()?.0;
    unsafe {
        windows_sys::Win32::System::RemoteDesktop::WTSRegisterSessionNotification(h, 0);
    }
    // Called in setup on the thread that owns this HWND.
    assert_ne!(unsafe { SetWindowSubclass(h, Some(proc), 1, 0) }, 0);
    Ok(())
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: usize, l: isize, _: usize, _: usize) -> isize {
    if (msg == WM_POWERBROADCAST && w == 18) || (msg == WM_WTSSESSION_CHANGE && w == 8) {
        super::clock::wake(true)
    }
    if msg == WM_NCHITTEST {
        let mut p = POINT {
            x: l as i16 as i32,
            y: (l >> 16) as i16 as i32,
        };
        if ScreenToClient(h, &mut p) != 0 {
            if let Ok(rects) = REGIONS.lock() {
                for (r, code) in rects.iter().zip([HTMAXBUTTON, HTCAPTION]) {
                    if p.x >= r[0] && p.y >= r[1] && p.x < r[2] && p.y < r[3] {
                        return code as isize;
                    }
                }
            }
        }
    }
    DefSubclassProc(h, msg, w, l)
}
