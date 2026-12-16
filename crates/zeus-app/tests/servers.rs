//! The 🔌 Servidores list: which local servers are listening (netstat + tasklist).
use std::collections::HashMap;
use zeus_app::model::servers::*;

const NETSTAT: &str = "
Active Connections

  Proto  Local Address          Foreign Address        State           PID
  TCP    0.0.0.0:135            0.0.0.0:0              LISTENING       1100
  TCP    0.0.0.0:55400          0.0.0.0:0              LISTENING       4242
  TCP    127.0.0.1:55421        0.0.0.0:0              LISTENING       5151
  TCP    [::]:55400             [::]:0                 LISTENING       4242
  TCP    [::1]:3000             [::]:0                 LISTENING       777
  TCP    192.168.0.5:51000      1.2.3.4:443            ESTABLISHED     4242
  UDP    0.0.0.0:5353           *:*                                    999
";

const TASKLIST: &str = "\"svchost.exe\",\"1100\",\"Services\",\"0\",\"10,000 K\"\r\n\"node.exe\",\"4242\",\"Console\",\"1\",\"80,000 K\"\r\n\"com.docker.backend.exe\",\"5151\",\"Console\",\"1\",\"1 K\"\r\n\"bun.exe\",\"777\",\"Console\",\"1\",\"1 K\"\r\n";

#[test]
fn reads_listening_tcp_ports_once() {
    let l = parse_netstat(NETSTAT);
    let ports: Vec<u16> = l.iter().map(|x| x.port).collect();
    assert_eq!(ports, vec![135, 3000, 55400, 55421]);
    assert_eq!(l.iter().find(|x| x.port == 55400).unwrap().pid, 4242);
}

#[test]
fn reads_process_names() {
    let n = parse_tasklist(TASKLIST);
    assert_eq!(n.get(&4242).map(String::as_str), Some("node.exe"));
    assert_eq!(n.get(&777).map(String::as_str), Some("bun.exe"));
}

#[test]
fn keeps_only_dev_servers_and_marks_ours() {
    let names = parse_tasklist(TASKLIST);
    let list = servers(&parse_netstat(NETSTAT), &names, &[4242]);
    let got: Vec<(u16, &str, bool)> = list.iter().map(|s| (s.port, s.name.as_str(), s.ours)).collect();
    assert_eq!(got, vec![(3000, "bun.exe", false), (55400, "node.exe", true), (55421, "com.docker.backend.exe", false)]);
    assert_eq!(list[1].url, "http://localhost:55400");
}

#[test]
fn unknown_process_name_is_kept_when_port_is_high() {
    let list = servers(&[Listener { port: 8080, pid: 9 }], &HashMap::new(), &[]);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "?");
}

#[test]
fn descendants_follow_the_process_tree() {
    let pairs = [(10, Some(1)), (11, Some(10)), (12, Some(11)), (20, Some(2)), (1, None)];
    let mut d = descendants(1, &pairs);
    d.sort();
    assert_eq!(d, vec![10, 11, 12]);
}

#[test]
fn desktop_apps_are_left_out() {
    let names: HashMap<u32, String> = [(1, "Linear.exe".to_string()), (2, "node.exe".to_string()), (3, "T3 Code (Beta).exe".to_string())].into();
    let l = [Listener { port: 44450, pid: 1 }, Listener { port: 3000, pid: 2 }, Listener { port: 3773, pid: 3 }];
    let got: Vec<u16> = servers(&l, &names, &[3]).iter().map(|s| s.port).collect();
    assert_eq!(got, vec![3000, 3773], "a desktop app only shows when ZeusCode started it");
}
