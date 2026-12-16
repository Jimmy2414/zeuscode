use std::process::Command;
use std::time::{Duration, Instant};
use zeus_core::job::{merge_path, Job};

#[test]
fn adopted_child_dies_with_job() {
    let mut child = Command::new("cmd").args(["/c", "ping -n 30 127.0.0.1 >NUL"]).spawn().unwrap();
    let job = Job::new().expect("job");
    job.assign(child.id());
    drop(job);
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if child.try_wait().unwrap().is_some() {
            let _ = child.wait();
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    panic!("el hijo siguió vivo después de cerrar el Job");
}

#[test]
fn merge_path_keeps_order_and_dedupes() {
    assert_eq!(merge_path("C:\\A;C:\\B", "C:\\B;C:\\U", "C:\\Z;c:\\a\\"), "C:\\A;C:\\B;C:\\U;C:\\Z");
    assert_eq!(merge_path("", "", "C:\\X;;"), "C:\\X");
}
