#[derive(Debug)]
pub enum Fail {
    Net,
    Timeout,
    Unreadable,
}

enum Request<'a> {
    Public,
    Api {
        key: Option<&'a str>,
        body: Option<&'a [u8]>,
    },
}
use std::ffi::c_void;
use windows_sys::Win32::Networking::WinHttp::*;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
struct H(*mut c_void);
impl Drop for H {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}
/// GET or POST JSON. Redirects are refused so a key never follows a redirect elsewhere.
pub fn request(
    url: &str,
    key: Option<&str>,
    body: Option<&[u8]>,
    timeout_ms: i32,
) -> Result<(u32, Vec<u8>), Fail> {
    exchange(url, Request::Api { key, body }, timeout_ms, 8 << 20)
}

/// One public HTTPS request. Return a redirect target for validation by the updater.
pub fn public_get(url: &str, limit: usize) -> Result<(u32, Vec<u8>), Fail> {
    exchange(url, Request::Public, 15000, limit)
}

fn exchange(
    url: &str,
    request: Request<'_>,
    timeout_ms: i32,
    limit: usize,
) -> Result<(u32, Vec<u8>), Fail> {
    let (key, body, public) = match request {
        Request::Public if url.starts_with("https://") => (None, None, true),
        Request::Public => return Err(Fail::Net),
        Request::Api { key, body } => (key, body, false),
    };
    let (secure, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(Fail::Net);
    };
    let (auth, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let path = if path.is_empty() { "/" } else { path };
    let (host, port) = match auth
        .rsplit_once(':')
        .filter(|(h, _)| !h.ends_with(']') || auth.starts_with('['))
    {
        Some((h, p)) if !p.contains(']') => (h, p.parse::<u16>().map_err(|_| Fail::Net)?),
        _ => (auth, if secure { 443 } else { 80 }),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() {
        return Err(Fail::Net);
    }
    unsafe {
        let session = H(WinHttpOpen(
            wide("DeskBoard").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(Fail::Net);
        }
        WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
        let conn = H(WinHttpConnect(session.0, wide(host).as_ptr(), port, 0));
        if conn.0.is_null() {
            return Err(Fail::Net);
        }
        let req = H(WinHttpOpenRequest(
            conn.0,
            wide(if body.is_some() { "POST" } else { "GET" }).as_ptr(),
            wide(path).as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            if secure { WINHTTP_FLAG_SECURE } else { 0 },
        ));
        if req.0.is_null() {
            return Err(Fail::Net);
        }
        let off: u32 = WINHTTP_DISABLE_REDIRECTS;
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            &off as *const u32 as *const c_void,
            4,
        ) == 0
        {
            return Err(Fail::Net);
        }
        let body = body.unwrap_or_default();
        let mut headers = if public {
            String::from("Accept: */*\r\n")
        } else {
            String::from("Content-Type: application/json\r\nAccept: application/json\r\n")
        };
        if let Some(k) = key {
            headers.push_str(&format!("Authorization: Bearer {k}\r\n"));
        }
        let h = wide(&headers);
        if WinHttpSendRequest(
            req.0,
            h.as_ptr(),
            (h.len() - 1) as u32,
            body.as_ptr() as *const c_void,
            body.len() as u32,
            body.len() as u32,
            0,
        ) == 0
            || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0
        {
            let e = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            return Err(if e == 12002 { Fail::Timeout } else { Fail::Net });
        }
        let mut status: u32 = 0;
        let mut len: u32 = 4;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut status as *mut u32 as *mut c_void,
            &mut len,
            std::ptr::null_mut(),
        );
        if public && (300..400).contains(&status) {
            let mut location = [0u16; 4096];
            let mut size = std::mem::size_of_val(&location) as u32;
            if WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_LOCATION,
                std::ptr::null(),
                location.as_mut_ptr().cast(),
                &mut size,
                std::ptr::null_mut(),
            ) == 0
            {
                return Err(Fail::Net);
            }
            return Ok((
                status,
                String::from_utf16_lossy(&location[..size as usize / 2]).into_bytes(),
            ));
        }
        let mut out = vec![];
        let mut buf = vec![0u8; 16384];
        loop {
            let mut n: u32 = 0;
            if WinHttpReadData(
                req.0,
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as u32,
                &mut n,
            ) == 0
            {
                return Err(Fail::Net);
            }
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n as usize]);
            if out.len() > limit {
                return Err(Fail::Unreadable);
            }
        }
        Ok((status, out))
    }
}
