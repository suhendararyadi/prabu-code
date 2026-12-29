# Changelog

All notable changes to **Prabu Code** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.10.0] - 2026-12-29

### Security
- **Signed Web Updates**: updates of the interface are now signed with the same key as the app, and the app refuses any that are not. Before, only a checksum from the same place was compared. An older interface can no longer be offered as a new one either.

### Changed
- **Calmer Look**: text now comes in 8 sizes instead of 23 and corners in 7 shapes instead of 18. The smallest text is a little larger.

## [1.9.2] - 2026-12-28

### Changed
- **More Readable Text**: secondary and muted text has more contrast in the dark theme, and muted text in the light theme. All text colours now reach 4.5:1 on every background.

### Fixed
- **Engine That Kept Stopping**: after four crashes in a row the app no longer started its engine again until it was closed completely. Now it keeps trying, at most five minutes apart, and at once when you open the app. The notification says why the engine stopped and has a button to try again.
- **Browser Error at Start**: when the engine is not ready yet, the app shows a page of its own instead of the browser's "connection refused", and opens by itself as soon as the engine answers.
- **Log Lines of AGY in Chat**: a line starting with "[acp] ERROR: logging before google.Init" appeared when AGY started, though nothing was wrong. Lines in which an agent only logs what it does are left out now. Warnings and errors still appear.

## [1.9.1] - 2026-12-28

### Fixed
- **Chat After a Terminal**: going back to the chat of OpenCode, AGY and other ACP engines started a second agent next to the open terminal. If you then wrote more in the terminal, that agent answered in chat without knowing it. Chat now starts the agent anew after a terminal, and showing the model list no longer starts one.
- **Running Page**: the terminal of an agent is listed with the name of the agent instead of a piece of its start script.

## [1.9.0] - 2026-12-28

### Added
- **Agents See What Is Running**: with `prabu_process_list` an agent finds a server that is already there, also one from an earlier chat, instead of starting a second one on the same port. With `prabu_process_stop` it can stop servers of its own project, but no agents, terminals or programs of other projects.
- **Terminals of OpenCode, AGY and Codex in Chat**: what you write there and what the agent does now appears in the chat, as it already did for Claude Code, so other agents and handoffs see it too. After `/new` or `/resume` in the terminal, chat goes on with that conversation.

### Fixed
- **Codex Terminal Closed at Once**: the current Codex looked for a background server that is not part of its download, and after that Android ended it for a system call that apps may not use. It now runs without that server, and goes on when Android refuses the call.

## [1.8.0] - 2026-12-28

### Added
- **API Keys Tab**: Settings shows for every key which engines can use it, whether they are installed, and starts a chat with one of them. Engines that only receive a key are named separately. An error about a missing key opens that key.
- **Changes Outside the Project**: when an agent changes files in another folder, the chat now names the folder and the files, says that Undo does not cover them, and offers to open a Git repository as a project of its own. Deleted files and changes made in a terminal are not listed.
- **What Is Running**: Settings has a Running page with every agent, terminal and server of the app, the chat it came from, its memory, how long it has been running and, from Android 12 on, its ports. Each can be stopped there, also servers that an agent left behind when its chat ended.

### Changed
- **Engines in One List**: installed engines come first, each on one line that opens for its keys, updates and terminal. Install progress is shown at the engine itself and goes on when Settings is closed. Claude Code brings the glibc and bash it needs.
- **Opening the Same Folder Twice** goes to the project that already has it, instead of adding a second one.

### Fixed
- **New Keys in Open Chats**: OpenCode and other ACP engines kept the old key until the app was restarted. They now use a saved key from the next message and continue the same conversation.
- **Models of a New Key**: the model list for new chats did not change after a key was saved or removed.
- **Keys With Unusual Characters**: such a key could stop Settings and the start page from loading.
- **Context From Another Session** listed every uncommitted file of the project, often a hundred of them, and left out what the session changed elsewhere. It now lists what that session changed, latest first and 40 at most.
- **Changes Tab**: it said "No uncommitted changes yet" below a list of new files. New files now open to their contents, also before the first commit.
- **Stop Left Commands Running**: stopping Claude Code, Codex or ZCode in a chat ended the agent, but not the command it was busy with. Both end now. Servers it started in the background go on.
- **Preview Missed Servers**: it only knew those that printed their address in a terminal of the app. From Android 12 on it also finds the ones that agents started.

## [1.7.0] - 2026-12-28

### Added
- **Undo What an Agent Changed**: when a turn changed files, the chat lists them with the lines added and removed, and each opens to its diff. **Undo** puts them back to how they were before the turn, and earlier turns offer to go back to before them. You first see which files change, and going back can itself be undone. The agent is told on your next message, so it reads those files again. This needs Git (Settings, Tools) but no repository in the project, and it leaves the project's own Git history and staged changes alone.
  - Ignored files, `node_modules` and similar folders, files over 10 MB and the project board are not included, nor is what an agent does in a terminal. Copies are kept inside the app for 30 days.

## [1.6.0] - 2026-12-28

### Added
- **Tools in One Tap**: Settings has a Tools page that installs Git (with GitHub CLI and SSH), Node.js, Bun, Go, Python, Rust and C/C++ build tools. Each one shows its version, the size of the download and the space it takes, and can be updated, reinstalled or removed. All other packages can still be searched below.
- **Updates and Removal of Packages**: installed packages can be brought up to date one by one or all at once. Removing one also removes what was only installed for it, and is refused while something else needs it. Packages from earlier versions have to be reinstalled once before they can be removed. In a terminal: `pkg upgrade`, `pkg remove` and `pkg reinstall`.
- **Git From the Changes Tab**: it says when Git is missing or the folder has no repository, and offers to install or create it. Before, it only said there were no changes.

### Changed
- **Lighter Installs**: packages are unpacked by way of a file instead of memory, so large ones such as Go fit on devices with less of it. Free space is checked first, downloads are retried, and an interrupted install continues with the files it already has. Installs keep running while the screen is off.
- **Package List**: it is refreshed once a day, and when the server no longer has a listed file, instead of before every engine install.

### Fixed
- **Scripts That Start With `/usr/bin/env`**: Android has no such file, so `npm run`, `./gradlew` and many other scripts failed with "bad interpreter" when an agent ran them. Terminals and agents now use a shell that finds it.
- **Engines Based on Node.js**: npm is a package of its own now, so installing Qwen, Kimi and the like on a new device failed with "npm binary not found". It is installed along with Node.js.
- **Packages Overwrote the App's Own Commands**: `pkg` and `xdg-open` stay Prabu Code's after installing Termux packages with the same names, and settings files you changed survive an update.
- **Update Banner Came Late**: the app looked for updates at most once an hour, and only when you returned to it. It now looks every ten minutes while it is open. Closing the banner hides that update only, not the next one.

## [1.5.1] - 2026-12-28

### Security
- **Preview Kept Apart From the App**: a page shown in Preview ran with the app's own address, so any script on it could read the daemon token and use every feature. Each previewed server now gets a port of its own, which the browser treats as another site. Pages can only send an element to the chat while Design Mode is on.
- **Token No Longer in a Cookie**: browsers send cookies to every port, so local dev servers received the daemon token. The cookie now only opens images attached to chats, and the token itself is no longer accepted from cookies.
- **Android Bridge Key**: previewed pages could ask the app for the key to its Android functions, such as replacing a saved API key. The key now goes to the app's own page only. Links to other local ports open in the browser instead of replacing the app.

### Added
- **Earlier Messages**: a chat showed only its latest 250 events, with no way to reach the rest. Older messages now load when you scroll up.
- **Database Backups**: the chat database is copied once a day, and before its structure changes. The last three daily copies are kept in `backups` next to it, so a deleted chat stays in them for up to three days of use. A damaged database is replaced by the newest copy, and the app says so.
- **Error Screen**: an error in one part of the app no longer blanks the whole screen. The part that failed offers to reload or copy the details, and the rest keeps working.

### Fixed
- **Chats Stuck on "Working"**: when the app was closed or updated during a turn, the chat stayed on "working" for good and a stuck worker kept its slot. Such turns are now closed with a note when the app starts, and their open permission requests are rejected.
- **Messages Missing After a Pause**: a page that fell behind, for example in the background, silently skipped messages, and loaded at most 250 missed ones. It now loads everything it missed.
- **Preview of Real Apps**: pages keep their own paths, cookies, redirects and downloads, so signing in works in Preview and requests to `/api` reach the previewed app instead of Prabu Code.
- **Buttons That Stayed Lit**: on a touch screen a button kept its highlight after you tapped it, so a closed panel looked open.
- **Readable Commands**: a command an agent ran is shown with the agent's own description when there is one, and opens as plain text instead of JSON.
- **Names of Tools**: web searches, web pages, MCP tools and AGY's tools are named for what they do, instead of "Searched files" or the whole command.

## [1.5.0] - 2026-12-28

### Added
- **Copy, Edit and Send Again**: every message you sent can be copied, or put back in the composer to edit and send as a new message. The last one can be sent again with one tap. What you were writing comes back afterwards.
- **Images in Messages**: attached images are shown as pictures instead of file paths. Tap one to make it larger.
- **Send While an Agent Works**: a send button appears next to Stop as soon as you type.
- **Messages From the Terminal** are marked in the chat. Messages copied from the terminal before this version have no mark.

- **Search and Filter Chats**: find a chat by its title, agent or branch, or show only unread chats, working chats, or those of one agent.

### Changed
- **New Look**: on wide screens the chat, the chat list and the changes panel are rounded panels on a grey background, in light and dark.
- **Simpler Chat List**: each chat is one line with a mark for its agent and the time it was last used, and the last used chat is on top. Delete appears on the open chat.
- **Calmer Activity**: everything an agent does between two messages is one line, such as "Read 2 files, ran 1 command", which opens to show each step.
- **Roomier Composer**: larger text, with attachments and tools under +, model and mode next to it, and voice and send on the right.
- **Clearer Pickers**: the default model is no longer listed twice, and an agent's "Default" mode is called "Default mode".
- Long messages you sent are shortened until you open them.

### Fixed
- **Unread Dot on the Open Chat**: the chat you are looking at no longer stays marked as unread.
- **Lost Messages**: a message that could not be sent is put back in the composer.

## [1.4.0] - 2026-12-28

### Added
- **New Model Picker**: one button shows the model and effort of the chat and opens a menu right above it, with the main models, effort, and all models with search. It works the same for every engine and before the first message, where you can also change the agent. Mode has its own button.
- **Models and Effort From Every Engine**: the list of models, their effort levels and the agent's modes now come from the engine itself, in one format. Claude Code, Codex and every ACP agent (OpenCode, AGY, Kimi, Qwen and others) report what your own account can use. Effort now also works for Claude Code.
- **Live Models in Direct API Chats**: Anthropic, Gemini, OpenAI, OpenRouter and Ollama list the models your key can use, with their effort levels.
- **Last Choice for New Chats**: a new chat starts with the model and effort you last chose for that engine. Permission modes are never carried over.

### Fixed
- **Agent Started Twice**: the first message of a chat with OpenCode, AGY and other ACP agents could start a second copy of the agent, which then missed part of the conversation.
- **Forgotten Effort and Mode**: OpenCode, AGY and other ACP agents went back to their default effort and mode when they were restarted after 10 idle minutes.
- **Choices Made While an Agent Works**: they no longer wait for the turn to end, and apply from the next message.
- **Reasoning Models in Direct API Chats**: they lost their reasoning after every tool call, and newer OpenAI models could not combine tools with effort. OpenAI now uses its Responses API.
- **Ollama Address**: the address saved in Settings was ignored.
- **Direct API Chats**: Stop now works while the model is answering, answers may be longer, a reply that hits the length limit says so, and the Gemini key is no longer part of the request address, where an error message could show it.
- **Finished Too Early**: a chat was shown as done just before the agent was free again, so opening its terminal at that moment could fail.

## [1.3.1] - 2026-12-27

### Added
- **Terminal Messages in Chat**: what you and Claude Code say in a session's Terminal tab now also appears in its chat, and is included in handoffs and in what other agents can read. After `/clear` or `/resume` in the terminal, chat continues that same conversation. Other engines will follow.

### Fixed
- **Better Context Suggestions**: the composer no longer suggests a session whose last turn failed, offers context again when your own message failed, and lets you tap the name to choose another session.
- **Repeated Tool Calls**: OpenCode, AGY and other ACP agents recorded the same tool call up to three times. Each call is now recorded once and updated as details arrive.
- **Reading Other Sessions**: `prabu_session_read` shortens long tool input and output, and can return only the messages (`messages_only`), so agents spend fewer tokens on it.

## [1.3.0] - 2026-12-27

### Security
- **API Keys Only Where Needed**: every engine, installer and agent command received all saved API keys. Claude Code, AGY, Codex, Kimi, MiniMax, DeepSeek and ZCode now get only their own provider's key, and package installs and commands run by Direct LLM agents get none. Engines that work with many providers (OpenCode, Kilo, Qwen, OpenClaw, Hermes) and terminals you open yourself still get all of them.

### Added
- **Bring Context Into an Open Chat**: when work has moved on in another session of the project, the composer offers to send that session's context along with your next message.

### Fixed
- **Handoff Goal**: a short opening message such as "read this session" is no longer used as the goal when there is something more specific, and handoffs from long sessions list the main requests along the way.
- **Changed Files in Handoffs**: projects without Git now list files changed by shell commands too.
- **Last Terminal Row**: it is no longer cut off by the key bar, and symbols such as `⏵` in Claude Code's status line are shown instead of a box.

## [1.2.3] - 2026-12-27

### Security
- **Limited Tokens for Agents**: agents and terminals received the daemon's master token, which could also approve their own requests, delete sessions and replace saved API keys. Each session now gets its own token that only opens the `prabu_*` tools and `prabu-open-url`, and that stops working when the session is deleted or the app restarts.
- **Approval Setting Cannot Be Raised**: an agent that must ask for approval can no longer start a worker or handoff that runs without asking.

### Fixed
- **Terminal Says Why It Closed**: when chat takes over an agent, or refuses to open its terminal, the Terminal tab now explains it instead of showing `code ?`.
- **Terminal Right After a Turn**: opening the Terminal tab at the moment a turn finished could be refused as still working. It now waits briefly for the agent to exit.
- **Terminals That Never Ended**: a process started at the same moment could inherit another terminal's descriptors, leaving that terminal shown as live after its program had exited.
- **Handoffs Carry Context**: a short instruction such as "continue" was copied into the goal, summary and next steps, leaving the next agent without context. Handoffs now include the original request, the latest user messages, the previous agent's last reply, and files changed by any engine, and point to `prabu_session_read` for the rest.
- **Untouched Board Templates**: `PLAN.md`, `DECISIONS.md` and `BOARD.md` are no longer sent to agents until someone edits them.
- **Crash on Long Non-ASCII Text**: shortening a diff, board document or file could panic when the cut fell inside a character such as `—`.

## [1.2.2] - 2026-12-27

### Fixed
- **Updates Found While the App Stays Open**: the update check ran only once at launch. It now runs again when you return to the app, at most once an hour.
- **Repeated Update Offer**: v1.2.1 kept offering itself as an update because the daemon still carried the previous build number. A test now keeps the version numbers in step.

## [1.2.1] - 2026-12-27

### Fixed
- **`grep` and `find` in Claude Code Sessions**: Claude's built-in replacements failed with exit code 127 under the glibc loader, so agents could mistake a failed search for no results. The launcher now restores the commands installed in the prefix, without modifying the official binary, and existing installations are updated when the app starts.
- **One Agent Process per Session**: a finished turn no longer drops the cancel handle of the turn that replaced it, so a third message or **Stop** always reaches the running agent. Each session now waits for its previous agent process to exit before resuming the conversation.
- **Terminal and Chat No Longer Compete**: opening the Terminal tab while chat is working is refused instead of starting a second `--resume` process, and a new chat message closes the agent terminal first. Agent terminals stopped by a signal are not replaced by a fresh agent.
- **`pkg` / `prabu` / `prabu-ctl` After APK Updates**: links in `$PREFIX/bin` that still point to the previous APK directory are now detected and replaced.

## [1.2.0] - 2026-12-27

### Added
- **Power Composer**: Slash command palette (`/`), `@file` workspace mention picker with keyboard navigation, image attachments (paste or Android file picker via `WebChromeClient.onShowFileChooser`), and native voice dictation (`RecognizerIntent`) with graceful fallback when unavailable.
- **Git, PR & Issues Inspector**: Per-file staging/unstaging checkboxes, discard confirmation, branch switcher and creation, Pull/Push/Merge/Delete Worktree controls, offline Conventional Commit message drafting, inline GitHub PR creation, Batch Diff Review queue (`Queue` + `Send Now`), and a GitHub Issues tab with one-tap **Work on Issue** worktree setup.
- **Lightweight Syntax Highlighting**: Zero-dependency monochrome-balanced code and diff line tokenizer across `MarkdownBody` and `DiffFilesPane`.
- **Embedded Live Preview & Design Mode**: Auto-discovery of local dev servers (`/proc/net/tcp`, `/proc/net/tcp6`, and PTY URLs), same-origin loopback proxy with CSP/XFO stripping, and a **Design Mode** visual element picker that quotes selectors, computed styles, and HTML directly into chat.
- **Tablet Split View & Command Palette**: Side-by-side Chat + Terminal/Preview split mode on tablet/desktop viewports (`>= 960px`) without remounting PTY or preview state, plus a global `Ctrl/Cmd+K` **Command Palette** across actions, sessions, projects, and files.

## [1.1.1] - 2026-12-27

### Added
- **Global Permission Profile** (`Ask` / `Workspace` / `Full Auto`, default `Workspace`) in **Settings → Runtime** and `GET/POST /api/settings` (`permission_profile`), setting safe defaults for new sessions, Claude Code permission modes, and Codex sandbox modes.
- **Native Android Background Approval Notifications**: IPC channel (`PRABU_ANDROID_IPC=1`) from `prabu-daemon` to `PrabuService` delivers attention alerts and Approve / Deny notification actions (`PendingIntent.getForegroundService` on API 26+) when the app is backgrounded.
- **Incremental Event Replay**: Added `GET /api/sessions/:id/events?since_seq=<seq>` backed by `DbHandle::list_events_since` for zero-gap WebSocket reconnect recovery.

### Changed & Optimized
- **Process Hygiene & RAM Guard**: `PtyManager::kill` now terminates full Unix process groups (`SIGTERM` → `SIGKILL`) with `kill_all()` on shutdown; `AcpManager` enforces an LRU pool cap (default 3) and 10-minute idle TTL reaper via lock-free atomic activity tracking.
- **Event-Driven Orchestrator**: Replaced 120ms SQLite polling in `wait_for_sessions` with broadcast-driven `tokio::select!` (`SessionUpdated`) plus a 2s safety tick.
- **Smart Dynamic WakeLock & Resilient Supervisor**: `PrabuService` acquires `PARTIAL_WAKE_LOCK` only while turns or PTYs are active (releasing 30s after idle, 30m safety timeout) and resets restart backoff after 60s of healthy uptime.
- **WebSocket & Rendering Performance**: Persistent global `/ws/events` connection (never disconnects on session switch) with exponential backoff (`500ms → 5s`), `requestAnimationFrame` delta batching, code-split `TerminalPane` (deferred mount) and `SettingsModal` via `React.lazy`, memoized `MarkdownBody` & `AssistantMessageBubble`, and long-line parser guards.

### Security
- **Loopback-Only Cleartext HTTP**: Replaced global `usesCleartextTraffic="true"` with `android/res/xml/network_security_config.xml` permitting cleartext strictly for `127.0.0.1` and `localhost`.
- **Safe Codex Default**: Changed default/fallback Codex sandbox mode from `danger-full-access` to `workspace-write`.
- **Secret Hygiene**: Applied `chmod 0600` + RAII deletion (`TempFileGuard`) on Claude CLI `prabu-mcp-<sid>.json` temp files and stripped `?token=` from browser/WebView URLs after session auth.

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
