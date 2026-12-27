//! FR-73: PowerPoint slides through plain Ctrl+V / Ctrl+C. The clipboard is read only on an
//! explicit paste. Office's process-local pointer formats are never kept, only the
//! "Slides Package" (a self-contained OOXML zip) and its PNG preview.
use super::store::{hash_bytes, read, Attach, Result, Store, ERR};
use crate::{commands::Db, core::layout::valid_day, core::slide};
use serde_json::Value;
use std::{ptr, time::Duration};
use tauri::WebviewWindow;
use windows_sys::Win32::{
    Foundation::{GlobalFree, HGLOBAL},
    System::{DataExchange::*, Memory::*},
};

const PACKAGE: &str = "PowerPoint 14.0 Slides Package";
const LIMIT: usize = 64 << 20;
const CF_DIB: u32 = 8;
const CF_HDROP: u32 = 15;
const CLIP: &str = "클립보드를 사용할 수 없어요. 다시 시도해 주세요.";
const FILE: &str = "슬라이드 원본을 확인할 수 없어요. 메뉴에서 이미지로 복사해 주세요.";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// How long to wait for another app to let go of the clipboard.
const WAIT: Duration = Duration::from_millis(2000);

fn format(name: &str) -> Result<u32> {
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    match unsafe { RegisterClipboardFormatW(wide.as_ptr()) } {
        0 => Err(CLIP.into()),
        id => Ok(id),
    }
}
struct Clipboard;
impl Clipboard {
    fn open(window: &WebviewWindow) -> Result<Self> {
        Self::open_as(window.hwnd().map_err(|_| CLIP)?.0 as _, WAIT)
    }
    fn open_as(hwnd: windows_sys::Win32::Foundation::HWND, wait: Duration) -> Result<Self> {
        // Another app (the one that just copied, a clipboard manager, remote desktop) may hold
        // the clipboard for a while. Callers run off the main thread, so waiting is fine.
        let start = std::time::Instant::now();
        loop {
            if unsafe { OpenClipboard(hwnd) } != 0 {
                return Ok(Self);
            }
            if start.elapsed() >= wait {
                return Err(CLIP.into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn read(&self, fmt: u32) -> Option<Vec<u8>> {
        // Only registered HGLOBAL byte formats, copied before closing the clipboard.
        unsafe {
            let h = GetClipboardData(fmt);
            if h.is_null() {
                return None;
            }
            let n = GlobalSize(h);
            if !(1..=LIMIT).contains(&n) {
                return None;
            }
            let p = GlobalLock(h);
            if p.is_null() {
                return None;
            }
            let data = std::slice::from_raw_parts(p.cast::<u8>(), n).to_vec();
            GlobalUnlock(h);
            Some(data)
        }
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}
struct Data(HGLOBAL);
impl Data {
    fn new(bytes: &[u8]) -> Result<Self> {
        unsafe {
            let mem = Self(GlobalAlloc(GMEM_MOVEABLE, bytes.len()));
            if mem.0.is_null() {
                return Err(CLIP.into());
            }
            let p = GlobalLock(mem.0);
            if p.is_null() {
                return Err(CLIP.into());
            }
            ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast(), bytes.len());
            GlobalUnlock(mem.0);
            Ok(mem)
        }
    }
    fn publish(mut self, fmt: u32, _: &Clipboard) -> Result<()> {
        if unsafe { SetClipboardData(fmt, self.0) }.is_null() {
            return Err(CLIP.into());
        }
        self.0 = ptr::null_mut(); // Ownership transferred to Windows.
        Ok(())
    }
}
impl Drop for Data {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                GlobalFree(self.0);
            }
        }
    }
}
/// PNG → CF_DIB (32-bit, bottom-up) over white, for apps that only take bitmaps (messengers).
fn dib(png: &[u8]) -> Option<Vec<u8>> {
    let img = tauri::image::Image::from_bytes(png).ok()?;
    let (w, h) = (img.width() as usize, img.height() as usize);
    let rgba = img.rgba();
    if w == 0 || h == 0 || rgba.len() != w * h * 4 {
        return None;
    }
    let mut out = Vec::with_capacity(40 + rgba.len());
    for v in [40u32, w as u32, h as u32] {
        out.extend(v.to_le_bytes());
    }
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    for v in [0u32, (w * h * 4) as u32, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    for row in rgba.chunks_exact(w * 4).rev() {
        for p in row.chunks_exact(4) {
            let a = p[3] as u32;
            let over = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
            out.extend([over(p[2]), over(p[1]), over(p[0]), 255]);
        }
    }
    Some(out)
}
/// The stored package and preview of a slide memo, checked against the hash in the board.
fn stored(s: &Store, id: &str, day: Option<String>) -> Result<(Vec<u8>, Vec<u8>)> {
    let past;
    let m = match day.filter(|d| d != &s.day && valid_day(d)) {
        Some(d) => {
            past = read(s.dir(&d).join("board.json"))?;
            past["memos"]
                .as_array()
                .ok_or(ERR)?
                .iter()
                .find(|m| m["id"] == id)
                .ok_or(ERR)?
        }
        None => s.item(id)?,
    };
    s.path(m)?; // validates id and home
    let dir = s.dir(m["home"].as_str().ok_or(ERR)?).join("images");
    let hash = m["slide"].as_str().ok_or(FILE)?;
    let file = |name: String| -> Result<Vec<u8>> {
        let path = dir.join(name);
        if path.metadata().map_err(|_| FILE)?.len() > LIMIT as u64 {
            return Err(FILE.into());
        }
        std::fs::read(path).map_err(|_| FILE.into())
    };
    let package = file(format!("{id}.pptclip"))?;
    let png = file(format!("{id}-1.png"))?;
    if hash_bytes(&package) != hash || slide::count(&package) == 0 || !png.starts_with(PNG) {
        return Err(FILE.into());
    }
    Ok((package, png))
}

/// The package and PNG on the clipboard, or None when they are not PowerPoint slides.
fn read_slides(window: &WebviewWindow) -> Result<Option<(Vec<u8>, Vec<u8>)>> {
    let fmt = format(PACKAGE)?;
    if unsafe { IsClipboardFormatAvailable(fmt) } == 0 {
        return Ok(None);
    }
    let clip = Clipboard::open(window)?;
    let package = clip.read(fmt);
    let png = clip.read(format("PNG")?);
    Ok(package.zip(png))
}
/// Paths in a CF_HDROP block: DROPFILES (offset, point, flags), then a double-NUL list of UTF-16 names.
fn dropped(b: &[u8]) -> Vec<String> {
    let word = |i: usize| b.get(i..i + 4).map(|w| u32::from_le_bytes(w.try_into().unwrap()));
    let (Some(at), Some(1..)) = (word(0), word(16)) else { return vec![] };
    let wide: Vec<u16> = b.get(at as usize..).unwrap_or_default().chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    wide.split(|c| *c == 0).take_while(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
}
/// Ctrl+V on the board: files copied in Explorer, handled like dropped files.
#[tauri::command]
pub async fn clipboard_files(window: WebviewWindow) -> Result<Vec<String>> {
    blocking(move || {
        if unsafe { IsClipboardFormatAvailable(CF_HDROP) } == 0 {
            return Ok(vec![]);
        }
        Ok(Clipboard::open(&window)?.read(CF_HDROP).map(|b| dropped(&b)).unwrap_or_default())
    })
    .await
}
/// Runs clipboard work on a blocking thread: waiting for the clipboard must not stall the UI.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|_| CLIP.to_owned())?
}

/// Ctrl+V on the board: a slide memo if PowerPoint slides are on the clipboard, else None.
#[tauri::command]
pub async fn paste_slide(window: WebviewWindow, db: Db<'_>, at: Value) -> Result<Option<Value>> {
    let Some((package, png)) = blocking(move || read_slides(&window)).await? else {
        return Ok(None);
    };
    let n = slide::count(&package);
    if n == 0 || !png.starts_with(PNG) {
        return Ok(None);
    }
    let mut s = db.lock().map_err(|_| ERR)?;
    s.insert(at, "image", Value::Null, None, Some(Attach::Slide(png, package, n)))
        .map(Some)
}

/// Ctrl+C on a slide memo: editable slides for PowerPoint, PNG and bitmap for everything else.
#[tauri::command]
pub async fn copy_slide(
    window: WebviewWindow,
    db: Db<'_>,
    id: String,
    day: Option<String>,
) -> Result<()> {
    let (raw, png) = stored(&*db.lock().map_err(|_| ERR)?, &id, day)?;
    blocking(move || publish(&window, raw, png)).await
}
fn publish(window: &WebviewWindow, raw: Vec<u8>, png: Vec<u8>) -> Result<()> {
    let package = slide::bake(&raw).unwrap_or(raw);
    let image = dib(&png);
    let parts = [
        (format(PACKAGE)?, Data::new(&package)?),
        (format("PNG")?, Data::new(&png)?),
    ];
    let bitmap = image.as_deref().map(Data::new).transpose()?;
    let clip = Clipboard::open(window)?;
    if unsafe { EmptyClipboard() } == 0 {
        return Err(CLIP.into());
    }
    for (fmt, data) in parts {
        data.publish(fmt, &clip)?;
    }
    if let Some(b) = bitmap {
        b.publish(CF_DIB, &clip)?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use crate::core::slide::tests::{package, slide};
    use serde_json::json;
    #[test]
    fn FR11_copied_file_paths() {
        let mut b = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0];
        b.extend("C:\\일\\보고서.xlsx\0D:\\b.txt\0\0쓰레기".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(dropped(&b), ["C:\\일\\보고서.xlsx", "D:\\b.txt"]);
        assert!(dropped(&b[..10]).is_empty());
        b[16] = 0;
        assert!(dropped(&b).is_empty());
        assert!(dropped(&[255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]).is_empty());
    }
    #[test]
    fn FR73_waits_for_another_app_to_release_the_clipboard() {
        // Found with tests/slides-matrix.ps1: a copy failed while another app held the
        // clipboard for 1s, because the wait was 300ms. Only opens and closes; no content changes.
        use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE};
        // Each side opens with its own message-only window, like two apps.
        fn window() -> usize {
            let class: Vec<u16> = "STATIC".encode_utf16().chain(Some(0)).collect();
            let h = unsafe {
                CreateWindowExW(0, class.as_ptr(), ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, ptr::null_mut(), ptr::null_mut(), ptr::null())
            };
            assert!(!h.is_null());
            h as usize
        }
        let (held, release) = (std::sync::mpsc::channel(), std::sync::mpsc::channel::<()>());
        let other = std::thread::spawn(move || {
            let w = window();
            let clip = Clipboard::open_as(w as _, WAIT).unwrap();
            held.0.send(()).unwrap();
            release.1.recv().unwrap();
            std::thread::sleep(Duration::from_millis(600));
            drop(clip);
            unsafe { DestroyWindow(w as _) };
        });
        held.1.recv().unwrap();
        let me = window();
        let busy = Clipboard::open_as(me as _, Duration::from_millis(100)).err();
        release.0.send(()).unwrap();
        assert_eq!(busy, Some(CLIP.to_owned()));
        let start = std::time::Instant::now();
        let clip = Clipboard::open_as(me as _, WAIT).unwrap();
        assert!(start.elapsed() >= Duration::from_millis(400));
        drop(clip);
        other.join().unwrap();
        unsafe { DestroyWindow(me as _) };
    }
    #[test]
    fn FR73_preview_becomes_bitmap_over_white() {
        let png = include_bytes!("../../icons/dark32.png");
        let d = dib(png).unwrap();
        assert_eq!(&d[..12], [40, 0, 0, 0, 32, 0, 0, 0, 32, 0, 0, 0]);
        assert_eq!(d.len(), 40 + 32 * 32 * 4);
        // Transparent corners turn white, not black.
        assert_eq!(&d[40..44], [255, 255, 255, 255]);
        assert!(dib(b"\x89PNG\r\n\x1a\nbroken").is_none());
    }
    #[test]
    fn FR73_slide_memo_survives_restart_restore_and_tampering() {
        let root = std::env::temp_dir().join(ulid::Ulid::new().to_string());
        let mut s = Store::open(root.clone()).unwrap();
        let day = s.day.clone();
        let words = "<p:sld><a:p><a:r><a:t>3분기 견적</a:t></a:r></a:p></p:sld>";
        let pkg = package(&[&slide("", ""), &slide("", ""), words]);
        let png = include_bytes!("../../icons/dark32.png").to_vec();
        let m = s
            .insert(
                json!({"x":1,"y":2}),
                "image",
                Value::Null,
                None,
                Some(Attach::Slide(png.clone(), pkg.clone(), 2)),
            )
            .unwrap();
        let id = m["id"].as_str().unwrap().to_owned();
        assert_eq!(
            (m["kind"].as_str(), m["slides"].as_u64(), m["w"].as_u64()),
            (Some("image"), Some(2), Some(360))
        );
        assert!(m["blocks"][0]["props"]["url"]
            .as_str()
            .unwrap()
            .ends_with("-1.png"));
        // Search finds the text inside the slides; the AI never gets it as a candidate.
        let hits = crate::host::index::search(&s, "견적").unwrap();
        assert_eq!((hits.len(), hits[0]["text"].as_str()), (1, Some("3분기 견적")));
        assert_eq!(crate::host::index::search(&s, "3분기 견적").unwrap().len(), 1);
        assert!(crate::host::index::candidates(&s, &["견적".into()], 9).unwrap().is_empty());
        let s = Store::open(root.clone()).unwrap();
        assert_eq!(stored(&s, &id, None).unwrap(), (pkg.clone(), png.clone()));
        // Past days read the memo from that day's board (FR-24).
        let mut s = s;
        let next =
            (day.parse::<chrono::NaiveDate>().unwrap() + chrono::Duration::days(1)).to_string();
        s.trash(&[&id], false).unwrap();
        s.trash(&[&id], true).unwrap();
        s.roll(&next, i64::MAX).unwrap();
        assert!(s.item(&id).is_err());
        assert_eq!(stored(&s, &id, Some(day.clone())).unwrap().0, pkg);
        // Backups leave images out; restoring keeps the slide next to its preview (FR-62).
        s.restore_zip(&day).unwrap();
        assert_eq!(stored(&s, &id, None).unwrap().0, pkg);
        let file = s.dir(&day).join("images").join(format!("{id}.pptclip"));
        std::fs::write(&file, b"changed").unwrap();
        assert_eq!(stored(&s, &id, None).unwrap_err(), FILE);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(stored(&s, &id, None).unwrap_err(), FILE);
        let plain = s.create(json!({"x":1,"y":2}), "text", json!("글")).unwrap();
        assert_eq!(
            stored(&s, plain["id"].as_str().unwrap(), None).unwrap_err(),
            FILE
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
