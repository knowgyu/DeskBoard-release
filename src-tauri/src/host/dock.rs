//! FR-74 다른 프로그램 창을 판에 넣고 꺼내기.
//! 창 끌기 시작·끝과 앞으로 나온 창 신호(WinEvent)만 받는다. 키보드·마우스 훅과 화면 캡처는 쓰지 않는다(FR-14).
//! 작은 화면은 DWM 썸네일이라 내용이 DeskBoard로 들어오지 않는다. 넣은 창은 진짜 창이라, 어떤 경우에도 되돌려야 한다:
//! 옮기기 전에 원래 자리를 파일에 적고, 지킴이 프로세스와 다음 실행이 그 파일로 되돌린다.
use super::store::{Result, ERR};
use crate::core::aim::{Aim, HINT};
use serde_json::{json, Value as V};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
    Graphics::{Dwm::*, Gdi::*},
    System::Threading::*,
    UI::{Accessibility::*, WindowsAndMessaging::*},
};

const QUIET: u32 = SWP_NOACTIVATE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Box4 { x: i32, y: i32, w: i32, h: i32 }
impl Box4 {
    fn of(r: RECT) -> Self { Self { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top } }
    fn shared(&self, o: &Box4) -> i64 {
        let w = (self.x + self.w).min(o.x + o.w) - self.x.max(o.x);
        let h = (self.y + self.h).min(o.y + o.h) - self.y.max(o.y);
        if w <= 0 || h <= 0 { 0 } else { w as i64 * h as i64 }
    }
}
struct Held { hwnd: isize, pid: u32, born: u64, home: Box4, title: String, size: (i32, i32), thumbs: Vec<isize>, out: bool, shown: Vec<V> }
struct State {
    app: AppHandle,
    file: PathBuf,
    held: Vec<Held>,
    hooks: Vec<isize>,
    moving: isize,
    before: Box4,
    zoomed: bool,
    since: Instant,
    aim: Aim,
    /// 창을 끌고 있어 판의 상단 고정을 잠깐 풀어 두었다.
    lowered: bool,
    open: bool,
    pill: isize,
    drag_timer: usize,
    watch_timer: usize,
    guarded: bool,
}
// 창 신호와 타이머는 모두 주 스레드에서 온다.
thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    /// 안내에 그릴 만큼 0~1. 그리기는 STATE를 빌린 동안에도 불려 따로 둔다.
    static FILL: Cell<f32> = const { Cell::new(0.) };
}
fn with<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

fn rect(h: isize) -> Box4 {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetWindowRect(h as HWND, &mut r) };
    Box4::of(r)
}
fn pid_of(h: isize) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h as HWND, &mut p) };
    p
}
fn born(pid: u32) -> u64 {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() { return 0 }
        let mut t = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 4];
        let [a, b, c, d] = &mut t;
        let ok = GetProcessTimes(p, a, b, c, d);
        CloseHandle(p);
        if ok == 0 { 0 } else { (t[0].dwHighDateTime as u64) << 32 | t[0].dwLowDateTime as u64 }
    }
}
fn title(h: isize) -> String {
    let mut b = [0u16; 256];
    let n = unsafe { GetWindowTextW(h as HWND, b.as_mut_ptr(), 256) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}
/// 창 번호는 다시 쓰일 수 있다. 프로그램과 시작 시각까지 같아야 우리가 넣은 창이다.
fn same(h: isize, pid: u32, at: u64) -> bool {
    unsafe { IsWindow(h as HWND) != 0 && pid_of(h) == pid && born(pid) == at }
}
fn monitors() -> Vec<Box4> {
    unsafe extern "system" fn each(_: HMONITOR, _: HDC, r: *mut RECT, l: LPARAM) -> i32 {
        (*(l as *mut Vec<Box4>)).push(Box4::of(*r));
        1
    }
    let mut v: Vec<Box4> = vec![];
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(each), &mut v as *mut _ as LPARAM) };
    v
}
/// 이 자리의 창이 놓이는 모니터의 배율. 걸쳐 있으면 Windows처럼 많이 걸친 쪽이다.
fn dpi(b: Box4) -> u32 {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let r = RECT { left: b.x, top: b.y, right: b.x + b.w, bottom: b.y + b.h };
    let (mut x, mut y) = (0, 0);
    unsafe { GetDpiForMonitor(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut x, &mut y) };
    if x == 0 { 96 } else { x }
}
/// 배율이 다른 모니터에 꺼내도 눈에 보이는 크기가 같게 픽셀 수를 바꾼다.
fn resized(b: Box4, from: u32, to: u32) -> Box4 {
    let k = |n: i32| (n as f64 * to as f64 / from as f64).round() as i32;
    Box4 { w: k(b.w), h: k(b.h), ..b }
}
/// 화면 구석에 2픽셀만 걸치는 자리. 완전히 밖이면 브라우저가 그리기를 멈춘다.
/// 옆 모니터에 창이 드러나지 않는 구석을 고르고, 같으면 지금 있는 모니터를 쓴다(배율이 바뀌지 않게).
fn corner(all: &[Box4], now: Box4) -> (i32, i32) {
    let mut best = (i64::MAX, i64::MAX, (now.x, now.y));
    for m in all {
        for (x, y) in [
            (m.x + m.w - 2, m.y + m.h - 2),
            (m.x + 2 - now.w, m.y + m.h - 2),
            (m.x + m.w - 2, m.y + 2 - now.h),
            (m.x + 2 - now.w, m.y + 2 - now.h),
        ] {
            let b = Box4 { x, y, ..now };
            let seen: i64 = all.iter().map(|o| o.shared(&b)).sum();
            let key = (seen, -m.shared(&now), (x, y));
            if (key.0, key.1) < (best.0, best.1) { best = key }
        }
    }
    best.2
}
fn park(h: isize) -> bool {
    let (x, y) = corner(&monitors(), rect(h));
    unsafe { SetWindowPos(h as HWND, HWND_BOTTOM, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) != 0 }
}
/// 원래 자리로. 그 모니터가 없어졌으면 첫 모니터 안으로 데려온다.
fn back(h: isize, mut to: Box4) {
    let all = monitors();
    if !all.iter().any(|m| m.shared(&to) > 2000) {
        if let Some(m) = all.first() { to.x = m.x + 40; to.y = m.y + 40 }
    }
    unsafe {
        if IsIconic(h as HWND) != 0 { ShowWindowAsync(h as HWND, SW_SHOWNOACTIVATE); }
        // 배율이 다른 모니터로 가면 창이 스스로 크기를 바꾼다. 한 번 더 맞춘다.
        for _ in 0..2 { SetWindowPos(h as HWND, null_mut(), to.x, to.y, to.w, to.h, QUIET); }
    }
}
fn save(file: &Path, held: &[Held]) -> bool {
    let v: Vec<V> = held.iter().map(|h| json!([h.hwnd, h.pid, h.born, h.home.x, h.home.y, h.home.w, h.home.h])).collect();
    super::store::atomic(file, json!(v).to_string().as_bytes()).is_ok()
}
/// 적어 둔 창을 모두 되돌린다. 지킴이와 다음 실행이 부른다.
fn rescue(file: &Path) {
    let Ok(v) = super::store::read(file) else { return };
    for a in v.as_array().into_iter().flatten() {
        let n = |i: usize| a[i].as_i64().unwrap_or(0);
        let h = n(0) as isize;
        if same(h, n(1) as u32, a[2].as_u64().unwrap_or(1)) {
            back(h, Box4 { x: n(3) as i32, y: n(4) as i32, w: n(5) as i32, h: n(6) as i32 });
        }
    }
    let _ = std::fs::remove_file(file);
}
/// `deskboard.exe --dock-guard <pid> <파일>`: DeskBoard가 갑자기 꺼지면 넣어 둔 창을 되돌린다.
pub fn guard() -> bool {
    let a: Vec<_> = std::env::args_os().collect();
    if a.len() != 4 || a[1] != "--dock-guard" { return false }
    let pid = a[2].to_string_lossy().parse().unwrap_or(0);
    unsafe {
        // 앱과 같은 배율 기준이어야 적어 둔 자리와 크기가 그대로 맞는다.
        use windows_sys::Win32::UI::HiDpi::*;
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let p = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !p.is_null() { WaitForSingleObject(p, INFINITE); CloseHandle(p); }
    }
    rescue(Path::new(&a[3]));
    true
}

/// 커서 자리에서 끌고 있는 창 바로 아래가 판인가. 판이 다른 창에 가려 있으면 받지 않는다.
fn board_under(board: isize, moving: isize, at: POINT) -> bool {
    struct Look { board: isize, moving: isize, at: POINT, hit: bool }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> i32 {
        let k = &mut *(l as *mut Look);
        let id = h as isize;
        if id == k.moving || IsWindowVisible(h) == 0 || IsIconic(h) != 0 { return 1 }
        let mut cloak = 0u32;
        DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut cloak as *mut _ as _, 4);
        if cloak != 0 || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0 { return 1 }
        let r = rect(id);
        if k.at.x < r.x || k.at.y < r.y || k.at.x >= r.x + r.w || k.at.y >= r.y + r.h { return 1 }
        k.hit = id == k.board;
        0
    }
    let mut k = Look { board, moving, at, hit: false };
    unsafe { EnumWindows(Some(each), &mut k as *mut _ as LPARAM) };
    k.hit
}
fn board(app: &AppHandle) -> isize {
    app.get_webview_window("board").and_then(|w| w.hwnd().ok()).map_or(0, |h| h.0 as isize)
}
fn scale(app: &AppHandle) -> f64 {
    app.get_webview_window("board").and_then(|w| w.scale_factor().ok()).unwrap_or(1.)
}
fn cursor(app: &AppHandle) -> POINT {
    // 시험: 진짜 마우스를 움직이지 않게 파일에 적힌 자리(판 안쪽 픽셀)를 커서로 본다.
    if let Some(p) = test_file(app).and_then(|f| std::fs::read_to_string(f).ok()) {
        let mut n = p.split_whitespace().filter_map(|v| v.parse().ok());
        if let (Some(x), Some(y)) = (n.next(), n.next()) {
            let mut p = POINT { x, y };
            unsafe { ClientToScreen(board(app) as HWND, &mut p) };
            return p;
        }
    }
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    p
}
fn test_file(app: &AppHandle) -> Option<PathBuf> {
    app.state::<super::probe::Probe>().0.as_ref()?;
    std::env::var_os("DESK_TEST_CURSOR").map(PathBuf::from)
}
/// 넣지 않을 창이면 Some. 빈 글이면 조용히 지나간다.
fn refuse(s: &State, h: isize) -> Option<&'static str> {
    let w = h as HWND;
    unsafe {
        if GetAncestor(w, GA_ROOT) != w || IsWindowVisible(w) == 0 || s.held.iter().any(|x| x.hwnd == h) { return Some("") }
        if GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 { return Some("") }
        let mut cloak = 0u32;
        DwmGetWindowAttribute(w, DWMWA_CLOAKED as u32, &mut cloak as *mut _ as _, 4);
        if cloak != 0 { return Some("") }
        if IsHungAppWindow(w) != 0 { return Some("응답이 없는 창이라 넣지 않았어요") }
    }
    if born(pid_of(h)) == 0 { return Some("이 창은 넣을 수 없어요") }
    None
}
fn list(s: &State) -> V {
    json!(s.held.iter().map(|h| json!({"id": h.hwnd.to_string(), "title": h.title, "w": h.size.0, "h": h.size.1})).collect::<Vec<_>>())
}

unsafe extern "system" fn pill_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m != WM_PAINT { return DefWindowProcW(h, m, w, l) }
    let mut p: PAINTSTRUCT = std::mem::zeroed();
    let screen = BeginPaint(h, &mut p);
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(h, &mut r);
    // 막대가 차오르는 동안 깜빡이지 않게 다 그린 뒤 한 번에 옮긴다.
    let dc = CreateCompatibleDC(screen);
    let sheet = CreateCompatibleBitmap(screen, r.right, r.bottom);
    let blank = SelectObject(dc, sheet);
    let fill = FILL.get();
    for (color, right) in [(0x00503F38, r.right), (0x00ED6F2F, (r.right as f32 * fill) as i32)] {
        let b = CreateSolidBrush(color);
        FillRect(dc, &RECT { right, ..r }, b);
        DeleteObject(b);
    }
    let face: Vec<u16> = "Malgun Gothic\0".encode_utf16().collect();
    let f = CreateFontW(-(r.bottom * 4 / 10), 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
    let old = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, 0x00FFFFFF);
    let t: Vec<u16> = if fill < 1. { "잠깐 멈추면 보드에 들어가요" } else { "놓으면 보드에 들어가요" }.encode_utf16().collect();
    DrawTextW(dc, t.as_ptr(), t.len() as i32, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    SelectObject(dc, old);
    DeleteObject(f);
    BitBlt(screen, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, blank);
    DeleteObject(sheet);
    DeleteDC(dc);
    EndPaint(h, &p);
    0
}
/// 끌고 있는 창이 판을 덮으므로 안내는 맨 위 작은 창으로 커서 옆에 띄운다.
fn pill(s: &mut State, at: Option<POINT>) {
    let Some(p) = at else {
        if s.pill != 0 { unsafe { ShowWindow(s.pill as HWND, SW_HIDE) }; }
        return;
    };
    unsafe {
        if s.pill == 0 {
            let name: Vec<u16> = "DeskBoardDockHint\0".encode_utf16().collect();
            let mut c: WNDCLASSW = std::mem::zeroed();
            c.lpfnWndProc = Some(pill_proc);
            c.lpszClassName = name.as_ptr();
            RegisterClassW(&c);
            s.pill = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                name.as_ptr(), null(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), null_mut(), null(),
            ) as isize;
            DwmSetWindowAttribute(s.pill as HWND, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &2i32 as *const _ as _, 4);
        }
        let k = scale(&s.app);
        let n = |v: f64| (v * k) as i32;
        SetWindowPos(s.pill as HWND, HWND_TOPMOST, p.x + n(16.), p.y + n(20.), n(212.), n(36.), SWP_NOACTIVATE | SWP_SHOWWINDOW);
        InvalidateRect(s.pill as HWND, null(), 0);
    }
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, ev: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    let h = h as isize;
    match ev {
        EVENT_SYSTEM_MOVESIZESTART => {
            with(|s| {
                if !s.open || s.held.iter().any(|x| x.hwnd == h) { return }
                s.moving = h;
                s.before = rect(h);
                s.zoomed = IsZoomed(h as HWND) != 0;
                let c = cursor(&s.app);
                s.since = Instant::now();
                s.aim = Aim::new((c.x, c.y), 0);
                if s.drag_timer == 0 { s.drag_timer = SetTimer(null_mut(), 0, 16, Some(on_drag)) }
            });
        }
        EVENT_SYSTEM_MOVESIZEEND => {
            let put = with(|s| {
                if s.moving != h { return None }
                if s.drag_timer != 0 { KillTimer(null_mut(), s.drag_timer); s.drag_timer = 0 }
                pill(s, None);
                let at = cursor(&s.app);
                let put = aimed(s, at) >= 1.;
                let done = put.then(|| (s.app.clone(), hold(s, h), at));
                lower(s, false);
                s.moving = 0;
                done
            }).flatten();
            if let Some((app, r, at)) = put { placed(&app, h, r, at) }
        }
        // 작업 표시줄이나 Alt+Tab으로 고르면 쓰려는 것이다. 저절로 꺼낸다.
        EVENT_SYSTEM_FOREGROUND => {
            let home = with(|s| s.held.iter().find(|x| x.hwnd == h && !x.out).map(|x| x.home)).flatten();
            if let Some(to) = home { release(h, to, false) }
        }
        _ => {}
    }
}
fn topmost(h: isize) -> bool {
    unsafe { GetWindowLongW(h as HWND, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 }
}
/// 상단 고정한 판 위로 창을 끌면 창이 판 뒤로 숨는다. 판 위에 있는 동안만 고정을 풀고 창을 앞에 두고, 벗어나거나 놓으면 다시 고정한다.
fn lower(s: &mut State, on: bool) {
    let b = board(&s.app);
    if on == s.lowered || (on && (!topmost(b) || topmost(s.moving))) { return }
    let stay = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    unsafe {
        // 고정만 풀어 다른 창들보다는 위에 두고, 끄는 창만 그 위로 올린다.
        SetWindowPos(b as HWND, if on { HWND_NOTOPMOST } else { HWND_TOPMOST }, 0, 0, 0, 0, stay);
        if on { SetWindowPos(s.moving as HWND, HWND_TOP, 0, 0, 0, 0, stay | SWP_ASYNCWINDOWPOS); }
    }
    s.lowered = on;
}
/// 고정한 판에 창이 가리지 않게, 커서가 판 옆에 있으면 창도 그 옆으로 비킨다.
fn beside(to: Box4, board: Box4, cx: i32) -> Box4 {
    if board.shared(&to) == 0 { return to }
    if cx < board.x { return Box4 { x: board.x - to.w, ..to } }
    if cx >= board.x + board.w { return Box4 { x: board.x + board.w, ..to } }
    to
}
/// 끌고 있는 창을 판에 넣을 만큼 머물렀는지 0~1. 넣을 수 없는 자리나 창이면 0.
fn aimed(s: &mut State, c: POINT) -> f32 {
    let slack = (14. * scale(&s.app)) as i32;
    let fill = s.aim.step((c.x, c.y), s.since.elapsed().as_millis() as u64, slack);
    // 고정한 판에 그냥 놓으면 창이 판 뒤로 사라진다. 그래서 기다리지 않고 놓는 대로 넣는다.
    if fill < HINT && !s.lowered { return 0. }
    // 가장자리를 끌어 크기를 바꾸는 중이면 넣지 않는다.
    let now = rect(s.moving);
    let sized = !s.zoomed && (now.w - s.before.w).abs() + (now.h - s.before.h).abs() > 40 && (now.x, now.y) == (s.before.x, s.before.y);
    if sized || refuse(s, s.moving) == Some("") || !board_under(board(&s.app), s.moving, c) { 0. } else if s.lowered { 1. } else { fill }
}
unsafe extern "system" fn on_drag(_: HWND, _: u32, _: usize, _: u32) {
    with(|s| {
        if s.moving == 0 { return }
        if IsWindow(s.moving as HWND) == 0 {
            // 끌던 창이 닫히면 끝 신호가 오지 않는다.
            s.moving = 0;
            KillTimer(null_mut(), s.drag_timer);
            s.drag_timer = 0;
            pill(s, None);
            return lower(s, false);
        }
        let c = cursor(&s.app);
        let over = board_under(board(&s.app), s.moving, c);
        lower(s, over);
        let fill = aimed(s, c);
        FILL.set(fill);
        pill(s, (fill > 0.).then_some(c));
        // 놓은 뒤에 켜면 그만큼 늦게 들어간다.
        if fill >= 1. { ensure_guard(s); }
    });
}
/// 갑자기 꺼질 때 창을 되돌릴 지킴이. 한 번만 띄운다.
fn ensure_guard(s: &mut State) -> bool {
    if !s.guarded {
        s.guarded = std::env::current_exe().ok().is_some_and(|exe| {
            std::process::Command::new(exe).arg("--dock-guard").arg(std::process::id().to_string()).arg(&s.file).spawn().is_ok()
        });
    }
    s.guarded
}
fn hold(s: &mut State, h: isize) -> std::result::Result<(), &'static str> {
    if let Some(no) = refuse(s, h) { return Err(no) }
    let now = rect(h);
    // 최대화한 창은 끄는 순간 줄어든다. 그때는 지금 크기를 원래 크기로 본다.
    let home = if s.zoomed || s.before.w < 50 { now } else { s.before };
    let pid = pid_of(h);
    s.held.push(Held { hwnd: h, pid, born: born(pid), home, title: title(h), size: (now.w, now.h), thumbs: vec![], out: false, shown: vec![] });
    // 적어 두지 못하거나 지킴이가 없으면 옮기지 않는다.
    if !ensure_guard(s) || !save(&s.file, &s.held) || !park(h) {
        s.held.pop();
        save(&s.file, &s.held);
        // 관리자 권한으로 켠 창은 Windows가 옮기지 못하게 막는다.
        return Err("이 창은 넣을 수 없어요 · 관리자 권한으로 켠 창일 수 있어요");
    }
    if s.watch_timer == 0 { s.watch_timer = unsafe { SetTimer(null_mut(), 0, 700, Some(on_watch)) } }
    Ok(())
}
fn placed(app: &AppHandle, h: isize, r: std::result::Result<(), &'static str>, at: POINT) {
    match r {
        Err("") => {}
        Err(why) => { let _ = app.emit("dock_said", why); }
        Ok(()) => {
            let mut p = at;
            unsafe { ScreenToClient(board(app) as HWND, &mut p) };
            let _ = app.emit("docked", json!({"id": h.to_string(), "x": p.x, "y": p.y}));
            tell(app);
            // 넣은 창이 계속 앞 창이면 작업 표시줄에서 골라도 신호가 오지 않는다.
            if let Some(w) = app.get_webview_window("board") { let _ = w.set_focus(); }
        }
    }
}
fn tell(app: &AppHandle) {
    if let Some(v) = with(|s| list(s)) { let _ = app.emit("docks", v); }
}
fn drop_thumbs(h: &mut Held) {
    h.shown.clear();
    for t in h.thumbs.drain(..) { unsafe { DwmUnregisterThumbnail(t) }; }
}
fn release(h: isize, to: Box4, front: bool) {
    let app = with(|s| {
        let i = s.held.iter().position(|x| x.hwnd == h)?;
        let mut x = s.held.remove(i);
        drop_thumbs(&mut x);
        if same(h, x.pid, x.born) {
            back(h, to);
            unsafe {
                SetWindowPos(h as HWND, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
                if front { SetForegroundWindow(h as HWND); }
            }
        }
        // 되돌린 다음에 지운다. 그 사이 꺼져도 한 번 더 되돌릴 뿐이다.
        save(&s.file, &s.held);
        if s.held.is_empty() && s.watch_timer != 0 { unsafe { KillTimer(null_mut(), s.watch_timer) }; s.watch_timer = 0 }
        Some(s.app.clone())
    }).flatten();
    if let Some(app) = app { tell(&app) }
}
/// 판을 트레이로 닫거나 끌 때, 설정을 끌 때. 주 스레드에서 부른다.
pub fn release_all() {
    for (h, to) in with(|s| s.held.iter().map(|x| (x.hwnd, x.home)).collect::<Vec<_>>()).unwrap_or_default() { release(h, to, false) }
}
/// 넣어 둔 창이 스스로 닫히거나, 이름이나 크기가 바뀌거나, 모니터 구성이 바뀌었는지 본다. 넣은 창이 있을 때만 돈다.
unsafe extern "system" fn on_watch(_: HWND, _: u32, _: usize, _: u32) {
    let app = with(|s| {
        let mut changed = false;
        let n = s.held.len();
        s.held.retain_mut(|x| { let ok = same(x.hwnd, x.pid, x.born); if !ok { drop_thumbs(x) }; ok });
        if s.held.len() != n { changed = true; save(&s.file, &s.held); }
        let all = monitors();
        for x in s.held.iter_mut().filter(|x| !x.out) {
            if IsIconic(x.hwnd as HWND) != 0 { ShowWindowAsync(x.hwnd as HWND, SW_SHOWNOACTIVATE); continue }
            let r = rect(x.hwnd);
            let seen: i64 = all.iter().map(|m| m.shared(&r)).sum();
            if seen != 4 { let (a, b) = corner(&all, r); if (a, b) != (r.x, r.y) { park(x.hwnd); } }
            let t = title(x.hwnd);
            if t != x.title || (r.w, r.h) != x.size { x.title = t; x.size = (r.w, r.h); changed = true }
        }
        if s.held.is_empty() && s.watch_timer != 0 { KillTimer(null_mut(), s.watch_timer); s.watch_timer = 0 }
        changed.then(|| s.app.clone())
    }).flatten();
    if let Some(app) = app { tell(&app) }
}
/// parts: [[판 x, y, w, h (픽셀), 원본에서 자를 곳 x, y, w, h (0~1)]]. 메모나 패널에 가린 곳은 빠져서 온다.
fn draw(app: &AppHandle, x: &mut Held, parts: &[V]) {
    let dst = board(app) as HWND;
    x.shown.clear();
    unsafe {
        while x.thumbs.len() > parts.len() { DwmUnregisterThumbnail(x.thumbs.pop().unwrap()); }
        while x.thumbs.len() < parts.len() {
            let mut t = 0;
            if DwmRegisterThumbnail(dst, x.hwnd as HWND, &mut t) != 0 { return }
            x.thumbs.push(t);
        }
        for (t, p) in x.thumbs.iter().zip(parts) {
            let n = |i: usize| p[i].as_f64().unwrap_or(0.);
            let mut z = SIZE { cx: 0, cy: 0 };
            DwmQueryThumbnailSourceSize(*t, &mut z);
            let (sw, sh) = (z.cx as f64, z.cy as f64);
            let r = |x: f64, y: f64, w: f64, h: f64| RECT { left: x.round() as i32, top: y.round() as i32, right: (x + w).round() as i32, bottom: (y + h).round() as i32 };
            let set = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: r(n(0), n(1), n(2), n(3)),
                rcSource: r(n(4) * sw, n(5) * sh, n(6) * sw, n(7) * sh),
                opacity: 255,
                fVisible: 1,
                fSourceClientAreaOnly: 0,
            };
            if DwmUpdateThumbnailProperties(*t, &set) == 0 { x.shown.push(p.clone()) }
        }
    }
}
fn act(app: &AppHandle, op: &str, v: &V) -> V {
    let id: isize = v["id"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0);
    // 끌어 낸 창의 자리: 카드에서 잡은 곳(0~1)이 커서 아래에 오게 한다.
    let at = |s: &State| s.held.iter().find(|x| x.hwnd == id).map(|x| {
        let c = cursor(&s.app);
        let g = v["grab"].as_f64().unwrap_or(0.5).clamp(0., 1.);
        let b = board(&s.app);
        let put = |size: Box4| {
            let to = Box4 { x: c.x - (size.w as f64 * g) as i32, y: c.y - 14, ..size };
            if topmost(b) { beside(to, rect(b), c.x) } else { to }
        };
        put(resized(x.home, dpi(x.home), dpi(put(x.home))))
    });
    match op {
        // 시험: 화면이 잠겨 픽셀을 못 볼 때 Windows가 받아들인 네모로 확인한다.
        "shown" => return json!(with(|s| s.held.iter().map(|x| (x.hwnd.to_string(), json!(x.shown))).collect::<serde_json::Map<_, _>>())),
        "open" => { with(|s| s.open = v["open"] == true); }
        "layout" => {
            with(|s| for x in s.held.iter_mut() {
                let parts = if x.out { &V::Null } else { &v["tiles"][x.hwnd.to_string()] };
                draw(app, x, parts.as_array().map_or(&[], Vec::as_slice));
            });
        }
        "follow" => {
            with(|s| {
                let Some(to) = at(s) else { return };
                let Some(x) = s.held.iter_mut().find(|x| x.hwnd == id) else { return };
                if !x.out {
                    x.out = true;
                    drop_thumbs(x);
                    for z in [HWND_TOPMOST, HWND_NOTOPMOST] {
                        unsafe { SetWindowPos(id as HWND, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
                    }
                }
                unsafe { SetWindowPos(id as HWND, null_mut(), to.x, to.y, to.w, to.h, QUIET) };
            });
        }
        "park" => { with(|s| if let Some(x) = s.held.iter_mut().find(|x| x.hwnd == id) { x.out = false; park(id); }); }
        "release" => if let Some(to) = with(|s| at(s)).flatten() { release(id, to, true) },
        "home" => if let Some(to) = with(|s| s.held.iter().find(|x| x.hwnd == id).map(|x| x.home)).flatten() { release(id, to, true) },
        _ => {}
    }
    with(|s| list(s)).unwrap_or(json!([]))
}
#[tauri::command]
pub async fn dock(app: AppHandle, op: String, value: V) -> Result<V> {
    // 창 신호를 처리하는 도중에 들어오면 상태를 쓸 수 없다. 버리지 않고 잠시 뒤 다시 한다.
    for _ in 0..50 {
        let (tx, rx) = std::sync::mpsc::channel();
        let (a, op, value) = (app.clone(), op.clone(), value.clone());
        app.run_on_main_thread(move || { let _ = tx.send(with(|_| ()).is_some().then(|| act(&a, &op, &value))); }).map_err(|_| ERR)?;
        if let Some(v) = rx.recv().map_err(|_| ERR)? { return Ok(v) }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(ERR.into())
}
pub fn enable(app: &AppHandle, on: bool) {
    let _ = app.run_on_main_thread(move || {
        if !on { release_all() }
        with(|s| unsafe {
            if on == !s.hooks.is_empty() { return }
            for h in s.hooks.drain(..) { UnhookWinEvent(h as _); }
            if on {
                for (a, b) in [(EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND), (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND)] {
                    let h = SetWinEventHook(a, b, null_mut(), Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
                    if !h.is_null() { s.hooks.push(h as isize) }
                }
            }
        });
    });
}
/// 데이터 폴더를 옮기면 적어 두는 곳도 바뀐다. 넣은 창은 먼저 되돌리고, 지킴이는 다음에 새로 띄운다.
pub fn moved(app: &AppHandle, root: &Path) {
    let file = root.join(".deskboard/held.json");
    let _ = app.run_on_main_thread(move || {
        release_all();
        with(|s| { save(&file, &s.held); s.file = file; s.guarded = false });
    });
}
pub fn init(app: &AppHandle, root: &Path, on: bool) {
    let file = root.join(".deskboard/held.json");
    rescue(&file);
    STATE.with(|s| *s.borrow_mut() = Some(State {
        app: app.clone(), file, held: vec![], hooks: vec![], moving: 0, before: Box4 { x: 0, y: 0, w: 0, h: 0 }, zoomed: false,
        since: Instant::now(), aim: Aim::default(), lowered: false, open: false, pill: 0, drag_timer: 0, watch_timer: 0, guarded: false,
    }));
    // 시험용 앱이 사용자가 끄는 창을 받지 않게 한다.
    if app.state::<super::probe::Probe>().0.is_none() || test_file(app).is_some() { enable(app, on) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const W: Box4 = Box4 { x: 100, y: 100, w: 900, h: 600 };
    #[test]
    fn fr74_taken_out_window_stays_clear_of_a_pinned_board() {
        let board = Box4 { x: 1920, y: 0, w: 1920, h: 1080 };
        assert_eq!(beside(Box4 { x: 1500, ..W }, board, 1900), Box4 { x: 1020, ..W });
        assert_eq!(beside(Box4 { x: 3500, ..W }, board, 3900), Box4 { x: 3840, ..W });
        assert_eq!(beside(W, board, 500), W);
        // 판 위아래로 뺄 때는 옆으로 밀지 않는다.
        assert_eq!(beside(Box4 { x: 2000, ..W }, board, 2400), Box4 { x: 2000, ..W });
    }
    #[test]
    fn fr74_size_follows_the_scale_of_the_monitor() {
        let size = |from, to| { let b = resized(Box4 { x: 0, y: 0, w: 1200, h: 900 }, from, to); (b.w, b.h) };
        assert_eq!(size(144, 96), (800, 600));
        assert_eq!(size(96, 144), (1800, 1350));
        assert_eq!(size(144, 144), (1200, 900));
    }
    #[test]
    fn fr74_parks_where_no_monitor_shows_it() {
        let one = [Box4 { x: 0, y: 0, w: 1920, h: 1080 }];
        let row = [one[0], Box4 { x: 1920, y: 0, w: 1920, h: 1080 }, Box4 { x: -1920, y: 0, w: 1920, h: 1080 }];
        let stack = [one[0], Box4 { x: 0, y: 1080, w: 1920, h: 1080 }];
        for all in [&one[..], &row, &stack] {
            let (x, y) = corner(all, W);
            let b = Box4 { x, y, ..W };
            assert_eq!(all.iter().map(|m| m.shared(&b)).sum::<i64>(), 4, "{all:?}");
        }
        assert_eq!(corner(&one, W), (1918, 1078));
    }
}
