//! The 🔌 Servidores list: local servers listening on a TCP port, from `netstat -ano` and
//! `tasklist /fo csv /nh` (both part of Windows). System services and low ports are left out.
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listener {
    pub port: u16,
    pub pid: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub port: u16,
    pub pid: u32,
    /// The process name (`node.exe`), `?` when unknown.
    pub name: String,
    pub url: String,
    /// Started by ZeusCode (▶ or one of its processes).
    pub ours: bool,
}

/// Listening TCP sockets, one per port (IPv4 and IPv6 of the same port count once), by port.
pub fn parse_netstat(text: &str) -> Vec<Listener> {
    let mut out: Vec<Listener> = Vec::new();
    for line in text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 5 || cols[0] != "TCP" || cols[3] != "LISTENING" {
            continue;
        }
        let Some(port) = cols[1].rsplit(':').next().and_then(|p| p.parse::<u16>().ok()) else { continue };
        let Ok(pid) = cols[4].parse::<u32>() else { continue };
        if !out.iter().any(|l| l.port == port) {
            out.push(Listener { port, pid });
        }
    }
    out.sort_by_key(|l| l.port);
    out
}

/// pid → process name, from `tasklist /fo csv /nh`.
pub fn parse_tasklist(text: &str) -> HashMap<u32, String> {
    text.lines()
        .filter_map(|line| {
            let mut f = line.split("\",\"").map(|s| s.trim_matches(['"', '\r', ' ']));
            let name = f.next()?.to_string();
            let pid = f.next()?.parse::<u32>().ok()?;
            Some((pid, name))
        })
        .collect()
}

/// Windows services and system processes that also listen: not "your" servers.
const SYSTEM: &[&str] = &[
    "system", "svchost.exe", "lsass.exe", "services.exe", "wininit.exe", "spoolsv.exe", "searchindexer.exe",
    "msedgewebview2.exe", "jhi_service.exe", "ipf_uf.exe", "nvcontainer.exe",
];

/// Runtimes that serve apps while you develop (desktop apps that also listen, like T3 or Linear, are
/// left out so the list is only your servers).
const DEV: &[&str] = &[
    "node.exe", "bun.exe", "deno.exe", "python.exe", "pythonw.exe", "php.exe", "ruby.exe", "java.exe", "dotnet.exe",
    "go.exe", "com.docker.backend.exe", "docker.exe", "wslrelay.exe", "postgres.exe", "redis-server.exe", "mongod.exe",
    "supabase.exe", "caddy.exe", "nginx.exe", "httpd.exe",
];

/// The servers to show: ports ≥ 1024 of a dev runtime (or started by ZeusCode), with `ours` marked.
pub fn servers(listeners: &[Listener], names: &HashMap<u32, String>, ours: &[u32]) -> Vec<Server> {
    listeners
        .iter()
        .filter(|l| l.port >= 1024)
        .filter_map(|l| {
            let name = names.get(&l.pid).cloned().unwrap_or_else(|| "?".to_string());
            let lower = name.to_lowercase();
            let ours_pid = ours.contains(&l.pid);
            if SYSTEM.contains(&lower.as_str()) || !(ours_pid || DEV.contains(&lower.as_str()) || name == "?") {
                return None;
            }
            Some(Server { port: l.port, pid: l.pid, name, url: format!("http://localhost:{}", l.port), ours: ours.contains(&l.pid) })
        })
        .collect()
}

/// Every process under `root` (children, grandchildren…), from (pid, parent) pairs.
pub fn descendants(root: u32, pairs: &[(u32, Option<u32>)]) -> Vec<u32> {
    let mut out = Vec::new();
    let mut frontier = vec![root];
    while let Some(p) = frontier.pop() {
        for (pid, parent) in pairs {
            if *parent == Some(p) && *pid != root && !out.contains(pid) {
                out.push(*pid);
                frontier.push(*pid);
            }
        }
    }
    out
}

/// Runs `netstat` and `tasklist` (blocking: off the UI thread) and returns the servers.
pub fn scan(ours: &[u32]) -> Vec<Server> {
    let run = |exe: &str, args: &[&str]| {
        let mut cmd = std::process::Command::new(exe);
        cmd.args(args);
        zeus_core::no_console_window(&mut cmd);
        cmd.output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    };
    let listeners = parse_netstat(&run("netstat", &["-ano", "-p", "TCP"]));
    let names = parse_tasklist(&run("tasklist", &["/fo", "csv", "/nh"]));
    servers(&listeners, &names, ours)
}
