//! "Hay una versión nueva": the latest release on GitHub, compared with the running version.
//! Until the repo is public the API answers Not Found and nothing is shown.

pub const LATEST_URL: &str = "https://api.github.com/repos/Jimmy2414/zeuscode/releases/latest";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: (u32, u32, u32),
    /// The `ZeusCode-Setup-*.exe` asset.
    pub url: String,
    /// The release notes (Markdown), without the "Instalar o actualizar" part: in the app the
    /// button does that.
    pub notes: String,
}

/// The changelog to show in the app: the release body up to its install section.
pub fn changelog(body: &str) -> String {
    let cut = body.find("## Instalar").unwrap_or(body.len());
    body[..cut].trim().to_string()
}

fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let mut p = s.trim().trim_start_matches('v').split('.').map(|x| x.parse::<u32>().ok());
    Some((p.next()??, p.next()??, p.next().flatten().unwrap_or(0)))
}

/// The version and the Setup URL of a `releases/latest` answer; `None` if anything is missing.
pub fn parse_release(json: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let version = parse_version(v["tag_name"].as_str()?)?;
    let url = v["assets"].as_array()?.iter().find_map(|a| {
        let name = a["name"].as_str()?;
        (name.starts_with("ZeusCode-Setup-") && name.ends_with(".exe")).then(|| a["browser_download_url"].as_str().map(str::to_string))?
    })?;
    let notes = changelog(v["body"].as_str().unwrap_or(""));
    Some(Release { version, url, notes })
}

/// Whether `latest` is newer than the running `current` ("0.1.0").
pub fn is_newer(latest: (u32, u32, u32), current: &str) -> bool {
    parse_version(current).is_some_and(|c| latest > c)
}

/// Asks GitHub (blocking: off the UI thread) with Windows' `curl.exe`. `None` when offline, private or up to date.
pub fn check(current: &str) -> Option<Release> {
    let mut cmd = std::process::Command::new("curl.exe");
    cmd.args(["-sS", "-m", "10", "-H", "Accept: application/vnd.github+json", "-H", "User-Agent: ZeusCode", LATEST_URL]);
    zeus_core::no_console_window(&mut cmd);
    let out = cmd.output().ok()?;
    let r = parse_release(&String::from_utf8_lossy(&out.stdout))?;
    is_newer(r.version, current).then_some(r)
}
