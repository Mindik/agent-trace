# Building and releasing AgentTrace

[English README](../README.md) · [Русская версия](../README.ru.md)

## Review a change

[CI](../.github/workflows/ci.yml) runs on pull requests, pushes to `main`, and merge queue checks. Require the **Verify** check on `main`. Protect existing `v*` tags from updates and deletion with a separate [tag ruleset](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/creating-rulesets-for-a-repository). Review workflow changes before merging them.

The job checks out the full history and runs `npm run audit:ci` before installing dependencies. It checks version consistency, formatting and Clippy on both crates, runs the core and desktop tests, builds the Vue interface, tests it in Chromium, and exercises the native WebView under Xvfb. It uses synthetic profiles. Keep real logs, screenshots and signing credentials out of commits, CI and release notes.

Both workflows use `npm run audit:ci` to check for secrets, paths and private files. Email addresses do not block CI or packaging. The maintainer runs `npm run audit:public` locally before publication. Review any address findings as described in the [publication checklist](PUBLICATION.md).

Release packaging reads locked Cargo sources for the runner's target and writes `RUST_NOTICES.txt` into the app and launcher archive. These notices include upstream authors' public license credits. Review dependency and notice changes together. Build-time and development tools are outside the runtime list.

The Linux release script omits the [prebuilt Tauri media plugin](https://github.com/tauri-apps/tauri/pull/16711). AgentTrace does not enable the asset protocol that uses it. The script updates package metadata and verifies the unpacked files. Revisit this step before enabling `asset://` media.

## Build a preview

Open **Actions → Release → Run workflow**, select a reviewed branch and run it. A manual run builds artifacts without creating a tag or GitHub release. The workflow must already exist on the default branch. The [Release workflow](../.github/workflows/release.yml) repeats CI and runs native builds on [GitHub-hosted runners](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).

Each runner exercises the packaged launcher with a synthetic CLI. Both Mac runners check the app and launcher architectures with `lipo` and test the native WebView.

Download the combined **AgentTrace** artifact within seven days. It contains `SHA256SUMS` and eight files.

| Platform | Desktop app | Optional launcher |
| --- | --- | --- |
| macOS, Apple silicon | `AgentTrace-macos-arm64.zip` | `agent-trace-run-macos-arm64.tar.gz` |
| macOS, Intel | `AgentTrace-macos-x64.zip` | `agent-trace-run-macos-x64.tar.gz` |
| Ubuntu 24.04, x86-64 | `AgentTrace-linux-amd64.deb` | `agent-trace-run-linux-amd64.tar.gz` |
| Ubuntu 24.04, ARM64 | `AgentTrace-linux-arm64.deb` | `agent-trace-run-linux-arm64.tar.gz` |

The macOS binaries use ad hoc signatures and have no Apple notarization. Gatekeeper may block them. Use a local source build if your Mac requires a trusted developer signature. Linux packages use the Ubuntu 24.04 system libraries. The prebuilt launcher requires glibc 2.39 or later on both architectures. Check compatibility before recommending them on other distributions.

The [English](../README.md) and [Russian](../README.ru.md) installation guides explain how to verify one download. For the release review, extract the combined artifact and verify all eight files in the same directory.

```sh
# macOS
shasum -a 256 -c SHA256SUMS

# Linux
sha256sum --check SHA256SUMS
```

These hashes detect missing files and changes since the manifest was generated. Check the source commit and the workflow run separately. Try the app with its built-in example on each supported platform. Check language switching, navigation to a child session, graph fitting and playback. Inspect the archives, notices and screenshots for anything private. The workflow remaps Rust build paths and scans all regular files in the staged packages. Automated checks can miss sensitive content.

## Prepare a draft

1. Set the same `X.Y.Z` version in `package.json`, `package-lock.json`, `src-tauri/tauri.conf.json` and both Cargo manifests. Refresh both Cargo lockfiles. Update the versioned download and checksum links in both READMEs. Use the exact tag for a pre-release because GitHub excludes pre-releases from the latest stable download. Run `bash scripts/ci/check-version.sh vX.Y.Z` with the actual tag, then run the checks above.
2. Merge the reviewed commit into `main`. Check the public author and tagger identity before pushing a new release tag. The new tag and its metadata become visible to repository readers immediately, even while the release remains a draft.
3. When authorized to create the tag, push only the new `vX.Y.Z` tag at the reviewed commit. The workflow checks the version, requires the commit to be on `main`, reruns CI and rebuilds all targets. A moved or deleted tag does not trigger a new draft.
4. Only the final **Draft release** job has write access. It rechecks the tag object and hashes, then uses [`gh release create --verify-tag --draft`](https://cli.github.com/manual/gh_release_create) without checking out or running repository code. It never publishes the release.
5. Inspect the draft, its nine attachments and the checksums. Write release notes with user-visible changes, supported platforms, known limitations and signing status. For a preview, mark the draft as a pre-release before publishing. Publish manually after approval. If a previous run left a partial draft, review it first. The workflow does not overwrite existing releases.
6. While signed out, open the published release and verify the download links in both READMEs. Check the downloaded packages against the published manifest and try the single-file commands with only one package present.
