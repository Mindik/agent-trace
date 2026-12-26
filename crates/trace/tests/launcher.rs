//! Exercise the real launcher with an isolated PATH and no Codex profiles.
#![cfg(unix)]

use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::{Read, Write},
    net::Shutdown,
    os::{
        fd::OwnedFd,
        unix::{fs::PermissionsExt, net::UnixStream},
    },
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tempfile::{tempdir, TempDir};

const PARENT: &str = "00000000-0000-4000-8000-000000000001";
const CHILD: &str = "00000000-0000-4000-8000-000000000002";
const BANNER: &str =
    "OpenAI Codex v1.2\nworkdir: /tmp\nsession id: 00000000-0000-4000-8000-000000000002\n";
const START: &str =
    r#"{"type":"thread.started","thread_id":"00000000-0000-4000-8000-000000000002"}"#;

fn launcher(script: &str) -> (TempDir, Command) {
    let dir = tempdir().unwrap();
    let cli = dir.path().join("codex2");
    fs::write(&cli, format!("#!/bin/sh\nset -eu\n{script}\n")).unwrap();
    fs::set_permissions(cli, fs::Permissions::from_mode(0o700)).unwrap();

    let mut command = Command::new(env!("CARGO_BIN_EXE_agent-trace-run"));
    command
        .env_clear()
        .current_dir(dir.path())
        .env("PATH", dir.path())
        .env("AGENT_TRACE_LINK_DIR", dir.path().join("links"))
        .env("CODEX_THREAD_ID", PARENT)
        .env("BANNER", BANNER)
        .env("START", START);
    (dir, command)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn receipt(root: &Path) -> Value {
    let mut entries = fs::read_dir(root.join("links")).unwrap();
    let path = entries.next().unwrap().unwrap().path();
    assert!(entries.next().is_none());
    assert_eq!(path.extension().unwrap(), "json");
    let row: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(
        row,
        json!({"parent_id": PARENT, "child_id": CHILD, "started_ms": row["started_ms"]})
    );
    row
}

#[test]
fn records_before_completion_and_forwards_redirected_bytes_arguments_stdin_and_exit() {
    let (dir, mut cmd) = launcher(
        r#"
        printf '%s\377' "$BANNER" >&2
        printf '%s\000' "$@"
        IFS= read -r message
        printf '%s\376' "$message"
        printf 'done' >&2
        exit 19
    "#,
    );
    let root = dir.path();
    let stdout = root.join("out");
    let stderr = root.join("err");
    let args = [
        "exec",
        "--sandbox",
        "read-only",
        "private task $HOME 'one'\ntwo",
        "",
    ];
    let start = now_ms();
    let mut child = cmd
        .args(args)
        .stdin(Stdio::piped())
        .stdout(File::create(&stdout).unwrap())
        .stderr(File::create(&stderr).unwrap())
        .spawn()
        .unwrap();

    // The fake CLI waits for input. Its header and receipt must already be visible.
    let deadline = Instant::now() + Duration::from_secs(5);
    let visible = loop {
        let saved = fs::read_dir(root.join("links")).is_ok_and(|mut entries| {
            entries.any(|e| {
                e.unwrap()
                    .path()
                    .extension()
                    .is_some_and(|ext| ext == "json")
            })
        });
        if saved && fs::read(&stderr).unwrap() == [BANNER.as_bytes(), b"\xff"].concat() {
            break true;
        }
        if Instant::now() >= deadline || child.try_wait().unwrap().is_some() {
            break false;
        }
        thread::sleep(Duration::from_millis(10));
    };
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"private answer\n")
        .unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(19));
    assert!(visible);
    assert_eq!(
        fs::read(stdout).unwrap(),
        [args.join("\0").as_bytes(), b"\0private answer\xfe"].concat()
    );
    assert_eq!(
        fs::read(stderr).unwrap(),
        [BANNER.as_bytes(), b"\xffdone"].concat()
    );
    assert!((start..=now_ms()).contains(&receipt(root)["started_ms"].as_i64().unwrap()));
}

#[test]
fn json_uses_the_first_event_and_preserves_later_output() {
    let (dir, mut cmd) = launcher(
        r#"
        printf 'diagnostic\n' >&2
        printf '%s\n' "$START"
        printf '{"type":"item.completed","text":"private answer"}\n'
    "#,
    );
    let output = cmd.args(["exec", "--json", "-"]).output().unwrap();
    assert!(output.status.success());
    assert_eq!(output.stderr, b"diagnostic\n");
    assert_eq!(
        output.stdout,
        format!("{START}\n{{\"type\":\"item.completed\",\"text\":\"private answer\"}}\n")
            .as_bytes()
    );
    receipt(dir.path());
}

#[test]
fn malformed_start_does_not_hide_bytes_or_allow_a_second_start() {
    let (dir, mut cmd) = launcher(r#"printf '\377\n%100000s\n%s\n' '' "$START""#);
    let output = cmd.args(["exec", "--json", "-"]).output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        [
            b"\xff\n".as_slice(),
            &vec![b' '; 100000],
            format!("\n{START}\n").as_bytes()
        ]
        .concat()
    );
    assert!(!dir.path().join("links").exists());
}

#[test]
fn no_receipt_without_a_fresh_child_and_parent() {
    for args in [
        &["exec", "--ephemeral", "-"][..],
        &["exec", "resume", "--last"][..],
        &["exec", "--json", "resume", "--last"][..],
        &["exec", "-"][..],
    ] {
        let (dir, mut cmd) = launcher(r#"printf '%s' "$BANNER" >&2; printf '%s\n' "$START""#);
        if args == ["exec", "-"] {
            cmd.env_remove("CODEX_THREAD_ID");
        }
        let output = cmd.args(args).output().unwrap();
        assert!(output.status.success());
        assert_eq!(output.stderr, BANNER.as_bytes());
        assert_eq!(output.stdout, format!("{START}\n").as_bytes());
        assert!(!dir.path().join("links").exists());
    }
}

#[test]
fn never_uses_a_reply_or_a_later_event_as_a_header() {
    for (flag, script) in [
        ("-", r#"printf '%s' "$BANNER""#),
        ("-", r#"printf 'assistant\n%s' "$BANNER" >&2"#),
        ("-", r#"printf '%s\n' "$START" >&2"#),
        ("--json", r#"printf '%s' "$BANNER""#),
        (
            "--json",
            r#"printf '{"type":"item.completed"}\n%s\n' "$START""#,
        ),
        ("--json", r#"printf '%100000s\n%s\n' '' "$START""#),
    ] {
        let (dir, mut cmd) = launcher(script);
        let output = cmd.args(["exec", flag]).output().unwrap();
        assert!(output.status.success());
        assert!(!dir.path().join("links").exists(), "{script}");
    }
}

#[test]
fn failed_recording_keeps_both_streams_and_exit_status() {
    let (dir, mut cmd) = launcher(r#"printf '%s' "$BANNER" >&2; printf 'answer'; exit 7"#);
    fs::write(dir.path().join("links"), b"occupied").unwrap();
    let output = cmd.args(["exec", "-"]).output().unwrap();
    assert_eq!(output.status.code(), Some(7));
    assert_eq!(output.stdout, b"answer");
    assert_eq!(output.stderr, BANNER.as_bytes());
    assert_eq!(fs::read(dir.path().join("links")).unwrap(), b"occupied");
}

#[test]
fn closed_destination_fails_even_for_a_short_header() {
    for json in [true, false] {
        let script = if json {
            r#"printf '%s\n' "$START""#
        } else {
            r#"printf '%s' "$BANNER" >&2"#
        };
        let (_dir, mut cmd) = launcher(script);
        let (_reader, writer) = UnixStream::pair().unwrap();
        writer.shutdown(Shutdown::Write).unwrap();
        let output = OwnedFd::from(writer);
        cmd.arg("exec");
        if json {
            cmd.arg("--json").stdout(output);
        } else {
            cmd.stderr(output);
        }
        let output = cmd.output().unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
    }
}

#[test]
fn closed_destination_after_header_fails_even_if_cli_succeeds() {
    let (_dir, mut cmd) =
        launcher(r#"printf '%s\n' "$START"; read -r ready; printf 'private answer'"#);
    let (mut reader, writer) = UnixStream::pair().unwrap();
    let mut child = cmd
        .args(["exec", "--json"])
        .stdin(Stdio::piped())
        .stdout(OwnedFd::from(writer.try_clone().unwrap()))
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut header = [0; START.len() + 1];
    reader.read_exact(&mut header).unwrap();
    assert_eq!(&header, format!("{START}\n").as_bytes());
    // A parallel spawn can hold a copy of the reader. Disable writes on the
    // shared socket itself before allowing the fake CLI to send its reply.
    writer.shutdown(Shutdown::Write).unwrap();
    child.stdin.take().unwrap().write_all(b"ready\n").unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
}

#[test]
fn rejects_other_commands_before_running_codex2() {
    for args in [vec![], vec!["run"], vec!["resume", "--last"]] {
        let (dir, mut cmd) = launcher("printf called > called");
        let output = cmd.args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stderr.starts_with(b"Usage:"));
        assert!(!dir.path().join("called").exists());
    }
}
