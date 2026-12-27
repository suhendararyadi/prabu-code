# Changelog

All notable changes to **Prabu Code** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.1.0] - 2026-12-27

### Added
- **Expanded from 4 to 12 Native Android ARM64 CLI Engines** (zero PRoot):
  - **Kilo Code** (`kilo_cli`) — static ARM64 musl tarball from `Kilo-Org/kilocode` Releases with SHA-256 verification against `kilo-cli-SHA256SUMS`, ACP v1 (`kilo acp`), and TUI resume (`kilo --session <id>`).
  - **Qwen Code** (`qwen_cli`) — native Bionic Node 24 LTS (`@qwen-code/qwen-code`), ACP v1 (`qwen --acp`), and TUI resume (`qwen --resume <id>`).
  - **Kimi Code** (`kimi_cli`) — native Bionic Node 24 LTS (`@moonshot-ai/kimi-code`), ACP v1 (`kimi acp`), and TUI resume (`kimi --session <id>`).
  - **MiniMax Code** (`minimax_cli`) — native Bionic Node 24 LTS (`@minimax-ai/code`, bin `mcode`), ACP v1 (`mcode acp`), and TUI resume (`mcode --session <id>`).
  - **DeepSeek Harness** (`deepseek_cli`) — native Bionic Node 24 LTS (`@deepseek-ai/dsh`, bin `dsh`), ACP v1 (`dsh --profile acp`), and TUI (`dsh --profile tui`).
  - **OpenClaw** (`openclaw_cli`) — native Bionic Node 24 LTS (`openclaw`), ACP v1 (`openclaw acp`), and TUI resume (`openclaw tui --session <id>`).
  - **Hermes Agent** (`hermes_cli`) — native Bionic Python 3.14 + `uv` isolated venv (`hermes-agent` with git fallback), ACP v1 (`hermes acp`), and TUI resume (`hermes --resume <id>`).
  - **ZCode** (`zcode_cli`) — native Bionic Node 24 LTS + `pnpm` source build of `zai-org/ZCode` `@zcode/cli`, headless `stream-json` adapter (`zcode_cli.rs`), and TUI resume (`zcode --resume <id>`).
- **Unified Engine Registry & API**: Added `GET /api/engines/status`, `POST /api/engines/:id/install`, `"engines"` field in `GET /api/info`, `nodejs-lts` & `uv` package presets, and 6 new encrypted API key slots (`KILOCODE_API_KEY`, `DASHSCOPE_API_KEY`, `MOONSHOT_API_KEY`, `MINIMAX_API_KEY`, `DEEPSEEK_API_KEY`, `ZHIPU_API_KEY`).
- **Mobile-First 12-Engine UI**: Filter pills (`All` / `Installed` / `Not installed`) and `Terminal` buttons in Settings → Engines, collapsible extra API keys section, compact Home Canvas quick-pills with `More` bottom sheet, scrollable ready-first `NewSessionModal`, 12-engine `TerminalPane` launcher, and cross-engine `HandoffModal`.

## [1.0.0] - 2026-12-27

First public open-source release of Prabu Code.

### Added
- **Default Out-of-the-Box Auto-Update**: Pre-configured default OTA feed (`suhendararyadi/prabu-code`) resolving to GitHub Releases `latest/download/manifest.json` (overridable or disableable in **Settings → System → Updates**).
- **Hybrid 2-Tier OTA System**:
  - Instant SHA-256 verified **Web Hot-OTA** (`prabu-web-vX.Y.Z.tar.gz`) with atomic swap, rollback backup (`files/web.backup`), archive traversal/symlink rejection, and `Cache-Control: no-cache` HTML headers.
  - In-app **1-Tap APK Updater** via pure-platform `ApkFileProvider` + `REQUEST_INSTALL_PACKAGES` and automatic unknown-sources permission resume.
  - Release packaging script (`scripts/build-ota.sh`) and automated GitHub Actions release workflow (`.github/workflows/release.yml`) with keystore guard.
- **Mobile-First Agent UI**: Single-row header, slide-over edge-swipe drawer & inspector sheet, Home Canvas with quick-agent switcher & Instant Start, grouped/humanized tool activity timeline, smart auto-scroll FAB, floating composer with BottomSheet pickers, `Dark | Light | System` themes, monochrome text wordmark, and native Android Back integration.
- **Unified Native CLI Engines**: Built-in support for **Claude Code** (native `glibc`), **OpenCode** (ACP v1 & TUI with free promo models), **AGY CLI** (Google Antigravity ACP v1 & TUI), **Codex CLI** (static musl), Direct API providers, and Remote SSH Hosts inside one consolidated `Engines` tab.
- **Connected Multi-Agent Orchestration**: Handoff packets, parallel Git worktree workers, shared Context Board (`.prabu/context/{PLAN,DECISIONS,BOARD}.md`), and `prabu-ctl` MCP server (9 tools).
- **Open-Source Community Setup**: CI workflow (`ci.yml`), `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `docs/ARCHITECTURE.md`, and Issue/PR templates.
