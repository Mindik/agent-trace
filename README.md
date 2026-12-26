# AgentTrace

English · [Русский](README.ru.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

AgentTrace is a local desktop app for following work across Codex Desktop, built-in agents and CLI sessions. Select a task to see who started each session, what was handed over and which model, reasoning effort and working directory were in use.

![A sample task moving from Desktop to a CLI session and a reviewer](docs/design/graph-en.png)

## Try a trace

Open **Settings → Open demo**. If the history is empty, the same button is on the start screen. The demo uses fictional sessions and works without a Codex account.

1. In **Activity**, select the reviewer on the graph. The panel below shows the handoff, the evidence for the link and the session events.
2. Select **codex2**, drag the playback slider back and open **Turn settings**. In the demo, the reasoning effort changes first and the model changes later. The token total covers the whole session. The context gauge estimates the latest measured usage.
3. Switch between **Feed**, **Graph** and **Timeline**. For a large task, expand a group, pan the canvas or fit the graph to the window. Active and failed sessions stay visible separately.

**History** finds earlier tasks. **Statistics** groups token usage by local session start date. **Workspaces** highlights concurrent sessions with write access to one directory. That alone does not establish a file conflict.

Choose **English** or **Русский** in **Settings → Language**. The first launch follows the system language for Russian and uses English otherwise. Messages, commands and paths from your profile stay in their original form.

## Connect local Codex profiles

AgentTrace starts with an empty list. Open the app normally, including after upgrading from a preview that found folders automatically. You only need to connect each folder once.

1. Click **Choose folder**. Select the Codex home folder containing `state_5.sqlite`, usually `~/.codex`. Hidden folders are shown in the picker. If Desktop and the CLI share this folder, add it once.
2. Enter a unique name, pick an icon and color, then click **Connect**. The first connection opens **Activity**.
3. For another account or installation with a separate folder, use **Settings → History sources → Add source**. You can rename a source without losing links. **Disconnect** pauses reading. **Edit → Remove source** forgets the folder and leaves Codex files in place.

Only the desktop viewer needs to be open. It doesn't start Codex or require a launcher. Without `thread_history_1.sqlite`, you can still see the session list, but the event feed is unavailable.

The viewer opens `state_5.sqlite` and `thread_history_1.sqlite` read-only and reads selected events from matching local session logs. SQLite may create temporary WAL sidecar files. Available fields depend on the Codex version and retained history. The visible window checks for updates every five seconds.

AgentTrace has no telemetry and needs no API keys. Session text and command output can contain secrets. Use the demo for screenshots and read the [data boundaries](docs/SECURITY.md) before sharing anything.

## Build from source

Use Node.js 24 with npm, stable Rust with Cargo, and the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/). On macOS install the Xcode command line tools. On Linux you need a C/C++ toolchain, GTK 3 and WebKitGTK 4.1. See the [Ubuntu package list](scripts/ci/linux-deps.sh).

```sh
git clone https://github.com/Mindik/agent-trace.git
cd agent-trace
npm run doctor
npm ci --ignore-scripts --no-audit
npm run tauri build -- --no-bundle -- --locked
./src-tauri/target/release/agent-trace
```

The app runs without a server. For an app bundle on macOS use `npm run package`. For a Debian package on Linux use `npm run tauri build -- --bundles deb`. The [release guide](docs/RELEASING.md) covers separate builds for Apple silicon and Intel Macs, Ubuntu 24.04 on x86-64 and ARM64, and checksum verification. The prebuilt Linux launcher requires glibc 2.39 or later. macOS preview builds have an ad hoc signature and no Apple notarization. Gatekeeper may block downloaded copies.

## How links are established

| Evidence | What it means |
| --- | --- |
| Built-in agent | Codex recorded a spawn edge or parent metadata. |
| CLI session ID | The first structured event or the startup banner identifies the child. |
| Launcher record | A local record joins a parent ID, child ID and launch time. |
| Probable link | One candidate matches the entire whitespace-normalized task, directory and a 30-second start window. |

Short prompts are excluded from text matching. Ambiguous matches can remain separate. Probable links are marked and count toward their group totals. AgentTrace does not infer intent or judge conversation quality. See [product behavior and limits](docs/PRODUCT.md).

### Optional launcher for redirected output

With an existing `codex2` executable on `PATH`, an agent can start a fresh task from a Codex session with `CODEX_THREAD_ID` set.

```sh
npm run build:launcher
./scripts/agent-trace-run exec -C "$PWD" --sandbox read-only "Review the latest change and report your findings"
```

This runs the actual CLI, which may use your account and send the task to its provider. The wrapper forwards the streams and records just the two IDs and start time when available, even if output is redirected. A normal terminal without a parent ID produces no link. It leaves profiles and prior history untouched.

## Development

Start with [Contributing](CONTRIBUTING.md) and [the agent guide](AGENTS.md). `npm run check` builds fresh assets and tests the Rust core, privacy checks and UI. `npm run test:window` exercises the native WebView on synthetic data. See [verification](.agents/skills/verify/SKILL.md) and [release preparation](docs/RELEASING.md).

[MIT](LICENSE) © Mindik · [Third-party notices](THIRD_PARTY_NOTICES.md)
