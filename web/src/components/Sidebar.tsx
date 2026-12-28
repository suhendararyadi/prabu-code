import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  Check,
  FolderGit2,
  GitBranch,
  ListFilter,
  Moon,
  PanelLeft,
  Plus,
  Search,
  Settings,
  SlidersHorizontal,
  SquarePen,
  Sun,
  TerminalSquare,
  Trash2,
  X,
} from "lucide-react";
import {
  AgentKind,
  ApprovalItem,
  Project,
  ResolvedTheme,
  Session,
  SessionStatus,
  Worktree,
} from "../api/client";
import { engineSpecForKind, shortAgentName } from "../api/engines";
import { chatRows, ChatFilter, shortTime } from "./chatList";
import { MenuRow, Popover } from "./Popover";

interface SidebarProps {
  projects: Project[];
  activeProjectId: string | null;
  worktrees: Worktree[];
  sessions: Session[];
  activeSessionId: string | null;
  approvals: ApprovalItem[];
  resolvedTheme: ResolvedTheme;
  onToggleTheme: () => void;
  onToggleSidebar: () => void;
  onSelectProject: (id: string) => void;
  onNewProject: () => void;
  onDeleteProject: (id: string) => void;
  onSelectSession: (id: string) => void;
  onDeleteSession: (id: string) => void;
  onNewChat: () => void;
  onNewSession: () => void;
  onResolveApproval: (id: string, approved: boolean) => void;
  onOpenSettings: () => void;
  hasUpdate?: boolean;
  onRegisterOverlayCloser: (fn: (() => boolean) | null) => void;
}

const STATUS_LABEL: Record<SessionStatus, string> = {
  idle: "Idle",
  working: "Working",
  blocked: "Blocked",
  done: "Done",
  error: "Error",
};

const AgentMark: React.FC<{ kind: AgentKind }> = ({ kind }) => (
  <span className="agent-mark" title={shortAgentName(kind)} aria-label={shortAgentName(kind)}>
    {kind === "pty_terminal" ? (
      <TerminalSquare size={13} />
    ) : (
      engineSpecForKind(kind)?.mark ?? (kind === "direct_llm" ? "Api" : "Acp")
    )}
  </span>
);

export const Sidebar: React.FC<SidebarProps> = ({
  projects,
  activeProjectId,
  worktrees,
  sessions,
  activeSessionId,
  approvals,
  resolvedTheme,
  onToggleTheme,
  onToggleSidebar,
  onSelectProject,
  onNewProject,
  onDeleteProject,
  onSelectSession,
  onDeleteSession,
  onNewChat,
  onNewSession,
  onResolveApproval,
  onOpenSettings,
  hasUpdate,
  onRegisterOverlayCloser,
}) => {
  const [confirmDeleteProj, setConfirmDeleteProj] = useState(false);
  const [confirmDeleteSessId, setConfirmDeleteSessId] = useState<string | null>(null);

  const worktreeMap = useMemo(() => {
    const m = new Map<string, Worktree>();
    worktrees.forEach((w) => m.set(w.id, w));
    return m;
  }, [worktrees]);

  const [search, setSearch] = useState("");
  const [filter, setFilter] = useState<ChatFilter>("all");
  const [filterOpen, setFilterOpen] = useState(false);
  const filterRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    setSearch("");
    setFilter("all");
  }, [activeProjectId]);

  // Lets the Android Back button close the filter menu first.
  useEffect(() => {
    onRegisterOverlayCloser(() => {
      setFilterOpen(false);
      return filterOpen;
    });
    return () => onRegisterOverlayCloser(null);
  }, [filterOpen, onRegisterOverlayCloser]);

  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 60_000);
    return () => window.clearInterval(timer);
  }, []);

  const agents = [...new Set(sessions.map((s) => s.agent_kind))];
  const rows = useMemo(
    () => chatRows(sessions, filter, search, (s) => worktreeMap.get(s.worktree_id)?.branch ?? ""),
    [sessions, filter, search, worktreeMap]
  );
  const filterRow = (value: ChatFilter, name: string) => (
    <MenuRow
      key={value}
      name={name}
      selected={filter === value}
      onClick={() => {
        setFilter(value);
        setFilterOpen(false);
      }}
    />
  );

  const pendingApprovals = approvals.filter((a) => a.status === "pending");
  const activeProject = projects.find((p) => p.id === activeProjectId) || null;

  return (
    <aside className="sidebar">
      <div className="sidebar-brand">
        <span className="brand-wordmark">Prabu Code</span>
        <button
          type="button"
          className="icon-btn"
          onClick={onToggleSidebar}
          title="Close sidebar"
          aria-label="Close sidebar"
        >
          <PanelLeft size={18} />
        </button>
      </div>

      {/* Primary action */}
      <div className="sidebar-primary-actions">
        <button type="button" className="sidebar-new-chat-btn" onClick={onNewChat}>
          <SquarePen size={16} />
          <span>New chat</span>
        </button>
        <button
          type="button"
          className="icon-btn sidebar-adv-btn"
          onClick={onNewSession}
          disabled={!activeProjectId}
          title="Advanced new session"
          aria-label="Advanced new session"
        >
          <SlidersHorizontal size={15} />
        </button>
      </div>

      {/* Compact workspace selector */}
      <div className="sidebar-section">
        <div className="section-head">
          <span>Workspace</span>
          <button type="button" className="text-btn" onClick={onNewProject}>
            <Plus size={14} /> Add
          </button>
        </div>
        {projects.length === 0 ? (
          <button type="button" className="empty-pill" onClick={onNewProject}>
            <FolderGit2 size={15} /> Open workspace
          </button>
        ) : (
          <div className="project-controls">
            <div className="project-select-wrap">
              <FolderGit2 size={15} className="muted-icon" />
              <select
                className="project-select"
                value={activeProjectId || ""}
                onChange={(e) => {
                  setConfirmDeleteProj(false);
                  onSelectProject(e.target.value);
                }}
              >
                {projects.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </select>
            </div>
            {activeProject && (
              <button
                type="button"
                className={`icon-btn proj-del-btn ${confirmDeleteProj ? "confirm" : ""}`}
                onClick={() => {
                  if (confirmDeleteProj) {
                    setConfirmDeleteProj(false);
                    onDeleteProject(activeProject.id);
                  } else {
                    setConfirmDeleteProj(true);
                    window.setTimeout(() => setConfirmDeleteProj(false), 3500);
                  }
                }}
                title={
                  confirmDeleteProj
                    ? "Tap again to remove workspace from list"
                    : "Remove workspace from list"
                }
                aria-label="Remove workspace"
              >
                {confirmDeleteProj ? <Check size={14} /> : <Trash2 size={14} />}
              </button>
            )}
          </div>
        )}
      </div>

      {/* Pending approvals */}
      {pendingApprovals.length > 0 && (
        <div className="sidebar-section inbox-section">
          <div className="section-head">
            <span className="inbox-title">
              <AlertCircle size={13} /> Permissions ({pendingApprovals.length})
            </span>
          </div>
          <div className="inbox-list">
            {pendingApprovals.map((ap) => (
              <div key={ap.id} className="inbox-card">
                <div className="inbox-meta">
                  <span className="mono-badge">{ap.tool_name}</span>
                </div>
                <div className="inbox-summary">{ap.summary}</div>
                <div className="inbox-actions">
                  <button
                    type="button"
                    className="btn-sm btn-reject"
                    onClick={() => onResolveApproval(ap.id, false)}
                  >
                    <X size={13} /> Reject
                  </button>
                  <button
                    type="button"
                    className="btn-sm btn-approve"
                    onClick={() => onResolveApproval(ap.id, true)}
                  >
                    <Check size={13} /> Allow
                  </button>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      <div className="sidebar-section sidebar-sessions">
        <div className="chat-tools">
          <label className="chat-search">
            <Search size={15} />
            <input
              value={search}
              placeholder="Search chats"
              onChange={(e) => setSearch(e.target.value)}
            />
            {search && (
              <button type="button" onClick={() => setSearch("")} aria-label="Clear search">
                <X size={14} />
              </button>
            )}
          </label>
          <button
            ref={filterRef}
            type="button"
            className={`icon-btn ${filter !== "all" ? "active" : ""}`}
            onClick={() => setFilterOpen(true)}
            title="Filter chats"
            aria-label="Filter chats"
            aria-haspopup="dialog"
            aria-expanded={filterOpen}
          >
            <ListFilter size={17} />
          </button>
          <Popover
            open={filterOpen}
            title="Filter chats"
            anchor={filterRef}
            width={220}
            onClose={() => setFilterOpen(false)}
          >
            {filterRow("all", "All chats")}
            {filterRow("active", "Working")}
            {filterRow("unread", "Unread")}
            {agents.length > 0 && <div className="menu-divider" />}
            {agents.map((kind) => filterRow(kind, shortAgentName(kind)))}
          </Popover>
        </div>

        <div className="session-list">
          {rows.length === 0 ? (
            <div className="muted-empty">
              {!activeProjectId
                ? "Open a workspace first."
                : sessions.length === 0
                ? "Start a conversation to see it here."
                : "No chats found."}
            </div>
          ) : (
            rows.map(({ session, depth }) => {
              const wt = worktreeMap.get(session.worktree_id);
              const isActive = session.id === activeSessionId;
              const isConfirming = confirmDeleteSessId === session.id;
              const isUnread = session.unread && !isActive;
              const showsStatus = ["working", "blocked", "error"].includes(session.status);

              return (
                <div
                  key={session.id}
                  className={`session-row ${isActive ? "active" : ""} ${isUnread ? "unread" : ""} ${
                    isConfirming ? "confirming" : ""
                  }`}
                  style={depth > 0 ? { paddingLeft: `${10 + depth * 16}px` } : undefined}
                  onClick={() => onSelectSession(session.id)}
                  role="button"
                  tabIndex={0}
                  onKeyDown={(e) => {
                    if (e.target !== e.currentTarget) return;
                    if (e.key === "Enter" || e.key === " ") onSelectSession(session.id);
                  }}
                >
                  <AgentMark kind={session.agent_kind} />
                  <span className="session-title">{session.title}</span>
                  {wt && !wt.is_main && (
                    <span className="session-branch" title={wt.branch} aria-label={`Branch ${wt.branch}`}>
                      <GitBranch size={13} />
                    </span>
                  )}
                  {showsStatus && (
                    <span
                      className={`status-dot status-${session.status}`}
                      title={STATUS_LABEL[session.status]}
                      aria-label={STATUS_LABEL[session.status]}
                    />
                  )}
                  {isUnread && !showsStatus && <span className="unread-dot" aria-label="Unread" />}
                  <span className="session-time">{shortTime(session.updated_at, now)}</span>
                  <button
                    type="button"
                    className={`session-del-btn ${isConfirming ? "confirm" : ""}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      if (isConfirming) {
                        setConfirmDeleteSessId(null);
                        onDeleteSession(session.id);
                      } else {
                        setConfirmDeleteSessId(session.id);
                        window.setTimeout(
                          () =>
                            setConfirmDeleteSessId((cur) => (cur === session.id ? null : cur)),
                          3000
                        );
                      }
                    }}
                    title={isConfirming ? "Tap again to delete" : "Delete chat"}
                    aria-label={isConfirming ? `Confirm delete ${session.title}` : `Delete ${session.title}`}
                  >
                    {isConfirming ? <Check size={14} /> : <Trash2 size={14} />}
                  </button>
                </div>
              );
            })
          )}
        </div>
      </div>

      {/* Footer: Settings + Theme */}
      <div className="sidebar-footer">
        <button
          type="button"
          className="sidebar-footer-btn"
          onClick={onOpenSettings}
          title="Settings"
          aria-label="Open Settings"
        >
          <Settings size={16} />
          <span>Settings</span>
          {hasUpdate && <span className="update-dot" aria-label="Update available" />}
        </button>
        <button
          type="button"
          className="icon-btn"
          onClick={onToggleTheme}
          title={resolvedTheme === "dark" ? "Switch to light mode" : "Switch to dark mode"}
          aria-label={resolvedTheme === "dark" ? "Switch to light mode" : "Switch to dark mode"}
        >
          {resolvedTheme === "dark" ? <Sun size={16} /> : <Moon size={16} />}
        </button>
      </div>
    </aside>
  );
};
