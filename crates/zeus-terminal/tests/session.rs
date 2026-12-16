use std::path::PathBuf;
use std::time::{Duration, Instant};
use zeus_terminal::{find_shell, runs, SelKind, Snapshot, TerminalSession};

fn start(cols: u16, rows: u16) -> Option<TerminalSession> {
    let sh = find_shell(&[PathBuf::from(r"C:\Program Files\Git")], std::env::var_os("PATH").as_deref());
    if !sh.is_bash {
        eprintln!("SKIP: Git Bash not found");
        return None;
    }
    let cwd = std::env::temp_dir();
    Some(TerminalSession::spawn(&sh, &cwd, cols, rows).expect("spawn"))
}

fn lines(s: &Snapshot) -> Vec<String> {
    s.rows.iter().map(|r| runs(r).0.trim_end().to_string()).collect()
}

fn wait_for(t: &TerminalSession, secs: u64, mut ok: impl FnMut(&Snapshot) -> bool) -> Snapshot {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        let s = t.snapshot();
        if ok(&s) {
            return s;
        }
        if Instant::now() > end {
            panic!("timeout; screen:\n{}", lines(&s).join("\n"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn echo_round_trip() {
    let Some(t) = start(80, 24) else { return };
    t.write("echo hola ñ\r".as_bytes().to_vec());
    wait_for(&t, 15, |s| lines(s).iter().any(|l| l == "hola ñ"));
    t.kill();
}

#[test]
fn wide_char_takes_two_cells() {
    let Some(t) = start(80, 24) else { return };
    t.write(b"printf '\\xf0\\x9f\\x98\\x80x\\n'\r".to_vec());
    wait_for(&t, 15, |s| s.rows.iter().any(|r| r.len() > 2 && r[0].ch == '😀' && r[1].wide_spacer && r[2].ch == 'x'));
    t.kill();
}

#[test]
fn resize_changes_columns() {
    let Some(t) = start(80, 24) else { return };
    t.resize(40, 10);
    t.write(b"tput cols\r".to_vec());
    let s = wait_for(&t, 15, |s| lines(s).iter().any(|l| l == "40"));
    assert_eq!(s.rows.len(), 10);
    assert!(s.rows.iter().all(|r| r.len() == 40));
    t.kill();
}

#[test]
fn flood_does_not_block_writer() {
    let Some(t) = start(80, 24) else { return };
    // ConPTY passes ~15k lines/s; 100k short lines plus 1 MB in one long line.
    t.write(br#"yes | head -c 200000; head -c 1000000 /dev/zero | tr "\0" a"#.to_vec());
    t.write(b"\r".to_vec());
    std::thread::sleep(Duration::from_millis(300));
    for _ in 0..20 {
        let at = Instant::now();
        t.write(b"".to_vec());
        let _ = t.snapshot();
        assert!(at.elapsed() < Duration::from_millis(50), "write/snapshot took {:?}", at.elapsed());
        std::thread::sleep(Duration::from_millis(20));
    }
    t.write(b"echo fin\r".to_vec());
    // Generous: under a loaded PC the shell can take long to print 200k lines; the no-blocking check is above.
    wait_for(&t, 180, |s| lines(s).iter().any(|l| l == "fin"));
    t.kill();
}

#[test]
fn exit_is_reported() {
    let Some(t) = start(80, 24) else { return };
    assert!(t.pid() > 0);
    t.write(b"exit\r".to_vec());
    let end = Instant::now() + Duration::from_secs(10);
    while !t.exited() {
        assert!(Instant::now() < end, "shell did not exit");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn row_of(s: &Snapshot, text: &str) -> usize {
    lines(s).iter().position(|l| l == text).expect("row")
}

#[test]
fn selection_text_simple() {
    let Some(t) = start(80, 24) else { return };
    t.write(b"echo 'hola mundo'\r".to_vec());
    let s = wait_for(&t, 15, |s| lines(s).iter().any(|l| l == "hola mundo"));
    let r = row_of(&s, "hola mundo");
    t.start_selection(0, r, SelKind::Simple);
    t.update_selection(3, r);
    assert_eq!(t.selection_text().as_deref(), Some("hola"));
    assert!(t.snapshot().selected.iter().any(|(row, cols)| *row == r && *cols == (0..4)));
    t.kill();
}

#[test]
fn word_selection_picks_word() {
    let Some(t) = start(80, 24) else { return };
    t.write(b"echo 'hola mundo'\r".to_vec());
    let s = wait_for(&t, 15, |s| lines(s).iter().any(|l| l == "hola mundo"));
    let r = row_of(&s, "hola mundo");
    t.start_selection(7, r, SelKind::Word);
    assert_eq!(t.selection_text().as_deref(), Some("mundo"));
    t.kill();
}

#[test]
fn typing_clears_selection() {
    let Some(t) = start(80, 24) else { return };
    t.write(b"echo 'hola mundo'\r".to_vec());
    let s = wait_for(&t, 15, |s| lines(s).iter().any(|l| l == "hola mundo"));
    let r = row_of(&s, "hola mundo");
    t.start_selection(0, r, SelKind::Line);
    assert!(t.selection_text().is_some());
    t.write(b"x".to_vec());
    assert_eq!(t.selection_text(), None);
    t.kill();
}
