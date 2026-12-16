//! Windows Job Object: every child ZeusCode starts goes in one job that Windows kills when
//! ZeusCode's last handle closes, so a crash never leaves `npm run dev` or a language server behind.
//! Also: re-reading PATH from the registry (a tool installed while ZeusCode runs).

use std::sync::OnceLock;

/// A job that kills its processes when dropped (and when ZeusCode dies).
pub struct Job {
    #[cfg(windows)]
    handle: isize,
}

#[cfg(windows)]
mod sys {
    pub use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    pub use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    pub use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE};
}

impl Job {
    #[cfg(windows)]
    pub fn new() -> Option<Job> {
        use sys::*;
        // SAFETY: plain Win32 calls; every handle is checked and owned by the returned Job.
        unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if h.is_null() {
                return None;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 {
                CloseHandle(h);
                return None;
            }
            Some(Job { handle: h as isize })
        }
    }

    #[cfg(not(windows))]
    pub fn new() -> Option<Job> {
        Some(Job {})
    }

    /// Puts a running process (and the children it starts later) in the job. Errors are ignored:
    /// the worst case is the old behavior (taskkill on close).
    #[cfg(windows)]
    pub fn assign(&self, pid: u32) {
        use sys::*;
        if pid == 0 {
            return;
        }
        // SAFETY: the process handle is closed right after use.
        unsafe {
            let p: HANDLE = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
            if p.is_null() {
                return;
            }
            AssignProcessToJobObject(self.handle as HANDLE, p);
            CloseHandle(p);
        }
    }

    #[cfg(not(windows))]
    pub fn assign(&self, _pid: u32) {}
}

impl Drop for Job {
    fn drop(&mut self) {
        #[cfg(windows)]
        // SAFETY: the handle was created by `new` and is closed once.
        unsafe {
            sys::CloseHandle(self.handle as sys::HANDLE);
        }
    }
}

/// Puts `pid` in ZeusCode's process-wide job (created on first use, alive until ZeusCode exits).
pub fn adopt(pid: u32) {
    static GLOBAL: OnceLock<Option<Job>> = OnceLock::new();
    if let Some(job) = GLOBAL.get_or_init(Job::new) {
        job.assign(pid);
    }
}

fn norm(entry: &str) -> String {
    entry.trim().trim_end_matches(['\\', '/']).to_lowercase()
}

/// Machine PATH, then user PATH, then entries of the current PATH not seen yet; no blanks, no repeats
/// (case and a trailing `\` ignored).
pub fn merge_path(machine: &str, user: &str, current: &str) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for e in machine.split(';').chain(user.split(';')).chain(current.split(';')) {
        let e = e.trim();
        if e.is_empty() || !seen.insert(norm(e)) {
            continue;
        }
        out.push(e.to_string());
    }
    out.join(";")
}

#[cfg(windows)]
fn reg_path(machine: bool) -> String {
    use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ};
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (key, sub) = if machine {
        (HKEY_LOCAL_MACHINE, wide(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment"))
    } else {
        (HKEY_CURRENT_USER, wide("Environment"))
    };
    let name = wide("Path");
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    // SAFETY: sizes come from the first call; buffers are sized in u16 units.
    unsafe {
        let mut bytes: u32 = 0;
        if RegGetValueW(key, sub.as_ptr(), name.as_ptr(), flags, std::ptr::null_mut(), std::ptr::null_mut(), &mut bytes) != 0 {
            return String::new();
        }
        let mut buf = vec![0u16; bytes as usize / 2 + 1];
        if RegGetValueW(key, sub.as_ptr(), name.as_ptr(), flags, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut bytes) != 0 {
            return String::new();
        }
        let n = ExpandEnvironmentStringsW(buf.as_ptr(), std::ptr::null_mut(), 0);
        let mut out = vec![0u16; n as usize + 1];
        let n = ExpandEnvironmentStringsW(buf.as_ptr(), out.as_mut_ptr(), out.len() as u32);
        String::from_utf16_lossy(&out[..(n as usize).saturating_sub(1)])
    }
}

/// Re-reads PATH from the registry so a tool installed while ZeusCode runs (like `gh`) is found
/// without restarting.
pub fn refresh_path() {
    #[cfg(windows)]
    {
        let current = std::env::var("PATH").unwrap_or_default();
        let merged = merge_path(&reg_path(true), &reg_path(false), &current);
        if !merged.is_empty() {
            // Called from the UI thread, before spawning anything.
            std::env::set_var("PATH", merged);
        }
    }
}
