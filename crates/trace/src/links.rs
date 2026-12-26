//! Correlate external CLI launches without executing any history or reading profiles.
use std::collections::HashMap;

pub struct Run {
    pub key: String,
    pub id: String,
    pub started_ms: i64,
    pub cwd: String,
    pub prompt: String,
}

#[derive(Clone)]
pub struct Call {
    pub parent_key: String,
    pub id: String,
    pub started_ms: i64,
    pub cwd: String,
    pub command: String,
    pub output: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Link {
    pub child_key: String,
    pub parent_key: String,
    pub call_id: String,
    pub confirmed: bool,
}

const START_WINDOW_MS: i64 = 30_000;

#[derive(Clone, Copy)]
struct Candidate<'a> {
    confirmed: bool,
    // None means there is evidence of this strength, but it is ambiguous.
    call: Option<&'a Call>,
}

pub fn match_runs(runs: &[Run], calls: &[Call]) -> Vec<Link> {
    match_with_headers(runs, calls).links
}

pub(crate) struct Matches<'a> {
    pub links: Vec<Link>,
    // Missing means no direct observation. None means contradictory parents.
    pub direct_parents: HashMap<&'a str, Option<&'a str>>,
}

/// Index the text once. Only compare timestamps within a matching ID or prompt group.
pub(crate) fn match_with_headers<'a>(runs: &'a [Run], calls: &'a [Call]) -> Matches<'a> {
    let mut ids = HashMap::<_, Vec<usize>>::new();
    let mut tasks = HashMap::<_, Vec<usize>>::new();
    for (i, run) in runs.iter().enumerate() {
        if !run.id.is_empty() {
            ids.entry(run.id.as_str()).or_default().push(i);
        }
        if let Some(task) = task_key(&run.cwd, &run.prompt) {
            tasks.entry(task).or_default().push(i);
        }
    }

    // Keep ambiguity on both sides, even if another call is a single match.
    let mut matches: Vec<Option<Candidate>> = vec![None; runs.len()];
    let mut direct_parents = HashMap::new();
    for call in calls {
        let Some(launch) = parse_launch(call) else {
            continue;
        };
        let header = launch
            .direct_output
            .then(|| session_header(&call.output))
            .flatten();
        let candidates = if let Some(id) = &header {
            // An ID pointing elsewhere rules out even a perfect prompt match.
            ids.get(id.as_str())
        } else {
            launch.task.as_ref().and_then(|task| tasks.get(task))
        };
        let Some(candidates) = candidates else {
            continue;
        };

        let valid: Vec<_> = candidates
            .iter()
            .copied()
            .filter(|&i| {
                let run = &runs[i];
                run.key != call.parent_key
                    && call.started_ms > 0
                    && (0..=START_WINDOW_MS)
                        .contains(&run.started_ms.saturating_sub(call.started_ms))
            })
            .collect();

        // A confirmed start beats circumstantial evidence. Two matching calls
        // with equal evidence or two matching children cannot be disambiguated.
        let confirmed = header.is_some();
        let candidate = Candidate {
            confirmed,
            call: (valid.len() == 1).then_some(call),
        };
        for i in valid {
            // A receipt can identify a parent even when its call is ambiguous.
            // Keep disagreement between parents after discarding ambiguous calls.
            if confirmed {
                let parent = Some(call.parent_key.as_str());
                let observed = direct_parents.entry(runs[i].key.as_str()).or_insert(parent);
                if *observed != parent {
                    *observed = None;
                }
            }

            matches[i] = Some(match matches[i] {
                Some(prev) if prev.confirmed == confirmed => Candidate {
                    call: None,
                    confirmed,
                },
                Some(prev) if prev.confirmed => prev,
                _ => candidate,
            });
        }
    }

    let links = matches
        .into_iter()
        .enumerate()
        .filter_map(|(i, candidate)| {
            let Candidate { confirmed, call } = candidate?;
            let call = call?;
            Some(Link {
                child_key: runs[i].key.clone(),
                parent_key: call.parent_key.clone(),
                call_id: call.id.clone(),
                confirmed,
            })
        })
        .collect();
    Matches {
        links,
        direct_parents,
    }
}

fn task_key(cwd: &str, prompt: &str) -> Option<(String, String)> {
    // Keep the index bounded even with generated task files embedded in a command.
    if !cwd.starts_with('/') || prompt.len() > 256 * 1024 {
        return None;
    }
    let prompt = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    let substantial = prompt
        .chars()
        .filter(|c| c.is_alphanumeric())
        .nth(19)
        .is_some();
    if prompt.chars().count() < 40 || !substantial {
        return None;
    }
    Some((cwd.trim_end_matches('/').to_owned(), prompt))
}

// Accept the initial CLI event or the metadata block below the banner. A later
// line quoting a session id in a log, tool output or agent reply is not a header.
pub fn session_header(output: &str) -> Option<String> {
    let mut banner = false;
    let mut approval_warning = false;
    for line in output.lines().take(24).map(str::trim) {
        if line.len() > 4096 {
            return None;
        }
        if banner {
            if let Some(id) = line.strip_prefix("session id:") {
                return Some(id.trim().to_owned());
            }
            if !line.starts_with("---")
                && !matches!(
                    line.split_once(':')?.0,
                    "model"
                        | "workdir"
                        | "provider"
                        | "approval"
                        | "sandbox"
                        | "reasoning effort"
                        | "reasoning summaries"
                        | "service tier"
                )
            {
                return None;
            }
        } else if line
            .strip_prefix("OpenAI Codex v")
            .is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()))
        {
            banner = true;
        } else if line.starts_with('{') {
            let event: serde_json::Value = serde_json::from_str(line).ok()?;
            if event["type"] == "thread.started" {
                return Some(event["thread_id"].as_str()?.to_owned());
            }
            return None;
        } else if line.starts_with("WARNING: This thread is configured to ask a human") {
            approval_warning = true;
        } else if approval_warning
            && (line.starts_with("- To review requests yourself,")
                || line.starts_with("- To change the thread's saved reviewer,")
                || line.starts_with("- To disable approval prompts "))
        {
            continue;
        } else if !startup_notice(line) {
            // Never resume searching for a banner in a tool result or an answer.
            return None;
        }
    }
    None
}

fn startup_notice(line: &str) -> bool {
    if line.is_empty()
        || line.starts_with("WARNING: ")
        || line.starts_with("warning: ")
        || line.starts_with("WARN ")
        || line.starts_with("Reading additional input from stdin.")
        || line == "Reading prompt from stdin..."
    {
        return true;
    }

    // Rust tracing can also report initialization failures before the CLI starts.
    let mut fields = line.split_whitespace();
    let timestamp = fields.next().unwrap_or_default();
    timestamp.ends_with('Z')
        && timestamp.as_bytes().get(10) == Some(&b'T')
        && matches!(fields.next(), Some("WARN" | "ERROR"))
        && fields
            .next()
            .is_some_and(|target| target.starts_with("codex_"))
}

struct Launch {
    task: Option<(String, String)>,
    direct_output: bool,
}

fn parse_launch(call: &Call) -> Option<Launch> {
    if call.command.len() > 512 * 1024
        || !call.command.contains("codex2")
        || call.command.contains("--ephemeral")
    {
        return None;
    }
    let (outer, plain) = first_command(&call.command)?;
    let (words, direct_output) = match outer.as_slice() {
        [shell, flag, source]
            if matches!(shell.rsplit('/').next()?, "zsh" | "bash" | "sh")
                && matches!(flag.as_str(), "-lc" | "-c") =>
        {
            let (inner, direct) = first_command(source)?;
            (inner, plain && direct)
        }
        _ => (outer, plain),
    };

    let [bin, op, args @ ..] = words.as_slice() else {
        return None;
    };
    let executable = bin == "codex2"
        || bin == "$HOME/.local/bin/codex2"
        || bin == "${HOME}/.local/bin/codex2"
        || bin == "~/.local/bin/codex2"
        || (bin.starts_with('/') && bin.ends_with("/codex2"));
    if !executable || op != "exec" {
        return None;
    }

    let mut cwd = &call.cwd[..];
    let mut prompt = None;
    let mut options = args.iter().map(String::as_str);
    while let Some(word) = options.next() {
        match word {
            "-C" | "--cd" => cwd = options.next()?,
            _ if word.starts_with("--cd=") => cwd = &word[5..],
            flag if VALUE_FLAGS.contains(&flag) => {
                options.next()?;
            }
            "--skip-git-repo-check" | "--json" | "--full-auto" => {}
            "--" if prompt.is_none() => {
                prompt = options.next();
                if options.next().is_some() {
                    return None;
                }
            }
            "resume" | "fork" | "review" | "help" => return None,
            _ if word.starts_with('-') && word != "-" => return None,
            _ if prompt.is_none() => prompt = Some(word),
            _ => return None,
        }
    }
    Some(Launch {
        task: prompt.and_then(|p| task_key(cwd, p)),
        direct_output,
    })
}

const VALUE_FLAGS: &[&str] = &[
    "-c",
    "--config",
    "-m",
    "--model",
    "-s",
    "--sandbox",
    "-o",
    "--output-last-message",
    "--output-schema",
    "--enable",
    "--disable",
    "--add-dir",
    "--color",
    "-i",
    "--image",
    "-p",
    "--profile",
];

/// Read only the first simple command in the shell's recorded argv. Ignore
/// everything after an operator, including redirects and follow-up diagnostics.
/// No shell evaluation, expansion, or file access takes place here.
fn first_command(source: &str) -> Option<(Vec<String>, bool)> {
    let mut words = vec![];
    let mut word = String::new();
    let mut quote = None;
    let mut direct = true;
    let mut chars = source.trim().chars();
    while let Some(c) = chars.next() {
        match c {
            c if quote == Some(c) => quote = None,
            '\\' if quote != Some('\'') => {
                let next = chars.next()?;
                if next != '\n' {
                    if quote == Some('"') && !matches!(next, '$' | '`' | '"' | '\\') {
                        word.push('\\');
                    }
                    word.push(next);
                }
            }
            _ if quote.is_some() => word.push(c),
            '\'' | '"' => quote = Some(c),
            ';' | '|' | '&' | '>' | '<' | '\n' => {
                direct = c == '>' && word == "2" && chars.as_str() == "&1";
                if matches!(c, '<' | '>') && matches!(word.as_str(), "1" | "2") {
                    word.clear();
                }
                break;
            }
            _ if c.is_whitespace() => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            _ => word.push(c),
        }
    }
    if quote.is_some() {
        return None;
    }
    if !word.is_empty() {
        words.push(word);
    }
    Some((words, direct))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "00000000-0000-0000-0000-000000000001";
    const PROMPT: &str = "Проверь повторное сканирование и дай список замечаний.";
    const EVENT: &str =
        r#"{"type":"thread.started","thread_id":"00000000-0000-0000-0000-000000000001"}"#;

    fn run() -> Run {
        Run {
            key: "profile-b:1".into(),
            id: ID.into(),
            started_ms: 123_000,
            cwd: "/tmp/example".into(),
            prompt: PROMPT.into(),
        }
    }

    fn call() -> Call {
        Call {
            parent_key: "profile-a:1".into(),
            id: "call_1".into(),
            started_ms: 120_000,
            cwd: "/tmp/example".into(),
            command: format!("codex2 exec '{PROMPT}'"),
            output: String::new(),
        }
    }

    #[test]
    fn accepts_cli_banner_and_json_start_without_prompt() {
        let banner = format!("WARNING: startup\nOpenAI Codex v0.1.0\n-----\nworkdir: /tmp/example\nmodel: gpt\nsession id: {ID}\n-----\nuser\n");
        for output in [banner, EVENT.into()] {
            let launch = Call {
                command: r#"/bin/zsh -lc '"$HOME/.local/bin/codex2" exec -C /tmp/example --sandbox read-only - 2>&1'"#.into(),
                output,
                ..call()
            };
            assert_eq!(
                match_runs(&[run()], &[launch]),
                vec![Link {
                    child_key: run().key,
                    parent_key: call().parent_key,
                    call_id: call().id,
                    confirmed: true,
                }]
            );
        }
    }

    #[test]
    fn skips_known_cli_startup_notices_for_both_header_formats() {
        let notices = "warning: Untrusted project-local configuration is disabled.\n\
            Reading additional input from stdin. Close stdin to start the turn.\n\
            2026-01-01T10:01:02.345Z ERROR codex_core::example: startup\n\
            WARNING: This thread is configured to ask a human for approval.\n\
            - To review requests yourself, run this turn from the TUI.\n\
            - To change the thread's saved reviewer, see config.\n\
            - To disable approval prompts for this turn, see config.";
        let banner = format!("OpenAI Codex v1.2\nworkdir: /tmp\nsession id: {ID}");
        for header in [banner.as_str(), EVENT] {
            let launch = Call {
                command: "codex2 exec -".into(),
                output: format!("{notices}\n{header}"),
                ..call()
            };
            assert!(match_runs(&[run()], &[launch])[0].confirmed);
        }
    }

    #[test]
    fn prompt_cannot_supply_a_second_startup_header() {
        let banner = format!("OpenAI Codex v1.2\nworkdir: /tmp\nsession id: {ID}");
        for header in [banner.as_str(), EVENT] {
            for prefix in [
                "assistant",
                "note about the task",
                "WARNINGish",
                "assistant\nWARNING: startup",
            ] {
                let launch = Call {
                    command: "codex2 exec -".into(),
                    output: format!("{prefix}\n{header}"),
                    ..call()
                };
                assert!(match_runs(&[run()], &[launch]).is_empty(), "{prefix}");
            }
        }
    }

    #[test]
    fn unverified_output_does_not_confirm_a_link() {
        for output in [
            ID.into(),
            format!("The command returned session id: {ID}"),
            format!("session id: {ID}"),
            format!("OpenAI Codex v1\nuser\nsession id: {ID}"),
            format!("assistant reply\nOpenAI Codex v1\nsession id: {ID}"),
            format!("assistant reply\n{EVENT}"),
            format!("{{\"type\":\"item.completed\"}}\n{EVENT}"),
        ] {
            let links = match_runs(&[run()], &[Call { output, ..call() }]);
            assert!(!links[0].confirmed);
        }
    }

    #[test]
    fn rejects_other_id_or_fake_commands() {
        let wrong_id = Call {
            output: EVENT.replace(ID, "other"),
            ..call()
        };
        assert!(match_runs(&[run()], &[wrong_id]).is_empty());
        for prefix in [
            "echo codex2 exec",
            "grep codex2 exec",
            "codex2 exec --ephemeral",
            "cat file | codex2 exec",
            "codex2 exec resume",
            "codex2 exec --help",
            "/tmp/othercodex2 exec",
            "codex2 exec 'incomplete",
        ] {
            let fake = Call {
                command: format!("{prefix} '{PROMPT}'"),
                output: EVENT.into(),
                ..call()
            };
            assert!(match_runs(&[run()], &[fake]).is_empty(), "{prefix}");
        }
    }

    #[test]
    fn matches_full_task_in_effective_directory_even_with_output_redirects() {
        let launch = Call {
            cwd: "/tmp/other".into(),
            command: format!(
                r#"/bin/zsh -lc '/usr/bin/codex2 exec -C "/tmp/example/" --skip-git-repo-check -o output "{PROMPT}" 2>logs >output; cat output'"#
            ),
            ..call()
        };
        let mut target = run();
        target.prompt = PROMPT.replace(' ', "\n ");
        let links = match_runs(&[target], &[launch]);
        assert_eq!(links.len(), 1);
        assert!(!links[0].confirmed);
    }

    #[test]
    fn rejects_mismatched_cwd_short_prompt_and_substrings() {
        for command in [
            format!("codex2 exec --cd=/tmp/other '{PROMPT}'"),
            format!("codex2 exec 'extra {PROMPT}'"),
            format!("codex2 exec -o '{PROMPT}' -"),
            format!("codex2 exec -; echo '{PROMPT}'"),
        ] {
            assert!(match_runs(&[run()], &[Call { command, ..call() }]).is_empty());
        }
        let brief = Run {
            prompt: "ok".into(),
            ..run()
        };
        let short = Call {
            command: "codex2 exec ok".into(),
            ..call()
        };
        assert!(match_runs(&[brief], &[short]).is_empty());
    }

    #[test]
    fn probable_links_require_40_characters_and_20_alphanumerics_after_normalization() {
        for (letters, punctuation, matched) in [(20, 19, false), (19, 21, false), (20, 20, true)] {
            let prompt = format!(
                "   {}1{}   ",
                "я".repeat(letters - 1),
                ".".repeat(punctuation)
            );
            let launch = Call {
                command: format!("codex2 exec '{prompt}'"),
                ..call()
            };
            let target = Run { prompt, ..run() };
            let links = match_runs(&[target], &[launch]);
            assert_eq!(links.len(), usize::from(matched));
            assert!(links.iter().all(|link| !link.confirmed));
        }
    }

    #[test]
    fn requires_a_start_within_the_window_and_distinct_parent() {
        for output in [String::new(), EVENT.into()] {
            let launch = Call { output, ..call() };
            for delay in [-1, 0, 30_000, 30_001] {
                let target = Run {
                    started_ms: launch.started_ms + delay,
                    ..run()
                };
                assert_eq!(
                    match_runs(&[target], std::slice::from_ref(&launch)).len(),
                    usize::from((0..=30_000).contains(&delay))
                );
            }
        }
        let target = Run {
            key: call().parent_key,
            ..run()
        };
        assert!(match_runs(&[target], &[call()]).is_empty());
    }

    #[test]
    fn never_picks_one_of_two_equivalent_candidates() {
        let duplicate = Run {
            id: "other".into(),
            key: "profile-b:2".into(),
            ..run()
        };
        assert!(match_runs(&[run(), duplicate], &[call()]).is_empty());
        let second = Call {
            id: "call_2".into(),
            parent_key: "profile-a:2".into(),
            ..call()
        };
        assert!(match_runs(&[run()], &[call(), second]).is_empty());
        let confirmed = || Call {
            output: EVENT.into(),
            ..call()
        };
        let copy = Run {
            key: "profile-c:1".into(),
            ..run()
        };
        assert!(match_runs(&[run(), copy], &[confirmed()]).is_empty());
        assert!(match_runs(&[run()], &[confirmed(), confirmed()]).is_empty());
    }

    #[test]
    fn confirmed_metadata_has_priority_in_both_input_orders() {
        let definite = || Call {
            output: EVENT.into(),
            id: "exact".into(),
            ..call()
        };
        for calls in [[call(), definite()], [definite(), call()]] {
            let links = match_runs(&[run()], &calls);
            assert_eq!(links.len(), 1);
            assert_eq!(links[0].call_id, "exact");
            assert!(links[0].confirmed);
        }
    }

    #[test]
    fn simultaneous_launches_in_many_workspaces_keep_input_order() {
        let runs: Vec<_> = (0..300)
            .map(|i| Run {
                key: format!("cli:{i}"),
                id: format!("thread-{i}"),
                cwd: format!("/workspace/{i}"),
                ..run()
            })
            .collect();
        let calls: Vec<_> = (0..1000)
            .rev()
            .map(|i| Call {
                id: format!("exec-{i}"),
                command: format!(r#"/bin/zsh -lc "codex2 exec -C /workspace/{i} '{PROMPT}'""#),
                ..call()
            })
            .collect();

        let links = match_runs(&runs, &calls);
        assert_eq!(links.len(), runs.len());
        for (i, link) in links.iter().enumerate() {
            assert_eq!(link.call_id, format!("exec-{i}"));
            assert_eq!(link.child_key, runs[i].key);
            assert!(!link.confirmed);
        }
    }
}
