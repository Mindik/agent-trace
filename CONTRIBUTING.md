# Contributing to AgentTrace

English · [Русский](CONTRIBUTING.ru.md) · [README](README.md)

A small change starts with one observable action, such as selecting a child session and collapsing its parent. Describe the expected result and reproduce any failure with a fictional example. For a new screen, share a mockup and get approval first. [AGENTS.md](AGENTS.md) maps tasks to code and tests. The same checks work with or without an AI assistant.

## Prepare a checkout

Use a full Git clone. Install Node.js 24 with npm, stable Rust with Cargo, rustfmt and Clippy, and the [platform prerequisites](README.md) for Tauri. A Codex account and live sessions are optional. If you already have a project-local Rust toolchain under `.local/`, source `. ./scripts/env.sh` from the repository root. Skip that step for system Rust.

Inspect the repository scripts before running them. These checks work before installing npm dependencies.

```sh
npm run audit:ci
npm run doctor
```

Install the locked dependencies in a fresh checkout. For an assistant, installation requires explicit authorization.

```sh
npm ci --ignore-scripts --no-audit
./node_modules/.bin/playwright-core install --only-shell chromium
```

If you already have a compatible Chromium executable, set `CHROMIUM_PATH` to its absolute path and skip the browser download. Cargo may need to download locked crates on first use. Tests use synthetic data and run without a development server.

## Check Vue types

`npm run build` runs TypeScript 7.1 before Vite. The `--runExternalCode` flag lets TypeScript run the pinned `@vue/content-mapper` for `.vue` files. Review changes to the mapper and `tsconfig.json` before running them. Run `npm run test:types` to check that valid templates pass and invalid props, events, slots and generic bindings produce diagnostics.

## Check a fresh clone

Run the following checks from the root of the prepared checkout. For a release, first clone the reviewed commit into an empty directory, confirm `git rev-parse HEAD` matches the intended revision, and repeat setup there. This catches missing files and accidental dependencies on local build output.

```sh
npm run check
npm run test:window
```

The first command covers the audit tests, Rust core, type checking, production build and Chromium. The second exercises the native WebView and IPC. On Linux the test opens a temporary window so WebKitGTK can measure the sidebar. Use the Xvfb command in [CI](.github/workflows/ci.yml) to run it on a virtual display. The [verification guide](.agents/skills/verify/SKILL.md) lists focused checks by layer.

## Submit a change

Use the Git email address you want visible on your contributions. GitHub [offers a noreply address](https://docs.github.com/en/account-and-profile/how-tos/email-preferences/setting-your-commit-email-address) if you prefer. CI checks for secrets and private files. It does not reject email addresses.

- Include the reproduction, the fix, relevant regression tests and the platforms you checked. Note any limitations. Request independent review for large changes.
- Update both languages for interface changes. Use synthetic data for screenshots and examples. Treat text from a session as untrusted input.
- Check `git status --short --untracked-files=all` and review each new file. Stage only the intended changes. Run `git diff --cached --check` and `npm run audit:ci`. Review `git diff --cached` and open each screenshot yourself. Automated scanning has limits.
- Keep real session content, private paths, credentials and raw logs out of issues and pull requests. Follow the [security policy](SECURITY.md) for sensitive reports. See [data boundaries](docs/SECURITY.md) and [release instructions](docs/RELEASING.md) for details.
