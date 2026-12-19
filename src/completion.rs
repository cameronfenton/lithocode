//! Slash-command completion and concise terminal help.

const COMMANDS: &[&str] = &[
    "/copy",
    "/btw",
    "/rewind",
    "/skills",
    "/skill",
    "/instructions",
    "/git",
    "/changes",
    "/staged",
    "/branches",
    "/review",
    "/paste",
    "/image",
    "/yolo",
    "/plan",
    "/tasks",
    "/task",
    "/clear-done",
    "/edit-task",
    "/depends",
    "/unlink-task",
    "/mcp",
    "/doctor",
    "/done",
    "/drop",
    "/init",
    "/reopen",
    "/bench",
    "/branch",
    "/cancel",
    "/clear",
    "/compact",
    "/context",
    "/default",
    "/diff",
    "/exit",
    "/export",
    "/help",
    "/history",
    "/jobs",
    "/load",
    "/mode",
    "/model",
    "/quit",
    "/result",
    "/save",
    "/search",
    "/sessions",
    "/delete",
    "/spawn",
    "/propose",
    "/apply",
    "/status",
    "/theme",
    "/survey",
    "/summarize",
    "/tools",
    "/undo",
    "/resume",
];

/// Return alphabetically sorted command names beginning with the typed slash prefix.
/// Completion is intentionally limited to the command token; arguments are not completed.
pub fn complete(input: &str) -> Vec<String> {
    if !input.starts_with('/') || input.chars().any(char::is_whitespace) {
        return Vec::new();
    }
    let mut found = COMMANDS
        .iter()
        .copied()
        .filter(|name| name.starts_with(input))
        .collect::<Vec<_>>();
    found.sort_unstable();
    found.into_iter().map(str::to_owned).collect()
}

/// Grouped short reference for terminal commands.
pub fn help() -> String {
    [
        "Draft",
        "  Ctrl+V / Alt+V /paste  Paste a screenshot or text",
        "  /image PATH            Attach an image",
        "  Ctrl+S stash   Ctrl+U clear   Alt+Enter newline",
        "  Ctrl+Z undo    Ctrl+Y redo    Ctrl+R recall match",
        "  PgUp / PgDn            Scroll the conversation",
        "  Tab completes commands or cycles the context budget",
        "Conversation",
        "  /history               Scroll messages, t toggles tool output, q exits",
        "  /resume /rewind N /copy /btw QUESTION",
        "  /skills /skill NAME TASK /instructions FILE|auto|off",
        "  /clear                 Clear conversation",
        "  /save [NAME]           Save a named session",
        "  /load [NAME]           Pick or load a session",
        "  /sessions              List saved sessions",
        "  /delete NAME           Delete a saved session",
        "  /branch NAME           Save a branch of this conversation",
        "  /search TEXT           Search conversation messages",
        "  /export                Export conversation as Markdown",
        "  /compact N             Keep the most recent N turns",
        "  /survey TASK           Ask local questions and prepare a draft",
        "  /summarize N           Summarize older turns, retaining N recent turns",
        "",
        "Configuration",
        "  /context 16|32|64|128 /default",
        "  @path + Tab            Filter and insert a file reference",
        "  /mode fast|low|high    Set reasoning mode",
        "  /model                 Pick a model with arrow keys and Enter",
        "  /tools none|read|ask|auto /plan [off] /yolo [on|off]",
        "  /status                Show model and usage",
        "  /theme [NAME]          Switch color theme (default: red-panda)\n  /init                  Scaffold AGENTS.md after confirmation\n  /doctor                Show offline TUI diagnostics",
        "  /bench                 Measure model speed",
        "",
        "Changes and jobs",
        "  /git /changes /staged /branches /review @path",
        "  /task TEXT /tasks /done ID /reopen ID /drop ID",
        "  /clear-done            Remove all completed tasks",
        "  /diff                  Show workspace changes",
        "  /undo                  Reverse the latest edit",
        "  /edit-task ID TEXT     Rename a task",
        "  /depends ID PREREQ     Require another task first",
        "  /unlink-task ID PREREQ Remove a prerequisite",
        "  /mcp [SERVER [tools|resources|prompts|call TOOL JSON]]",
        "  /spawn TASK            Start a background task",
        "  /spawn --steps N --tokens N TASK  Limit steps and output per step",
        "  /propose FILE TASK     Draft a replacement in a background worker",
        "  /apply ID              Review a proposal and apply accepted changes",
        "  /jobs                  List background tasks",
        "  /result ID             Show a task result",
        "  /cancel ID             Cancel a background task",
        "",
        "Other",
        "  /help                  Show this help",
        "  /exit, /quit           Leave the terminal",
    ]
    .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_is_sorted_and_prefix_matched() {
        let got = complete("/ca");
        assert_eq!(got, vec!["/cancel"]);
        assert_eq!(complete("/summ"), vec!["/summarize"]);
    }

    #[test]
    fn completion_does_not_complete_arguments_or_plain_text() {
        assert!(complete("/mode ").is_empty());
        assert!(complete("hello").is_empty());
        assert!(complete("").is_empty());
    }

    #[test]
    fn help_documents_requested_job_commands() {
        let h = help();
        for command in [
            "/spawn TASK",
            "/jobs",
            "/result ID",
            "/cancel ID",
            "/summarize N",
            "/clear-done",
        ] {
            assert!(h.contains(command), "missing {command}");
        }
    }
}

/// Rank by contiguous match first, then compact subsequence and shorter path.
fn rank(candidate: &str, query: &str) -> Option<(usize, usize, usize)> {
    let name = candidate.to_lowercase();
    if let Some(pos) = name.find(query) {
        return Some((0, pos, name.len()));
    }
    let mut chars = name.char_indices();
    let mut first = None;
    let mut last = 0;
    for wanted in query.chars() {
        let (i, _) = chars.find(|&(_, c)| c == wanted)?;
        first.get_or_insert(i);
        last = i;
    }
    Some((1, last - first.unwrap_or_default(), name.len()))
}

pub fn filtered<'a>(choices: &'a [String], query: &str) -> Vec<&'a str> {
    let q = query.to_lowercase();
    let mut hits = choices
        .iter()
        .filter_map(|s| rank(s, &q).map(|score| (score, s.as_str())))
        .collect::<Vec<_>>();
    hits.sort_unstable();
    hits.into_iter().map(|(_, s)| s).collect()
}

#[test]
fn rank_paths() {
    let items = ["src/lib.rs", "src/main.rs", "main.md"].map(str::to_string);
    assert_eq!(filtered(&items, "MAIN"), vec!["main.md", "src/main.rs"]);
    assert_eq!(filtered(&items, "smrs"), vec!["src/main.rs"]);
    assert!(filtered(&items, "z").is_empty());
}
