//! The branch picker: local and remote branches, filtered by what you type.
use zeus_app::model::branch_search::*;

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

#[test]
fn local_first_then_remote_only_ones() {
    let r = search_branches("", &s(&["develop", "feature/abc-1"]), &s(&["origin/develop", "origin/fix/abc-2"]), 50);
    assert_eq!(r, vec![("develop".to_string(), false), ("feature/abc-1".to_string(), false), ("fix/abc-2".to_string(), true)]);
}

#[test]
fn typing_filters_without_caring_about_case_or_order_of_words() {
    let local = s(&["feature/ABC-41", "develop"]);
    let remote = s(&["origin/fix/abc-4136-agenda", "origin/feature/abc-41"]);
    assert_eq!(search_branches("4136", &local, &remote, 50), vec![("fix/abc-4136-agenda".to_string(), true)]);
    assert_eq!(search_branches("agenda fix", &local, &remote, 50), vec![("fix/abc-4136-agenda".to_string(), true)]);
    assert_eq!(search_branches("abc", &local, &remote, 50).len(), 3, "git names are case-sensitive: ABC-41 and abc-41 are two branches");
}

#[test]
fn the_list_is_capped() {
    let many: Vec<String> = (0..500).map(|i| format!("b{i}")).collect();
    assert_eq!(search_branches("", &many, &[], 80).len(), 80);
}

#[test]
fn a_branch_open_in_another_folder_is_found() {
    use std::path::{Path, PathBuf};
    use zeus_git::Worktree;
    let wts = vec![
        Worktree { path: PathBuf::from(r"C:\repo"), branch: Some("develop".into()) },
        Worktree { path: PathBuf::from("C:/wt/f4136"), branch: Some("fix/abc-4136".into()) },
    ];
    assert_eq!(open_elsewhere("fix/abc-4136", &wts, Path::new(r"C:\repo")), Some(PathBuf::from("C:/wt/f4136")));
    assert_eq!(open_elsewhere("develop", &wts, Path::new(r"C:\repo")), None, "this same folder does not count");
    assert_eq!(open_elsewhere("otra", &wts, Path::new(r"C:\repo")), None);
}

#[test]
fn the_worktree_error_gives_the_folder() {
    let e = "fatal: 'fix/abc-4136' is already used by worktree at 'C:/wt/f4136'";
    assert_eq!(used_by_worktree(e).as_deref(), Some("C:/wt/f4136"));
    let e2 = "fatal: 'x' is already checked out at 'C:/wt/x'";
    assert_eq!(used_by_worktree(e2).as_deref(), Some("C:/wt/x"));
    assert_eq!(used_by_worktree("fatal: otra cosa"), None);
}
