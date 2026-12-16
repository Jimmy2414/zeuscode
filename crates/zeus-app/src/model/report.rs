//! Help menu: "Reportar un problema" and "Sugerir una idea" open a GitHub issue already filled in
//! (version, Windows and the end of the log), so feedback arrives with what is needed to fix it.

pub const REPO: &str = "https://github.com/Jimmy2414/zeuscode";

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The new-issue URL for a bug, with the last log lines that fit in a URL (about 6 KB).
pub fn bug_report_url(version: &str, os: &str, log_tail: &[String]) -> String {
    let mut log = String::new();
    for l in log_tail.iter().rev() {
        if enc(&log).len() + enc(l).len() > 4500 {
            break;
        }
        log = format!("{l}\n{log}");
    }
    let env = format!("ZeusCode {version} · {os}");
    format!("{REPO}/issues/new?template=bug.yml&version={}&log={}", enc(&env), enc(log.trim_end()))
}

pub fn idea_url() -> String {
    format!("{REPO}/issues/new?template=idea.yml")
}

/// "Windows 10.0.26300" from the OS (blocking but instant: reads an env var).
pub fn os_name() -> String {
    format!("Windows ({})", std::env::var("PROCESSOR_ARCHITECTURE").unwrap_or_default())
}
