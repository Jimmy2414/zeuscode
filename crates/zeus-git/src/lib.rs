//! Git through the bundled `git` binary.
mod connect;
mod diff;
mod explain;
mod log;
mod ops;
mod status;
mod conflict;
mod sync;

pub use ops::{fetch, create_branch_from, remote_branches, checkpoint, restore_checkpoint, merge_base, show_file, changed_files, commit_all_in, merge_branch, merge_branch_open, parse_worktrees, remove_worktree, worktrees, MergeResult, Worktree, branches, create_branch, parse_branches, switch_branch, valid_branch_name, Branches, activate_history, commit, commit_detail, commit_file_diff, diff, error_for, is_repo, log, pull, push, push_args, set_identity, stage, status, unstage, GitError, GIT_ENV};
pub use status::{parse_status_v2, FileChange, FileState, RepoStatus};
pub use diff::{parse_diff, DiffKind, DiffLine};
pub use explain::{explain, GitProblem};
pub use log::{apply_name_status, parse_log, parse_numstat, Commit, CommitDetail, CommitFile};
pub use connect::{connect_state, folder_is_empty, first_push_command, identity_command, in_folder, init_command, login_command, remote_command, sh_quote, ConnectState, ConnectStep, RemoteChoice};
pub use conflict::{conflict_count, parse_conflicts, render as render_conflicts, Choice, Conflict, Segment};
pub use sync::{abort_merge, conflict_sides, finish_merge, incoming, incoming_file_diff, integrate, mark_resolved, merge_state, parse_merge_tree, predict_conflicts, take_side, unmerged, upstream, Incoming, MergeKind, MergeState, Side, Strategy, SyncResult};
