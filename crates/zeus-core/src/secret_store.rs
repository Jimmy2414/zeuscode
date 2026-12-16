//! Secrets (like a Linear API token) in the Windows Credential Manager, never in files (H-10).
//! Each one is a generic credential named `ZeusCode/<name>`, readable only by this Windows user.

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn target(name: &str) -> String {
    format!("ZeusCode/{name}")
}

/// Saves (or replaces) the secret.
#[cfg(windows)]
pub fn save(name: &str, secret: &str) -> std::io::Result<()> {
    use windows_sys::Win32::Security::Credentials::{CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC};
    let t = wide(&target(name));
    let mut blob = secret.as_bytes().to_vec();
    let mut cred: CREDENTIALW = unsafe { std::mem::zeroed() };
    cred.Type = CRED_TYPE_GENERIC;
    cred.TargetName = t.as_ptr() as *mut u16;
    cred.CredentialBlobSize = blob.len() as u32;
    cred.CredentialBlob = blob.as_mut_ptr();
    cred.Persist = CRED_PERSIST_LOCAL_MACHINE;
    // SAFETY: every pointer lives until the call returns.
    if unsafe { CredWriteW(&cred, 0) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// The secret, if it was saved.
#[cfg(windows)]
pub fn load(name: &str) -> Option<String> {
    use windows_sys::Win32::Security::Credentials::{CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC};
    let t = wide(&target(name));
    let mut p: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: CredReadW allocates the credential; it is freed with CredFree below.
    if unsafe { CredReadW(t.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) } == 0 || p.is_null() {
        return None;
    }
    let value = unsafe {
        let c = &*p;
        let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
        String::from_utf8_lossy(bytes).into_owned()
    };
    unsafe { CredFree(p as *const _) };
    Some(value)
}

/// Forgets the secret (no error if it was not there).
#[cfg(windows)]
pub fn delete(name: &str) {
    use windows_sys::Win32::Security::Credentials::{CredDeleteW, CRED_TYPE_GENERIC};
    let t = wide(&target(name));
    // SAFETY: the name lives until the call returns.
    unsafe { CredDeleteW(t.as_ptr(), CRED_TYPE_GENERIC, 0) };
}

// macOS: the login Keychain, through the system's `security` tool.
#[cfg(target_os = "macos")]
pub fn save(name: &str, secret: &str) -> std::io::Result<()> {
    let out = std::process::Command::new("security")
        .args(["add-generic-password", "-U", "-a", "zeuscode", "-s", &format!("ZeusCode/{name}"), "-w", secret])
        .output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(String::from_utf8_lossy(&out.stderr).trim().to_string()))
    }
}
#[cfg(target_os = "macos")]
pub fn load(name: &str) -> Option<String> {
    let out = std::process::Command::new("security").args(["find-generic-password", "-a", "zeuscode", "-s", &format!("ZeusCode/{name}"), "-w"]).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string()).filter(|s| !s.is_empty())
}
#[cfg(target_os = "macos")]
pub fn delete(name: &str) {
    let _ = std::process::Command::new("security").args(["delete-generic-password", "-a", "zeuscode", "-s", &format!("ZeusCode/{name}")]).output();
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn save(_: &str, _: &str) -> std::io::Result<()> {
    Err(std::io::Error::other("todavía no disponible en este sistema"))
}
#[cfg(not(any(windows, target_os = "macos")))]
pub fn load(_: &str) -> Option<String> {
    None
}
#[cfg(not(any(windows, target_os = "macos")))]
pub fn delete(_: &str) {}
