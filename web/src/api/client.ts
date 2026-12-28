import type { KeyStatuses } from "./keys";

export type AgentKind =
  | "open_code_acp"
  | "agy_cli"
  | "codex_cli"
  | "kilo_cli"
  | "qwen_cli"
  | "kimi_cli"
  | "minimax_cli"
  | "deepseek_cli"
  | "openclaw_cli"
  | "hermes_cli"
  | "zcode_cli"
  | "generic_acp"
  | "direct_llm"
  | "pty_terminal"
  | "claude_bridge";

export type ThemePreference = "dark" | "light" | "system";
export type ResolvedTheme = "dark" | "light";

export type SessionStatus = "idle" | "working" | "blocked" | "done" | "error";

export interface Project {
  id: string;
  name: string;
  root_path: string;
  is_git: boolean;
  default_branch: string;
  created_at: string;
}

export interface Worktree {
  id: string;
  project_id: string;
  name: string;
  path: string;
  branch: string;
  is_main: boolean;
  created_at: string;
}

export interface Session {
  id: string;
  project_id: string;
  worktree_id: string;
  parent_session_id: string | null;
  handoff_from_session_id: string | null;
  title: string;
  agent_kind: AgentKind;
  provider: string;
  model: string;
  command: string | null;
  status: SessionStatus;
  unread: boolean;
  auto_approve: boolean;
  pty_id: string | null;
  created_at: string;
  updated_at: string;
}

export interface FileChange {
  path: string;
  status: "added" | "modified" | "deleted";
  /** Lines added and removed. Both are 0 for binary files. */
  added: number;
  removed: number;
}

/** Files that differ after a turn, or after the user undid one. */
export interface FilesChanged {
  type: "files_changed";
  before: string;
  after: string;
  /** The first files only, when there are very many. */
  files: FileChange[];
  file_count: number;
  restored?: boolean;
}

export interface OutsideFolder {
  path: string;
  is_repo: boolean;
  /** Relative to `path`. The first files only, when there are very many. */
  files: string[];
  file_count: number;
}

export type CanonicalEventKind =
  | { type: "user_message"; text: string; terminal?: boolean }
  | { type: "assistant_message"; text: string }
  | { type: "thinking"; text: string }
  | { type: "tool_call"; call_id: string; tool_name: string; args: Record<string, unknown> }
  | { type: "tool_result"; call_id: string; tool_name: string; output: string; is_error: boolean }
  | {
      type: "approval_request";
      approval_id: string;
      tool_name: string;
      summary: string;
      args: Record<string, unknown>;
    }
  | { type: "approval_decision"; approval_id: string; approved: boolean; reason: string | null }
  | {
      type: "handoff_notice";
      handoff_id: string;
      direction: string;
      peer_session_id: string;
      peer_agent: string;
      summary: string;
    }
  | { type: "agent_message"; from_session_id: string; to_session_id: string; text: string }
  | { type: "system_notice"; level: string; text: string }
  | FilesChanged
  /** Files that changed outside the project folder, which Undo does not cover. */
  | { type: "changed_outside"; folders: OutsideFolder[] };

export interface CanonicalEvent {
  id: string;
  session_id: string;
  seq: number;
  payload: CanonicalEventKind;
  created_at: string;
}

export interface ApprovalItem {
  id: string;
  session_id: string;
  tool_name: string;
  summary: string;
  args: Record<string, unknown>;
  status: string;
  created_at: string;
  resolved_at: string | null;
}

export interface HandoffPacket {
  id: string;
  source_session_id: string;
  target_session_id: string;
  source_agent: string;
  target_agent: string;
  goal: string;
  summary: string;
  decisions: string[];
  touched_files: string[];
  git_diff_excerpt: string;
  next_instructions: string;
  created_at: string;
}

export interface BridgeConfig {
  id: string;
  name: string;
  kind: "native_glibc_claude" | "ssh_host" | "custom_local_command";
  host: string;
  port: number;
  username: string;
  distro: string;
  remote_workdir: string;
  command: string;
  created_at: string;
}

export interface NativeClaudeStatus {
  glibc_installed: boolean;
  host_glibc_available: boolean;
  bash_installed: boolean;
  dns_configured: boolean;
  claude_installed: boolean;
  claude_version: string | null;
  claude_sha256: string | null;
  platform: string;
  wrapper_path: string;
}

export interface NativeAgyStatus {
  installed: boolean;
  version: string | null;
  sha512: string | null;
  platform: string;
  wrapper_path: string;
}

export interface NativeCodexStatus {
  installed: boolean;
  version: string | null;
  sha256: string | null;
  platform: string;
  wrapper_path: string;
}

export interface NativeEngineStatus {
  id: string;
  agent_kind: AgentKind;
  name: string;
  short_name: string;
  tagline: string;
  protocol: string;
  runtime: string;
  installed: boolean;
  prereqs_ready: boolean;
  prereq_label: string;
  version: string | null;
  sha256: string | null;
  wrapper_path: string;
  default_command: string;
  tui_command: string;
  auth_hint: string;
  upstream_url: string;
}

export interface GitFileStatus {
  path: string;
  status: string;
  staged: boolean;
}

export interface FileEntry {
  name: string;
  path: string;
  is_dir: boolean;
  size: number;
}

export interface BoardDoc {
  name: string;
  content: string;
  updated_at: string;
}

/** An empty `value` leaves the choice to the engine. */
export interface OptionChoice {
  value: string;
  name: string;
  description: string;
  group: string;
  /** What to show once chosen, when `name` alone does not say it. */
  label: string;
  /** Shown only under "More models". */
  more: boolean;
}

export interface OptionList {
  id: string;
  name: string;
  current: string;
  choices: OptionChoice[];
}

/** What can be chosen for a chat, in the same form for every engine. */
export interface EngineOptions {
  provider: OptionList | null;
  model: OptionList | null;
  effort: OptionList | null;
  mode: OptionList | null;
  other: OptionList[];
  notice: string;
}

export interface DaemonInfo {
  name: string;
  version: string;
  version_code?: number;
  web_version?: string;
  pkg_id: string;
  data_dir: string;
  prefix_dir: string;
  default_project_base: string;
  sh_available: boolean;
  dash_installed: boolean;
  git_available: boolean;
  prabu_ctl_available: boolean;
  opencode_available: boolean;
  ssh_available: boolean;
  claude_native?: NativeClaudeStatus;
  agy_native?: NativeAgyStatus;
  codex_native?: NativeCodexStatus;
  engines?: NativeEngineStatus[];
  max_workers: number;
  secrets: KeyStatuses;
  /** Set when the chat database was damaged and had to be replaced. */
  recovery_notice?: string | null;
}

export interface OtaAppArtifact {
  version: string;
  version_code?: number | null;
  apk_url: string;
  apk_sha256: string;
  apk_size?: number | null;
}

export interface OtaWebArtifact {
  version: string;
  bundle_url: string;
  bundle_sha256: string;
  bundle_size?: number | null;
  min_app_version?: string | null;
}

export interface OtaManifest {
  schema_version: number;
  published_at?: string | null;
  notes?: string | null;
  app?: OtaAppArtifact | null;
  web?: OtaWebArtifact | null;
}

export interface OtaCheckResult {
  checked_at: string;
  feed_url: string;
  resolved_feed_url: string;
  app_version: string;
  version_code: number;
  web_version: string;
  web_update_available: boolean;
  app_update_available: boolean;
  web_requires_app_update: boolean;
  notes: string;
  published_at?: string | null;
  manifest: OtaManifest;
}

export interface DownloadedApkInfo {
  file_name: string;
  version: string;
  sha256: string;
  size_bytes: number;
}

export interface OtaStatus {
  app_version: string;
  version_code: number;
  web_version: string;
  web_is_ota: boolean;
  web_has_backup: boolean;
  feed_url: string;
  resolved_feed_url: string;
  auto_check: boolean;
  last_check: OtaCheckResult | null;
  last_error: string | null;
  downloaded_apk: DownloadedApkInfo | null;
}

export interface OtaProgressEvent {
  target: string;
  stage: string;
  percent: number;
  message: string;
}

export interface PkgPreset {
  name: string;
  description: string;
}

export interface InstalledPkg {
  package: string;
  version: string;
  files_count: number;
  installed_at: string;
}

export interface ToolStatus {
  id: string;
  name: string;
  description: string;
  packages: string[];
  state: "missing" | "partial" | "outdated" | "installed";
  version: string | null;
  latest: string | null;
  download_bytes: number;
  disk_bytes: number;
  problem: string | null;
  installed: string[];
  frees_bytes: number;
  keep_reason: string | null;
  own_copy: string | null;
}

export interface PkgCatalog {
  presets: PkgPreset[];
  installed: InstalledPkg[];
  prefix_dir: string;
  tools: ToolStatus[];
  outdated: { package: string; from: string; to: string }[];
  index_age_secs: number | null;
}

export interface PkgRecord {
  package: string;
  version: string;
  description: string;
  size: number;
}

export type WsMessage =
  | { type: "session_updated"; session: Session }
  | { type: "event_appended"; event: CanonicalEvent }
  | { type: "stream_delta"; session_id: string; kind: "text" | "thinking"; delta: string }
  | { type: "approval_created"; approval: ApprovalItem }
  | { type: "approval_resolved"; approval: ApprovalItem }
  | { type: "handoff_created"; handoff: HandoffPacket }
  | { type: "board_updated"; project_id: string; doc: string }
  | { type: "pkg_log"; job_id: string; line: string; done: boolean; error: string | null }
  | { type: "open_external_url"; url: string }
  | ({ type: "ota_progress" } & OtaProgressEvent)
  /** Messages were skipped because the page was too slow to take them. */
  | { type: "resync" };

declare global {
  interface Window {
    PrabuHost?: {
      pickFolder?: (cap: string) => void;
      requestAllFilesAccess?: (cap: string) => void;
      openExternalUrl?: (cap: string, url: string) => void;
      saveSecret?: (cap: string, key: string, value: string) => boolean;
      deleteSecret?: (cap: string, key: string) => boolean;
      notifyAttention?: (cap: string, title: string, body: string) => void;
      setTheme?: (cap: string, resolvedTheme: ResolvedTheme) => void;
      reloadWebApp?: (cap: string) => void;
      installApk?: (cap: string, fileName: string) => string;
      canInstallApks?: (cap: string) => boolean;
      hasVoiceDictation?: (cap: string) => boolean;
      startVoiceDictation?: (cap: string, languageTag: string) => boolean;
    };
    __PRABU_TOKEN__?: string;
    __PRABU_CAP__?: string;
    __prabuHandleBack?: () => boolean;
  }
}

export interface GitBranchesResult {
  current: string;
  branches: string[];
}

export interface GithubIssue {
  number: number;
  title: string;
  state: string;
  url: string;
  body?: string;
  labels?: Array<{ name: string; color?: string }>;
  author?: { login?: string };
}

export interface GithubIssuesResponse {
  available: boolean;
  reason?: string;
  issues: GithubIssue[];
}

export interface AttachmentInfo {
  id: string;
  file_name: string;
  path: string;
  url: string;
  mime_type: string;
  size: number;
}

/** Where the page can load an attached image from, given its path on the device. */
export function attachmentUrl(path: string): string {
  return `/api/attachments/${encodeURIComponent(path.split("/").pop() ?? "")}`;
}

/** An agent, a terminal, or something they started that runs on its own. */
export interface RunningProgram {
  pid: number;
  /** Tells it apart from a later program with the same pid. */
  started: number;
  kind: "agent" | "terminal" | "program";
  name: string;
  folder: string | null;
  session_id: string | null;
  session_title: string | null;
  working: boolean;
  memory: number;
  seconds: number;
  ports: number[];
}

export interface PreviewServer {
  port: number;
  url: string;
  source: string;
  label: string;
}

export function getHostToken(): string | null {
  if (window.__PRABU_TOKEN__) return window.__PRABU_TOKEN__;
  const url = new URL(window.location.href);
  const fromUrl = url.searchParams.get("token");
  if (fromUrl) {
    sessionStorage.setItem("prabu_token", fromUrl);
    if (window.history && typeof window.history.replaceState === "function") {
      url.searchParams.delete("token");
      const next = `${url.pathname}${url.search}${url.hash}`;
      window.history.replaceState({}, "", next);
    }
    return fromUrl;
  }
  return sessionStorage.getItem("prabu_token");
}

/**
 * The key to `PrabuHost`. Every frame can see that object, previewed pages too, so Android
 * passes the key in this page's address instead of offering it there.
 */
export function hostCap(): string {
  if (window.__PRABU_CAP__) return window.__PRABU_CAP__;
  const fromUrl = new URLSearchParams(window.location.hash.slice(1)).get("cap");
  if (fromUrl) {
    sessionStorage.setItem("prabu_cap", fromUrl);
    window.history?.replaceState({}, "", window.location.pathname + window.location.search);
    return fromUrl;
  }
  return sessionStorage.getItem("prabu_cap") ?? "";
}

function buildHeaders(extra?: HeadersInit): Headers {
  const h = new Headers(extra);
  if (!h.has("Content-Type")) {
    h.set("Content-Type", "application/json");
  }
  const tok = getHostToken();
  if (tok && !h.has("Authorization")) {
    h.set("Authorization", `Bearer ${tok}`);
  }
  return h;
}

async function req<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(path, {
    ...init,
    credentials: "include",
    headers: buildHeaders(init?.headers),
  });
  if (!res.ok) {
    let msg = `HTTP ${res.status}`;
    try {
      const data = await res.json();
      if (data?.error) msg = data.error;
    } catch {
      // ignore parse failure
    }
    throw new Error(msg);
  }
  return res.json() as Promise<T>;
}

export function wsUrl(path: string): string {
  const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
  const tok = getHostToken();
  const sep = path.includes("?") ? "&" : "?";
  const query = tok ? `${sep}token=${encodeURIComponent(tok)}` : "";
  return `${proto}//${window.location.host}${path}${query}`;
}

export const api = {
  exchangeAuth: (token: string) =>
    req<{ ok: boolean }>("/api/auth/session", {
      method: "POST",
      body: JSON.stringify({ token }),
    }),
  getInfo: () => req<DaemonInfo>("/api/info"),
  listProjects: () => req<Project[]>("/api/projects"),
  createProject: (name: string, root_path: string, init_git: boolean) =>
    req<{ project: Project; worktree: Worktree }>("/api/projects", {
      method: "POST",
      body: JSON.stringify({ name, root_path, init_git }),
    }),
  deleteProject: (id: string) => req<{ ok: boolean }>(`/api/projects/${id}`, { method: "DELETE" }),
  listWorktrees: (projectId: string) => req<Worktree[]>(`/api/projects/${projectId}/worktrees`),
  createWorktree: (projectId: string, name: string, branch: string) =>
    req<Worktree>(`/api/projects/${projectId}/worktrees`, {
      method: "POST",
      body: JSON.stringify({ name, branch }),
    }),
  deleteWorktree: (worktreeId: string) =>
    req<{ ok: boolean }>(`/api/worktrees/${worktreeId}`, { method: "DELETE" }),
  listFiles: (worktreeId: string) => req<FileEntry[]>(`/api/worktrees/${worktreeId}/files`),
  readFile: (worktreeId: string, path: string) =>
    req<{ path: string; content: string }>(
      `/api/worktrees/${worktreeId}/file?path=${encodeURIComponent(path)}`
    ),
  writeFile: (worktreeId: string, path: string, content: string) =>
    req<{ ok: boolean }>(`/api/worktrees/${worktreeId}/file`, {
      method: "PUT",
      body: JSON.stringify({ path, content }),
    }),
  repoState: (worktreeId: string) =>
    req<{ is_repo: boolean; git_installed: boolean }>(`/api/worktrees/${worktreeId}/repo`),
  createRepo: (worktreeId: string) =>
    req<{ ok: boolean }>(`/api/worktrees/${worktreeId}/repo`, { method: "POST" }),
  gitStatus: (worktreeId: string) => req<GitFileStatus[]>(`/api/worktrees/${worktreeId}/status`),
  gitDiff: (worktreeId: string, file?: string) =>
    req<{ diff: string }>(
      `/api/worktrees/${worktreeId}/diff${file ? `?file=${encodeURIComponent(file)}` : ""}`
    ),
  gitCommit: (worktreeId: string, message: string, opts?: { files?: string[]; staged_only?: boolean }) =>
    req<{ ok: boolean; output: string }>(`/api/worktrees/${worktreeId}/commit`, {
      method: "POST",
      body: JSON.stringify({ message, files: opts?.files, staged_only: opts?.staged_only ?? false }),
    }),
  gitMerge: (worktreeId: string) =>
    req<{ ok: boolean; output: string }>(`/api/worktrees/${worktreeId}/merge`, {
      method: "POST",
    }),
  gitStage: (worktreeId: string, path: string) =>
    req<{ ok: boolean }>(`/api/worktrees/${worktreeId}/stage`, {
      method: "POST",
      body: JSON.stringify({ path }),
    }),
  gitUnstage: (worktreeId: string, path: string) =>
    req<{ ok: boolean }>(`/api/worktrees/${worktreeId}/unstage`, {
      method: "POST",
      body: JSON.stringify({ path }),
    }),
  gitDiscard: (worktreeId: string, path: string) =>
    req<{ ok: boolean }>(`/api/worktrees/${worktreeId}/discard`, {
      method: "POST",
      body: JSON.stringify({ path }),
    }),
  gitBranches: (worktreeId: string) =>
    req<GitBranchesResult>(`/api/worktrees/${worktreeId}/branches`),
  gitCheckout: (worktreeId: string, branch: string, create = false) =>
    req<{ ok: boolean; branch: string; worktree?: Worktree; output: string }>(
      `/api/worktrees/${worktreeId}/checkout`,
      { method: "POST", body: JSON.stringify({ branch, create }) }
    ),
  gitPull: (worktreeId: string) =>
    req<{ ok: boolean; output: string }>(`/api/worktrees/${worktreeId}/pull`, { method: "POST" }),
  gitPush: (worktreeId: string, set_upstream = false) =>
    req<{ ok: boolean; output: string }>(`/api/worktrees/${worktreeId}/push`, {
      method: "POST",
      body: JSON.stringify({ set_upstream }),
    }),
  gitDraftCommit: (worktreeId: string) =>
    req<{ message: string }>(`/api/worktrees/${worktreeId}/draft-commit`, { method: "POST" }),
  listGithubIssues: (worktreeId: string) =>
    req<GithubIssuesResponse>(`/api/worktrees/${worktreeId}/github/issues`),
  createGithubPr: (
    worktreeId: string,
    body: { title: string; body?: string; base?: string; draft?: boolean }
  ) =>
    req<{ ok: boolean; url: string }>(`/api/worktrees/${worktreeId}/github/pr`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  uploadAttachment: async (file: File): Promise<AttachmentInfo> => {
    const dataUrl = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result || ""));
      reader.onerror = () => reject(new Error("Failed reading image file"));
      reader.readAsDataURL(file);
    });
    return req<AttachmentInfo>("/api/attachments", {
      method: "POST",
      body: JSON.stringify({
        filename: file.name || "image.png",
        mime_type: file.type || "image/png",
        data_base64: dataUrl,
      }),
    });
  },
  listRunning: () => req<RunningProgram[]>("/api/running"),
  stopRunning: (pid: number, started: number) =>
    req<{ ok: boolean }>(`/api/running/${pid}/stop`, {
      method: "POST",
      body: JSON.stringify({ started }),
    }),
  listPreviewServers: () => req<PreviewServer[]>("/api/preview/servers"),
  /** The port that shows the dev server on `port` inside the app. */
  openPreview: (port: number) =>
    req<{ port: number }>("/api/preview/open", { method: "POST", body: JSON.stringify({ port }) }),
  listBoard: (projectId: string) => req<BoardDoc[]>(`/api/projects/${projectId}/board`),
  readBoard: (projectId: string, doc: string) =>
    req<BoardDoc>(`/api/projects/${projectId}/board/${encodeURIComponent(doc)}`),
  writeBoard: (projectId: string, doc: string, content: string, append = false) =>
    req<BoardDoc>(`/api/projects/${projectId}/board/${encodeURIComponent(doc)}`, {
      method: "PUT",
      body: JSON.stringify({ content, append }),
    }),
  listSessions: (projectId?: string) =>
    req<Session[]>(projectId ? `/api/sessions?project_id=${encodeURIComponent(projectId)}` : "/api/sessions"),
  createSession: (body: {
    project_id: string;
    worktree_id?: string;
    title: string;
    agent_kind: AgentKind;
    provider?: string;
    model?: string;
    mode?: string;
    command?: string;
    auto_approve?: boolean;
  }) => req<Session>("/api/sessions", { method: "POST", body: JSON.stringify(body) }),
  deleteSession: (id: string) => req<{ ok: boolean }>(`/api/sessions/${id}`, { method: "DELETE" }),
  markRead: (id: string) => req<Session>(`/api/sessions/${id}/read`, { method: "POST" }),
  /** The latest events, or those just after `sinceSeq` or just before `beforeSeq`. */
  listEvents: (
    id: string,
    { sinceSeq, beforeSeq, limit = 250 }: { sinceSeq?: number; beforeSeq?: number; limit?: number } = {}
  ) => {
    const query = new URLSearchParams({ limit: String(limit) });
    if (sinceSeq !== undefined) query.set("since_seq", String(sinceSeq));
    if (beforeSeq !== undefined) query.set("before_seq", String(beforeSeq));
    return req<CanonicalEvent[]>(`/api/sessions/${id}/events?${query}`);
  },
  sendTurn: (id: string, prompt: string, contextFrom?: string) =>
    req<{ ok: boolean }>(`/api/sessions/${id}/turns`, {
      method: "POST",
      body: JSON.stringify({ prompt, context_from: contextFrom }),
    }),
  cancelTurn: (id: string) => req<{ ok: boolean }>(`/api/sessions/${id}/cancel`, { method: "POST" }),
  /** What going back to before a `files_changed` event would change now. */
  undoPlan: (id: string, eventId: string) =>
    req<{ files: FileChange[] }>(`/api/sessions/${id}/undo/${eventId}`),
  undoRestore: (id: string, eventId: string) =>
    req<{ ok: boolean; file_count: number }>(`/api/sessions/${id}/undo/${eventId}`, {
      method: "POST",
    }),
  undoDiff: (id: string, eventId: string, path: string) =>
    req<{ diff: string }>(
      `/api/sessions/${id}/undo/${eventId}/diff?path=${encodeURIComponent(path)}`
    ),
  spawnWorker: (
    parentId: string,
    body: {
      title: string;
      agent_kind: AgentKind;
      provider?: string;
      model?: string;
      branch?: string;
      create_worktree: boolean;
      task_prompt: string;
    }
  ) =>
    req<Session>(`/api/sessions/${parentId}/spawn-worker`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  handoff: (
    sourceId: string,
    body: {
      target_agent_kind: AgentKind;
      target_provider?: string;
      target_model?: string;
      target_command?: string;
      goal: string;
      summary: string;
      decisions: string[];
      next_instructions: string;
      include_diff: boolean;
      create_worktree?: boolean;
    }
  ) =>
    req<{ handoff: HandoffPacket; target_session: Session }>(`/api/sessions/${sourceId}/handoff`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  getSessionOptions: (sessionId: string, refresh = false) =>
    req<EngineOptions>(`/api/sessions/${encodeURIComponent(sessionId)}/options?refresh=${refresh}`),
  setSessionOption: (sessionId: string, option: string, value: string) =>
    req<EngineOptions>(`/api/sessions/${encodeURIComponent(sessionId)}/options`, {
      method: "POST",
      body: JSON.stringify({ option, value }),
    }),
  /** Options for a chat that does not exist yet. */
  getNewChatOptions: (query: {
    agent_kind: AgentKind;
    provider?: string;
    project_id?: string;
    refresh?: boolean;
  }) =>
    req<EngineOptions>(
      `/api/options?${new URLSearchParams({
        agent_kind: query.agent_kind,
        provider: query.provider ?? "",
        project_id: query.project_id ?? "",
        refresh: String(!!query.refresh),
      })}`
    ),
  setNewChatOption: (body: {
    agent_kind: AgentKind;
    provider: string;
    option: string;
    value: string;
  }) => req<EngineOptions>("/api/options", { method: "POST", body: JSON.stringify(body) }),
  renameSession: (sessionId: string, title: string) =>
    req<Session>(`/api/sessions/${encodeURIComponent(sessionId)}/config`, {
      method: "POST",
      body: JSON.stringify({ title }),
    }),
  listApprovals: (pendingOnly = true) =>
    req<ApprovalItem[]>(`/api/approvals?pending_only=${pendingOnly}`),
  resolveApproval: (id: string, approved: boolean, reason?: string) =>
    req<ApprovalItem>(`/api/approvals/${id}/resolve`, {
      method: "POST",
      body: JSON.stringify({ approved, reason }),
    }),
  attachSessionTui: (sessionId: string) =>
    req<{ id: string; reused: boolean }>(
      `/api/sessions/${encodeURIComponent(sessionId)}/attach-tui`,
      { method: "POST" }
    ),
  spawnPty: (command?: string, cwd?: string, session_id?: string) =>
    req<{ id: string }>("/api/pty", {
      method: "POST",
      body: JSON.stringify({ command, cwd, session_id }),
    }),
  getEnginesStatus: () => req<NativeEngineStatus[]>("/api/engines/status"),
  installEngine: (id: string) =>
    req<{ job_id: string }>(`/api/engines/${encodeURIComponent(id)}/install`, { method: "POST" }),
  listBridges: () => req<BridgeConfig[]>("/api/bridges"),
  upsertBridge: (b: Partial<BridgeConfig> & { name: string; kind: BridgeConfig["kind"] }) =>
    req<BridgeConfig>("/api/bridges", { method: "POST", body: JSON.stringify(b) }),
  deleteBridge: (id: string) => req<{ ok: boolean }>(`/api/bridges/${id}`, { method: "DELETE" }),
  getSecrets: () => req<KeyStatuses>("/api/secrets"),
  updateSecrets: (updates: Record<string, string>) =>
    req<KeyStatuses>("/api/secrets", {
      method: "POST",
      body: JSON.stringify(updates),
    }),
  getSettings: () =>
    req<{
      max_workers: number;
      default_provider: string;
      default_model: string;
      permission_profile: "ask" | "workspace" | "full_auto";
    }>("/api/settings"),
  updateSettings: (body: {
    max_workers?: number;
    default_provider?: string;
    default_model?: string;
    permission_profile?: "ask" | "workspace" | "full_auto";
  }) =>
    req<{
      max_workers: number;
      default_provider: string;
      default_model: string;
      permission_profile: "ask" | "workspace" | "full_auto";
    }>("/api/settings", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  pkgCatalog: () => req<PkgCatalog>("/api/pkg/catalog"),
  pkgSearch: (q: string) => req<PkgRecord[]>(`/api/pkg/search?q=${encodeURIComponent(q)}`),
  pkgUpdate: () => req<{ ok: boolean; packages_indexed: number }>("/api/pkg/update", { method: "POST" }),
  pkgInstall: (packages: string[], reinstall = false) =>
    req<{ job_id: string }>("/api/pkg/install", {
      method: "POST",
      body: JSON.stringify({ packages, reinstall }),
    }),
  pkgUpgrade: () => req<{ job_id: string }>("/api/pkg/upgrade", { method: "POST" }),
  pkgRemove: (packages: string[]) =>
    req<{ job_id: string }>("/api/pkg/remove", {
      method: "POST",
      body: JSON.stringify({ packages }),
    }),
  otaStatus: () => req<OtaStatus>("/api/ota/status"),
  otaUpdateConfig: (body: { feed_url?: string; auto_check?: boolean }) =>
    req<OtaStatus>("/api/ota/config", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  otaCheck: (feed_url?: string) =>
    req<OtaCheckResult>("/api/ota/check", {
      method: "POST",
      body: JSON.stringify(feed_url ? { feed_url } : {}),
    }),
  otaApplyWeb: () =>
    req<{ ok: boolean; web_version: string; sha256: string; reload_required: boolean }>(
      "/api/ota/apply-web",
      { method: "POST" }
    ),
  otaRollbackWeb: () =>
    req<{ ok: boolean; web_version: string; reload_required: boolean }>(
      "/api/ota/rollback-web",
      { method: "POST" }
    ),
  otaDownloadApk: () => req<DownloadedApkInfo>("/api/ota/download-apk", { method: "POST" }),
};

export function agentLabel(kind: AgentKind): string {
  switch (kind) {
    case "open_code_acp":
      return "OpenCode ACP";
    case "agy_cli":
      return "AGY CLI";
    case "codex_cli":
      return "Codex CLI";
    case "kilo_cli":
      return "Kilo Code";
    case "qwen_cli":
      return "Qwen Code";
    case "kimi_cli":
      return "Kimi Code";
    case "minimax_cli":
      return "MiniMax Code";
    case "deepseek_cli":
      return "DeepSeek Harness";
    case "openclaw_cli":
      return "OpenClaw";
    case "hermes_cli":
      return "Hermes Agent";
    case "zcode_cli":
      return "ZCode";
    case "generic_acp":
      return "ACP Agent";
    case "direct_llm":
      return "Direct LLM";
    case "pty_terminal":
      return "Terminal";
    case "claude_bridge":
      return "Claude Code";
  }
}

export function syncHostTheme(resolved: ResolvedTheme): void {
  const cap = hostCap();
  if (window.PrabuHost?.setTheme && cap) {
    try {
      window.PrabuHost.setTheme(cap, resolved);
    } catch {
      // ignore host bridge errors in browser preview
    }
  }
}

export function reloadHostWebApp(): void {
  const cap = hostCap();
  if (window.PrabuHost?.reloadWebApp && cap) {
    try {
      window.PrabuHost.reloadWebApp(cap);
      return;
    } catch {
      // fallback to browser reload
    }
  }
  const url = new URL(window.location.href);
  url.searchParams.set("ota", String(Date.now()));
  window.location.replace(url.toString());
}

export function installHostApk(
  fileName: string
): "started" | "needs_permission" | "not_found" | "unsupported" {
  const cap = hostCap();
  if (window.PrabuHost?.installApk && cap) {
    try {
      const res = window.PrabuHost.installApk(cap, fileName);
      if (res === "started" || res === "needs_permission" || res === "not_found") {
        return res;
      }
    } catch {
      return "unsupported";
    }
  }
  return "unsupported";
}

export function saveHostSecret(key: string, value: string): boolean {
  const cap = hostCap();
  if (window.PrabuHost?.saveSecret && cap) {
    return window.PrabuHost.saveSecret(cap, key, value);
  }
  return false;
}

export function deleteHostSecret(key: string): boolean {
  const cap = hostCap();
  if (window.PrabuHost?.deleteSecret && cap) {
    return window.PrabuHost.deleteSecret(cap, key);
  }
  return false;
}
