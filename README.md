# AgentTrace

English · [Русский](README.ru.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

AgentTrace is a local desktop app for following work across Codex Desktop, built-in agents and CLI sessions. Select a task to see who started each session, what was handed over and which model, reasoning effort and working directory were in use.

![A sample task moving from Desktop to a CLI session and a reviewer](docs/design/graph-en.png)

## Download [v0.1.1](https://github.com/Mindik/agent-trace/releases/tag/v0.1.1) · Pre-release

Choose **one** desktop app. The separate `agent-trace-run` launcher is optional. No terminal setup or API key is needed to view sessions.

| System | Processor | Download |
| --- | --- | --- |
| macOS | Apple silicon | [AgentTrace-macos-arm64.zip](https://github.com/Mindik/agent-trace/releases/download/v0.1.1/AgentTrace-macos-arm64.zip) |
| macOS | Intel | [AgentTrace-macos-x64.zip](https://github.com/Mindik/agent-trace/releases/download/v0.1.1/AgentTrace-macos-x64.zip) |
| Ubuntu 24.04 | Intel / AMD (x86-64) | [AgentTrace-linux-amd64.deb](https://github.com/Mindik/agent-trace/releases/download/v0.1.1/AgentTrace-linux-amd64.deb) |
| Ubuntu 24.04 | ARM64 | [AgentTrace-linux-arm64.deb](https://github.com/Mindik/agent-trace/releases/download/v0.1.1/AgentTrace-linux-arm64.deb) |

On a Mac, check **Apple menu → About This Mac**. An Apple M-series chip means Apple silicon. On Ubuntu, `dpkg --print-architecture` prints `amd64` or `arm64`.

<details>
<summary>Verify a single download with SHA-256</summary>

Save [SHA256SUMS](https://github.com/Mindik/agent-trace/releases/download/v0.1.1/SHA256SUMS) next to the file. Open a terminal in that folder and run the command for your system. Replace the example filename with the exact name from the table.

**macOS**

```sh
grep -F '  AgentTrace-macos-arm64.zip' SHA256SUMS | shasum -a 256 -c -
```

**Ubuntu**

```sh
grep -F '  AgentTrace-linux-amd64.deb' SHA256SUMS | sha256sum -c -
```

Expect your filename followed by `OK`. If verification fails, stop and check the file and release version.

</details>

**macOS.** Unzip the download, move `AgentTrace.app` to Applications and open it. This preview has an ad hoc signature and no Apple notarization. If macOS cannot verify the developer, [review Apple's guidance](https://support.apple.com/en-us/102445). Only approve the app in **System Settings → Privacy & Security** if you trust the source. Stop if macOS reports malware.

**Ubuntu.** Open the DEB with App Center and install it. Alternatively, in the download folder run `sudo apt install ./AgentTrace-linux-amd64.deb` using your package's filename. Launch **AgentTrace** from the app menu.

## Try a trace

Open **Settings → Open demo**. If the history is empty, the same button is on the start screen. The demo uses fictional sessions and works without a Codex account.

1. In **Activity**, select the reviewer on the graph. The panel below shows the handoff, the evidence for the link and the session events.
2. Select **codex2**, drag the playback slider back and open **Turn settings**. In the demo, the reasoning effort changes first and the model changes later. The token total covers the whole session. The context gauge estimates the latest measured usage.
3. Switch between **Feed**, **Graph** and **Timeline**. For a large task, expand a group, pan the canvas or fit the graph to the window. Active and failed sessions stay visible separately.

**History** finds earlier tasks. **Statistics** groups token usage by local session start date. **Workspaces** highlights concurrent sessions with write access to one directory. That alone does not establish a file conflict.

Choose **English** or **Русский** in **Settings → Language**. The first launch follows the system language for Russian and uses English otherwise. Messages, commands and paths from your profile stay in their original form.

## Connect local Codex profiles

If you opened the demo, click **Exit demo**. AgentTrace starts with no connected folders. Choose each folder once, including after upgrading from a preview that found folders automatically.

1. Click **Choose folder**. Select the Codex home folder containing `state_5.sqlite`, usually `~/.codex`. Hidden folders are shown in the picker. If Desktop and the CLI share this folder, add it once.
2. Enter a unique name, pick an icon and color, then click **Connect**. The first connection opens **Activity**.
3. For another account or installation with a separate folder, use **Settings → History sources → Add source**. You can rename a source without losing links. **Disconnect** pauses reading. **Edit → Remove source** forgets the folder and leaves Codex files in place.

Only the desktop viewer needs to be open. It doesn't start Codex or require a launcher. Without `thread_history_1.sqlite`, you can still see the session list, but the event feed is unavailable.

The viewer opens `state_5.sqlite` and `thread_history_1.sqlite` read-only and reads selected events from matching local session logs. SQLite may create temporary WAL sidecar files. Available fields depend on the Codex version and retained history. The visible window checks for updates every five seconds.

### Task sidebar in the development build

Switch between **Projects** and **Activity** above the task list. **Projects** uses assignments from Codex, including the optional `.codex-global-state.sqlite` in a connected folder. Projects can share a directory. Tasks without a confirmed assignment appear under **No project**. You can pin a project or a long-running task, then expand **Inactive** to browse earlier tasks. Drag the divider to resize the list or double-click to reset its width. These controls are new since the v0.1.1 downloads.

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

The app runs without a server. For an app bundle on macOS use `npm run package`. For a Debian package on Linux use `npm run tauri build -- --bundles deb`. See the [release guide](docs/RELEASING.md) for packaging and verification.

## How links are established

| Evidence | What it means |
| --- | --- |
| Built-in agent | Codex recorded a spawn edge or parent metadata. |
| CLI session ID | The first structured event or the startup banner identifies the child. |
| Launcher record | A local record joins a parent ID, child ID and launch time. |
| Probable link | One candidate matches the entire whitespace-normalized task, directory and a 30-second start window. |

Short prompts are excluded from text matching. Ambiguous matches can remain separate. Probable links are marked and count toward their group totals. AgentTrace does not infer intent or judge conversation quality. See [product behavior and limits](docs/PRODUCT.md).

### Optional launcher for redirected output

An agent can start a new task from a Codex session with `CODEX_THREAD_ID` set and an existing `codex2` executable on `PATH`. The Linux launcher requires glibc 2.39 or later.

If you downloaded the matching `agent-trace-run` archive, extract it. From that folder, specify your project's absolute path after `-C`.

```sh
./agent-trace-run exec -C "/path/to/project" --sandbox read-only "Review the latest change and report your findings"
```

To build the launcher from source and review AgentTrace itself, run these commands from the repository root.

```sh
npm run build:launcher
./scripts/agent-trace-run exec -C "$PWD" --sandbox read-only "Review the latest change and report your findings"
```

This runs the actual CLI, which may use your account and send the task to its provider. The wrapper forwards the streams and records just the two IDs and start time when available, even if output is redirected. A normal terminal without a parent ID produces no link. It leaves profiles and prior history untouched.

## Development

Start with [Contributing](CONTRIBUTING.md) and [the agent guide](AGENTS.md). `npm run check` builds fresh assets and tests the Rust core, privacy checks and UI. `npm run test:window` exercises the native WebView on synthetic data. See [verification](.agents/skills/verify/SKILL.md) and [release preparation](docs/RELEASING.md).

[MIT](LICENSE) © Mindik · [Third-party notices](THIRD_PARTY_NOTICES.md)
