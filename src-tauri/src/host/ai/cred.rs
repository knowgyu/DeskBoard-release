//! 키는 Windows 자격 증명 관리자에만 둔다(FR-58).
use windows_sys::Win32::Security::Credentials::*;
pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
/// 저장할 자리 이름.
pub const CRED: &str = "DeskBoard/ai-api";
pub fn put(target: &str, secret: &str) -> bool {
    let mut name = wide(target);
    let mut user = wide("DeskBoard");
    let mut blob = secret.as_bytes().to_vec();
    let c = CREDENTIALW {
        Flags: 0,
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        Comment: std::ptr::null_mut(),
        LastWritten: unsafe { std::mem::zeroed() },
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: std::ptr::null_mut(),
        TargetAlias: std::ptr::null_mut(),
        UserName: user.as_mut_ptr(),
    };
    let ok = unsafe { CredWriteW(&c, 0) } != 0;
    blob.fill(0);
    ok
}
pub fn get(target: &str) -> Option<String> {
    if super::config::isolated() { return None; }
    let name = wide(target);
    let mut p: *mut CREDENTIALW = std::ptr::null_mut();
    if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) } == 0 {
        return None;
    }
    let s = unsafe {
        let c = &*p;
        let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
        let s = String::from_utf8(bytes.to_vec()).ok();
        CredFree(p as *const _);
        s
    };
    s.filter(|s| !s.is_empty())
}
pub fn delete(target: &str) {
    let name = wide(target);
    unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) };
}
