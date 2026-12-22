//! One list of everything ZeusCode can do: the command palette (Ctrl+Shift+P), the menu bar and the
//! shortcuts read it, so a new option is one new entry here.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandId {
    OpenFolder,
    NewProject,
    Save,
    CloseTab,
    Quit,
    Run,
    ToggleTerminal,
    MaximizeBottom,
    FindInProject,
    ToggleMap,
    ToggleAssistant,
    UndoMove,
    ConnectGitHub,
    ImportSettings,
    ThemeLight,
    ThemeDark,
    Components,
    RunChangedTests,
    ExplainError,
    ArchitectureNew,
    ArchitectureReview,
    CreateTest,
    UiFull,
    UiCalm,
    UiFocus,
    GitPull,
    ToggleSidebar,
    ToggleBottomPanel,
    ReportBug,
    About,
}

#[derive(Debug, Clone, Copy)]
pub struct CommandSpec {
    pub id: CommandId,
    pub label_key: &'static str,
    pub shortcut: Option<&'static str>,
}

const fn c(id: CommandId, label_key: &'static str, shortcut: Option<&'static str>) -> CommandSpec {
    CommandSpec { id, label_key, shortcut }
}

static ALL: &[CommandSpec] = &[
    c(CommandId::OpenFolder, "cmd.open_folder", Some("Ctrl+O")),
    c(CommandId::NewProject, "cmd.new_project", None),
    c(CommandId::Save, "cmd.save", Some("Ctrl+S")),
    c(CommandId::CloseTab, "cmd.close_tab", Some("Ctrl+W")),
    c(CommandId::Quit, "cmd.quit", Some("Ctrl+Q")),
    c(CommandId::Run, "cmd.run", Some("Ctrl+R")),
    c(CommandId::ToggleTerminal, "cmd.terminal", Some("Ctrl+`")),
    c(CommandId::MaximizeBottom, "cmd.maximize", None),
    c(CommandId::FindInProject, "cmd.find_in_project", Some("Ctrl+Shift+F")),
    c(CommandId::ToggleMap, "cmd.toggle_map", None),
    c(CommandId::ToggleAssistant, "cmd.toggle_assistant", Some("Ctrl+L")),
    c(CommandId::UndoMove, "cmd.undo_move", None),
    c(CommandId::ConnectGitHub, "cmd.connect_github", None),
    c(CommandId::ImportSettings, "cmd.import", None),
    c(CommandId::ThemeLight, "cmd.theme_light", None),
    c(CommandId::ThemeDark, "cmd.theme_dark", None),
    c(CommandId::Components, "cmd.components", None),
    c(CommandId::RunChangedTests, "cmd.changed_tests", None),
    c(CommandId::ExplainError, "cmd.explain_error", None),
    c(CommandId::ArchitectureNew, "cmd.arch_new", None),
    c(CommandId::ArchitectureReview, "cmd.arch_review", None),
    c(CommandId::CreateTest, "cmd.create_test", None),
    c(CommandId::UiFull, "cmd.ui_full", None),
    c(CommandId::UiCalm, "cmd.ui_calm", None),
    c(CommandId::UiFocus, "cmd.ui_focus", None),
    c(CommandId::GitPull, "cmd.git_pull", None),
    c(CommandId::ToggleSidebar, "cmd.toggle_sidebar", Some("Ctrl+B")),
    c(CommandId::ToggleBottomPanel, "cmd.toggle_bottom", Some("Ctrl+J")),
    c(CommandId::ReportBug, "cmd.report_bug", None),
    c(CommandId::About, "cmd.about", None),
];

pub fn all() -> &'static [CommandSpec] {
    ALL
}

pub fn spec(id: CommandId) -> CommandSpec {
    *ALL.iter().find(|c| c.id == id).expect("every CommandId is in ALL")
}

fn fold(ch: char) -> char {
    match ch {
        'á' | 'à' | 'ä' | 'â' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        'ñ' => 'n',
        c => c,
    }
}

fn norm(s: &str) -> Vec<char> {
    s.chars().flat_map(char::to_lowercase).map(fold).collect()
}

/// Greedy match of `q` inside `l` starting at `from`; consecutive letters and word starts score more.
fn score_from(q: &[char], l: &[char], from: usize) -> Option<i32> {
    let mut score = 0;
    let mut li = from;
    let mut prev: Option<usize> = None;
    for &qc in q {
        while li < l.len() && l[li] != qc {
            li += 1;
        }
        if li == l.len() {
            return None;
        }
        score += 1;
        if prev.is_some_and(|p| p + 1 == li) {
            score += 5;
        }
        if li == 0 || !l[li - 1].is_alphanumeric() {
            score += 8;
        }
        prev = Some(li);
        li += 1;
    }
    Some(score)
}

/// `None` when `query` is not a subsequence of `label` (case and accents ignored).
pub fn fuzzy_score(query: &str, label: &str) -> Option<i32> {
    let (q, l) = (norm(query), norm(label));
    if q.is_empty() {
        return Some(0);
    }
    (0..l.len()).filter(|&i| l[i] == q[0]).filter_map(|i| score_from(&q, &l, i)).max()
}

/// The matching commands, best first; ties keep the given order (so an empty query keeps the list).
pub fn filter<T: Clone>(query: &str, labels: &[(T, String)]) -> Vec<T> {
    let mut scored: Vec<(i32, T)> = labels.iter().filter_map(|(id, l)| fuzzy_score(query, l).map(|s| (s, id.clone()))).collect();
    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
    scored.into_iter().map(|(_, id)| id).collect()
}
