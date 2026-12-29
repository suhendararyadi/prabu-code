# Architecture

Prabu Code is structured as a thin native Android shell supervising a local Rust orchestrator daemon and a static mobile-first React SPA served over loopback HTTP/WebSocket.

```
┌──────────────────────────────────────────────────────────┐
│ Android Shell (com.prb.cc, pure platform Java, API 28+)  │
│  MainActivity (WebView + PrabuHost JS bridge)            │
│  PrabuService (ForegroundService + WakeLock + DNS sync)  │
│  SecretVault (AndroidKeyStore AES-256-GCM)               │
│  ApkFileProvider (read-only OTA APK ContentProvider)     │
└───────────────────────────┬──────────────────────────────┘
                            │ spawns & supervises
                            ▼
┌──────────────────────────────────────────────────────────┐
│ prabu-daemon (Rust / Axum on 127.0.0.1:45207)            │
│  REST API + /ws/events + /ws/pty/:id                     │
│  Static SPA served from writable files/web/              │
│  Hybrid 2-Tier OTA engine (Web Hot-OTA + APK downloader) │
└──┬─────────────┬─────────────┬──────────────┬────────────┘
   │             │             │              │
   ▼             ▼             ▼              ▼
prabu-core   prabu-pty   prabu-agents    prabu-box
SQLite WAL   POSIX PTY   ACP v1 / CLI    .deb prefix rewriter
Git worktree OSC 7501    Direct LLM/SSH  Verified CLI installers
ContextBoard                             prabu-ctl (MCP 9 tools)
```

## Key Design Decisions

### 1. Pure Native ARM64 (Zero PRoot)
- `prabu-daemon`, `prabu-box`, and `prabu-ctl` are cross-compiled for `aarch64-linux-android` with `-Wl,-z,max-page-size=16384` (16 KB page-size compatible for Android 15/16) and packaged under `lib/arm64-v8a/lib*.so` with `extractNativeLibs="true"`.
- `RuntimeInstaller.java` symlinks `prabu-box` (`pkg`, `prabu`) and `prabu-ctl` into `$PREFIX/bin`.
- Bionic-native packages (`opencode`, `git`, `bash`, `dash`, `ssh`, etc.) are installed by `prabu-box`, which rewrites the exact 10-byte prefix `com.termux` to `com.prb.cc` (or `com.prb.dv` for `--dev`) without shifting ELF or string offsets.
- Official Linux ARM64 CLIs that depend on glibc (e.g., Claude Code) are launched directly via Termux's native `glibc` dynamic linker (`ld-linux-aarch64.so.1`) — zero PRoot syscall interception.
- `NetworkConfigWriter.java` registers a live Android `ConnectivityManager.NetworkCallback` to keep `$PREFIX/etc/resolv.conf` and `$PREFIX/glibc/etc/resolv.conf` synchronized across Wi-Fi / cellular switches.

### 2. Agent Execution & Inter-Agent Orchestration
- **Unified Engine Registry (`prabu-box/src/engines.rs`)**: Tracks status, prerequisites, SHA-256 checksums, wrappers, and 1-tap installers for all **12 native CLI engines** via `/api/engines/status` and `/api/engines/:id/install`.
- **ACP v1 (`acp.rs`)**: Stdio JSON-RPC 2.0 client supporting persistent sessions, dynamic `configOptions` (model/mode switching), session resume, provider-aware auth hints, and permission routing. Used for **OpenCode**, **AGY CLI**, **Kilo Code**, **Qwen Code**, **Kimi Code**, **MiniMax Code**, **DeepSeek Harness**, **OpenClaw**, and **Hermes Agent**.
- **Claude Code (`claude_cli.rs`)**: Runs the unmodified official binary in structured streaming mode (`-p --output-format stream-json --verbose --include-partial-messages`) with `--resume` continuity and `--mcp-config`. Preserves OAuth credentials in `~/.claude/`.
- **Codex CLI (`codex_cli.rs`)**: Runs the official static musl binary via `codex exec --json` (and `resume`), preserving `~/.codex/auth.json`.
- **ZCode (`zcode_cli.rs`)**: Runs `@zcode/cli` (built natively via Node.js 24 LTS + `pnpm` from `zai-org/ZCode`) via `zcode --output-format stream-json --cwd <wt> [--resume <sid>] --prompt <text>`.
- **Terminals in chat (`prabu-daemon/src/claude_terminal.rs`, `engine_terminal.rs`)**: What is said in the terminals of Claude Code, OpenCode, AGY and Codex is copied into the session from the files the engine itself keeps, every two seconds and before anything reads the session. Claude reports its conversation through a hook. AGY and Codex are recognised by the file they have open. OpenCode has one database for all, where a conversation belongs to the terminal in which Enter was pressed just before its message. Chat continues the conversation that was last written in.
- **Blocked system calls (`prabu-daemon/src/blocked_calls.rs`)**: Android ends a program that uses a system call outside its list for apps. Codex does so in its terminal, where the daemon binary runs it under `ptrace` and lets such a call fail with `ENOSYS`, on which Codex takes another way. Only threads of Codex are traced, not the commands it runs.
- **Direct LLM (`direct_llm.rs`)**: Built-in tool-calling loop supporting Anthropic, Gemini, OpenAI, OpenRouter, Ollama, and offline `mock` testing.
- **MCP Server (`prabu-mcp` / `prabu-ctl`)**: Registers 11 orchestration tools (`prabu_session_list`, `prabu_session_read`, `prabu_spawn_worker`, `prabu_handoff`, `prabu_send_message`, `prabu_wait`, `prabu_board_read`, `prabu_board_write`, `prabu_git_diff`, `prabu_process_list`, `prabu_process_stop`).
- **Undo (`prabu-daemon/src/undo.rs`, `prabu-core/src/checkpoint.rs`)**: Every chat turn is enclosed by two snapshots of the project folder, kept as Git trees in `data/checkpoints/<worktree id>`. That repository is separate from the project's own, whose index, branches and history are never touched. Differences become a `files_changed` event. Going back takes a snapshot first, is refused while an agent works in the folder, and is not available to agents.
- **Changes elsewhere (`prabu-daemon/src/outside.rs`)**: Undo ends at the project folder. After a turn, the paths in its tool calls lead to the other repositories and files the agent worked on, and what changed there since the turn started becomes a `changed_outside` event. Temporary, hidden and system folders are left out.
- **Running programs (`prabu-daemon/src/running.rs`, `prabu-core/src/processes.rs`)**: Read from `/proc` on request, nothing is registered beforehand, so programs that outlived their chat or a restart of the daemon are found too. Processes are grouped under what the daemon started, or else by terminal session. Ports come from copies of a program's sockets (`pidfd_getfd`), because Android does not let apps read `/proc/net`.
- **Context Board**: Project-scoped Markdown files under `.prabu/context/{PLAN,DECISIONS,BOARD}.md`, guarded against path traversal.

### Supervision and tests
- **Supervision (`PrabuService.java`, `RestartPolicy.java`)**: The service starts the daemon again whenever it ends, with waits that grow from 1.5 seconds to five minutes. A run of a minute counts as healthy and starts over. From the fourth failure in a row the notification shows the exit code and the last line of output. Opening the app or tapping "Retry now" ends the wait. Until the daemon answers, `MainActivity` shows a waiting page.
- **Web UI (`web/src/`)**: `App.tsx` puts the panes and dialogs together. Its state lives in `hooks/`: `useWorkspace` (projects, sessions, the open chat, live events), `usePanes` (what is open at which width), `useUpdates`, `usePackageJob`, `useTheme` and `useBackButton`.
- **UI tests (`web/tests/`)**: `run.ts` gives each flow in `flows/` a daemon, project and home folder of its own, with a shell script in place of Claude Code. `page.tsx` mounts the real app in a simulated window (happy-dom) and the flow clicks through it. They run on the tablet itself too. Layout is not covered, because nothing is drawn.

### 3. Hybrid 2-Tier OTA System
- **Tier 1 — Web Hot-OTA (`prabu-web-vX.Y.Z.tar.gz`)**:
  - `prabu-daemon` serves the SPA from writable `files/web/`.
  - On update, `ota.rs` streams the archive (32 MB cap), checks the signature, enforces exact SHA-256 verification, rejects path traversal (`..`, absolute paths), symlinks, hardlinks, and device nodes, stages into `files/web.staging`, writes `.ota_meta`, backs up the active bundle to `files/web.backup`, and swaps atomically.
  - HTML responses include `Cache-Control: no-cache, no-store, must-revalidate` so WebView immediately renders the new bundle.
  - `RuntimeInstaller.java` preserves any Web Hot-OTA bundle whose `base_app_version` matches the installed APK and whose version is newer than `STAMP_VERSION`.
  - The manifest carries an RSA signature over version, minimum app version and SHA-256, made by `scripts/SignUpdate.java` with the key of the APK. `PrabuService` reads the public key from the certificate of the installed APK and passes it on as `PRABU_UPDATE_KEY`, so that forks and dev builds take updates from their own maker only. The key is a repository secret: whoever can change workflows in the repository can sign.
- **Tier 2 — In-App APK 1-Tap Updater (`PrabuCode-vX.Y.Z-arm64.apk`)**:
  - Downloads to `files/data/updates/` (160 MB cap) with strict SHA-256 verification before renaming from `.part`.
  - `ApkFileProvider` shares only canonical `.apk` files inside `files/data/updates/` read-only to Android's package installer.
  - On Android 8+, if `canRequestPackageInstalls()` is false, `MainActivity` opens the system permission screen and automatically resumes installation upon return.
- **Default Feed**: Pre-configured to `suhendararyadi/prabu-code` (resolves to GitHub Releases `latest/download/manifest.json`), overridable via `PRABU_OTA_FEED_URL` or in **Settings → System → Updates**.

### 4. Security Boundaries
- Daemon binds strictly to `127.0.0.1:45207`.
- Every `/api/*` and `/ws/*` endpoint enforces a 256-bit random token (Bearer header, `HttpOnly; SameSite=Strict` cookie, or query token on initial bootstrap) plus `Host` / `Origin` checks against DNS rebinding and CSRF.
- Agents and terminals get a per-session `PRABU_TOKEN` limited to the routes in `auth::agent_may_call`. It is not a sandbox, because all processes share the app's UID.
- The `PrabuHost` Android JavaScript bridge requires a per-launch capability token (`__PRABU_CAP__`).
- API keys are encrypted at rest with `AndroidKeyStore` (AES-256-GCM) and kept in daemon memory only while running.
