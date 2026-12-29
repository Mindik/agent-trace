# AgentTrace development plan

## Current scope

Follow one local Codex task from Desktop through built-in agents and CLI sessions. In the demo, select a child on the graph, inspect its launch evidence, move back in time and compare the model and reasoning effort with the latest turn. The same selection should survive a language change. See [product behavior](docs/PRODUCT.md) and [data boundaries](docs/SECURITY.md).

The desktop viewer, optional CLI launcher and synthetic demo are implemented. The first release targets Apple silicon, Intel Macs and Ubuntu 24.04 on x86-64 and ARM64. The interface and contributor guides support English and Russian. Keep unsupported histories explicit. Do not infer agent intent from messages.

The viewer starts with no sources. The native picker connects one Codex folder at a time. Exercise cancellation, validation, per-source appearance, restart, disconnection and removal before shipping.

The task sidebar is resizable with Projects and Activity views. Verify that two projects sharing a directory stay separate, that pinned tasks survive a project rename and that removing a source clears its saved pins. On macOS, drag the divider across both panes and check that text selection starts only when you drag on the text itself. Recheck both the direct catalog and the optional Desktop membership data when Codex changes its schema.

## Before distribution

The current preview is `v0.2.0`. Both READMEs link directly to the four desktop downloads and explain how to check a single file. Keep the optional launcher separate from the first-run path.

- Work from a full clean clone. Run the [verification checklist](.agents/skills/verify/SKILL.md) with synthetic data.
- Inspect all tracked assets and history, rerun the privacy audit and review dependency alerts. Use the [publication checklist](docs/PUBLICATION.md) before changing repository visibility.
- Build a manual [release preview](docs/RELEASING.md). Check its eight files and checksums, packaged notices and native behavior. Keep the ad hoc macOS signature limitation visible to users.
- Request separate approval for changing visibility, creating a tag and publishing a release.

## Build checks

The Vue build uses TypeScript 7.1 and the pinned alpha of `@vue/content-mapper`. Keep the positive and negative template examples in `npm run test:types` passing when updating either package. Recheck the mapper pin when a stable version ships.

## Later

Prioritize reliability against new Codex schema versions, large session trees and missing evidence. The [long list](docs/LONG_LIST.md) records uncommitted ideas. Additional providers and semantic analysis are outside the current scope.
