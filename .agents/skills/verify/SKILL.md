---
name: verify
description: Verify AgentTrace changes on synthetic profiles, from Rust import and link evidence through Chromium and the native Tauri WebView.
---

# Verify a change

Start at the repository root. Read [the plan](../../../PLAN.md), [product behavior](../../../docs/PRODUCT.md) and [data boundaries](../../../docs/SECURITY.md). On a new machine follow [setup](../../../CONTRIBUTING.md). Use only synthetic inputs. Capture the expected result and the original failure before fixing it.

## Choose the closest check

| Layer | Command | Evidence |
| --- | --- | --- |
| Rust import and launcher | `npm run test:core` | Tests in [the core](../../../crates/trace/src/) and [integration suite](../../../crates/trace/tests/) |
| Native profile settings | `cargo test --locked --release --manifest-path src-tauri/Cargo.toml --lib --bins` | Synthetic folders, persistence, invalid input and concurrent instances |
| Vue and Chromium | `npm test` | Fresh production assets, demo and simulated IPC in [browser tests](../../../tests/browser.mjs) |
| Repository privacy | `npm run test:audit` and `npm run audit:ci` | Synthetic scanner cases and a separate check of this checkout |
| Combined checks | `npm run check` | Audit tests, core, types, production build and Chromium |
| Tauri integration | `npm run build && npm run test:window` | Rust IPC and the platform WebView on a temporary profile |

For a focused CLI regression, run the monitor test directly.

```sh
cargo test --locked --manifest-path crates/trace/Cargo.toml --test monitor contradictory_cli_headers_cannot_be_resolved_by_a_single_receipt
```

For a focused layout regression, rebuild before using the Node test runner directly. Both the runner and `npm run test:ui` read the existing `dist/` from disk.

```sh
npm run build && node --test --test-name-pattern='При расширении окна' tests/ui.mjs
```

## Observe the affected behavior

- **Connecting a folder.** The first screen stays empty until the user explicitly connects a source. Verify cancel, duplicate rejection, rename, restart, disable, reconnect and remove. Confirm the original database stays intact. The WebView harness substitutes the picker and isolates settings. Separately check the system picker with a hidden test directory on macOS and Linux.
- **Session detail.** Load an older page and seek to an early event. Refresh History, Statistics, Workspaces and Settings. The viewer should request no messages or command output on these pages. Return to Activity and verify the early event is still visible and new events appear at the end.

- **Import.** Try one profile and two with overlapping IDs. Refresh and restart. Expect no duplicate events, cross-profile reads or changes to the input database and logs. Check file contents before and after. SQLite may create WAL sidecars as described in the data boundaries.
- **Links.** Check a native child and an explicit CLI launch. Verify ambiguous launches stay unlinked, conflicting direct evidence cannot confirm a parent, and a probable match stays labeled as such. For launcher changes check redirected output, exit status and the receipt.
- **Interface.** In the demo select a child, collapse its branch and follow the selected path. Try fitting and panning the graph, seeking during playback and returning to live view. A missing measurement shows a dash. Embedded HTML stays text. Verify both languages, including accessible names. Keep a local synthetic screenshot such as `test-results/activity-wide.png` for layout changes.
- **Native window.** [The harness](../../../src-tauri/examples/check_window.rs) runs [DOM checks](../../../tests/native.js) in a real WebView. Linux needs a display or the Xvfb command in [CI](../../../.github/workflows/ci.yml). Report native navigation separately from Chromium layout checks. Verify visible packaged windows separately when relevant.

For a public release or a change of visibility, the maintainer runs `npm run audit:public` locally and reviews address findings. Never use that stricter mode as a contributor gate.

## Finish

Rerun the affected checks after the last edit. Inspect `git diff --check`, `git diff --cached --check` and `git status --short --untracked-files=all`. Verify every new module, fixture, script and linked document is included. For a release, repeat the [fresh clone check](../../../CONTRIBUTING.md#check-a-fresh-clone) on the exact commit.

Report the platform, action, expected and actual behavior, commands run and any unverified conditions. Include a synthetic screenshot for UI work. If a check fails intermittently, record the failure and the repeat results. Keep sensitive data and raw logs local.
