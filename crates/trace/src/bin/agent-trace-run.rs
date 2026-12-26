//! Run a fresh codex2 task, recording only its parent, child and launch time.
use agent_trace_core::{links::session_header, receipts};
use std::{
    env,
    ffi::OsStr,
    io::{self, BufRead, BufReader, Read, Write},
    process::{self, Command, ExitStatus, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.first().map(|arg| arg.as_os_str()) != Some(OsStr::new("exec")) {
        eprintln!("Usage: agent-trace-run exec [codex2 exec arguments...]");
        process::exit(2);
    }

    let mut flags = args.iter().take_while(|arg| *arg != "--");
    let json = flags.clone().any(|arg| arg == "--json");
    let fresh = !flags.any(|arg| {
        matches!(
            arg.to_str(),
            Some("resume" | "fork" | "review" | "help" | "--ephemeral")
        )
    });
    let parent = env::var("CODEX_THREAD_ID")
        .ok()
        .filter(|id| fresh && !id.is_empty());
    let mut command = Command::new("codex2");
    command.args(&args);
    if parent.is_some() {
        // The other stream may contain the final answer. Leave it inherited.
        if json {
            command.stdout(Stdio::piped());
        } else {
            command.stderr(Stdio::piped());
        }
    }

    let started_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let mut child = command.spawn().unwrap_or_else(|error| {
        eprintln!("agent-trace-run: could not start codex2");
        process::exit(if error.kind() == io::ErrorKind::NotFound {
            127
        } else {
            126
        });
    });

    let forwarded = match (parent, child.stdout.take(), child.stderr.take()) {
        (Some(parent), Some(output), _) => {
            forward(output, io::stdout().lock(), &parent, started_ms, true)
        }
        (Some(parent), _, Some(output)) => {
            forward(output, io::stderr().lock(), &parent, started_ms, false)
        }
        _ => Ok(()),
    };
    let code = child.wait().map(exit_code).unwrap_or(1);
    process::exit(if code == 0 && forwarded.is_err() {
        1
    } else {
        code
    });
}

fn exit_code(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return 128 + signal;
    }
    status.code().unwrap_or(1)
}

// Flush every read, including partial lines and non-UTF-8 data. The header
// reader can safely drop its lookahead because those bytes are already sent.
struct Relay<R, W>(R, W);

impl<R: Read, W: Write> Read for Relay<R, W> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(buf)?;
        self.1.write_all(&buf[..n])?;
        self.1.flush()?;
        Ok(n)
    }
}

fn forward(
    src: impl Read,
    dest: impl Write,
    parent: &str,
    started_ms: i64,
    json: bool,
) -> io::Result<()> {
    let mut stream = Relay(src, dest);
    if let Some(child) = read_header(&mut stream, json)? {
        let _ = receipts::record(parent, &child, started_ms);
    }
    io::copy(&mut stream, &mut io::sink())?;
    Ok(())
}

fn read_header(stream: impl Read, json: bool) -> io::Result<Option<String>> {
    // Match the history parser's limits, including for unterminated lines.
    let mut header = String::new();
    for line in BufReader::new(stream.take(24 * 4098)).split(b'\n').take(24) {
        let bytes = line?;
        let Ok(line) = std::str::from_utf8(&bytes) else {
            return Ok(None);
        };
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.len() > 4096 {
            return Ok(None);
        }
        header.push_str(line);
        header.push('\n');

        let line = line.trim_start();
        if line.starts_with('{') || line.starts_with("session id:") {
            if json != line.starts_with('{') {
                return Ok(None);
            }
            return Ok(session_header(&header));
        }
    }
    Ok(None)
}
