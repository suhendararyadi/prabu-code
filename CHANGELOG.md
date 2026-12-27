# Changelog

All notable changes to **Prabu Code** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
