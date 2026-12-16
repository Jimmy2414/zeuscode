//! 📋 Planes: superpowers plans read as a checklist.
use zeus_app::model::plans::*;

const PLAN: &str = "# ZeusCode 2-B.2 (plan)\n\nIntro\n\n### Task 1: zeus-git helpers\n- [x] Tests\n- [x] Commit\n\n### Task 2: detect the copy\n- [x] Tests\n- [ ] Commit\n\n### Task 3: UI\nNo checkboxes here.\n";

#[test]
fn reads_title_tasks_and_progress() {
    let p = parse_plan(PLAN);
    assert_eq!(p.title, "ZeusCode 2-B.2 (plan)");
    assert_eq!(p.tasks.len(), 3);
    assert_eq!(p.tasks[0].title, "Task 1: zeus-git helpers");
    assert!(p.tasks[0].done());
    assert_eq!((p.tasks[1].checked, p.tasks[1].total), (1, 2));
    assert!(!p.tasks[1].done());
    assert!(!p.tasks[2].done(), "a task without checkboxes is not done");
    assert_eq!(p.progress(), (3, 4));
}

#[test]
fn next_task_is_the_first_not_done() {
    assert_eq!(parse_plan(PLAN).next_task(), Some(1));
}

#[test]
fn plan_without_tasks_counts_its_checkboxes() {
    let p = parse_plan("# Algo\n- [x] uno\n- [ ] dos\n");
    assert!(p.tasks.is_empty());
    assert_eq!(p.progress(), (1, 2));
}
