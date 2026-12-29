import React, { Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Globe, TerminalSquare, X } from "lucide-react";
import { AgentKind, agentLabel, api, GithubIssue, Project, Session, Worktree } from "./api/client";
import { defaultConfigForKind, engineSpecForKind, isEngineReady, NATIVE_ENGINE_SPECS } from "./api/engines";
import { RecoveryBanner, UpdateBanner } from "./components/AppBanners";
import { AppHeader } from "./components/AppHeader";
import { ChatPane } from "./components/ChatPane";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { HandoffModal } from "./components/HandoffModal";
import { NewProjectModal } from "./components/NewProjectModal";
import { NewSessionModal } from "./components/NewSessionModal";
import { SessionMenu } from "./components/SessionMenu";
import type { SettingsTab } from "./components/SettingsModal";
import { Sidebar } from "./components/Sidebar";
import { useBackButton, useOverlayCloser } from "./hooks/useBackButton";
import { usePackageJob } from "./hooks/usePackageJob";
import { usePanes } from "./hooks/usePanes";
import { useTheme } from "./hooks/useTheme";
import { useUpdates } from "./hooks/useUpdates";
import { useWorkspace } from "./hooks/useWorkspace";
import { deriveQuickTitle, quickConfigFor, upsertSession } from "./utils/sessions";

const TerminalPane = React.lazy(() =>
  import("./components/TerminalPane").then((m) => ({ default: m.TerminalPane }))
);
const SettingsModal = React.lazy(() =>
  import("./components/SettingsModal").then((m) => ({ default: m.SettingsModal }))
);
const DiffFilesPane = React.lazy(() =>
  import("./components/DiffFilesPane").then((m) => ({ default: m.DiffFilesPane }))
);
const PreviewPane = React.lazy(() =>
  import("./components/PreviewPane").then((m) => ({ default: m.PreviewPane }))
);
const CommandPalette = React.lazy(() =>
  import("./components/CommandPalette").then((m) => ({ default: m.CommandPalette }))
);

export const App: React.FC = () => {
  const [toast, setToast] = useState<string | null>(null);
  const notify = useCallback((msg: string) => {
    setToast(msg);
    window.setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 3000);
  }, []);

  const [showSettings, setShowSettings] = useState(false);
  const updates = useUpdates(notify);
  const { otaCheck } = updates;
  const { pkgLogs, pkgJob, pkgDoneTick, runPkgJob, addPkgLog, forgetRunningPkgJob } = usePackageJob();
  const {
    daemonInfo,
    refreshInfo,
    projects,
    setProjects,
    activeProjectId,
    setActiveProjectId,
    activeProject,
    worktrees,
    setWorktrees,
    activeWorktree,
    worktreeFiles,
    refreshWorktreeFiles,
    sessions,
    setSessions,
    activeSessionId,
    setActiveSessionId,
    activeSession,
    events,
    setEvents,
    hasEarlierEvents,
    handleLoadEarlier,
    streamBuffers,
    startStream,
    approvals,
    setApprovals,
    bridges,
    setBridges,
    diffRefreshTick,
    setDiffRefreshTick,
    boardTick,
  } = useWorkspace({
    notify,
    onReady: updates.autoCheckOta,
    onReconnect: forgetRunningPkgJob,
    onPkgLog: (line, done, error) => {
      addPkgLog(line, done, error);
      if (done && !showSettings) notify(line);
    },
    onOtaProgress: updates.setOtaProgress,
  });
  const {
    isCompact,
    isNarrowInspector,
    centerMode,
    setCenterMode,
    isSplit,
    setSplitMode,
    splitRightPane,
    setSplitRightPane,
    terminalMounted,
    setTerminalMounted,
    terminalVisible,
    previewMounted,
    setPreviewMounted,
    previewVisible,
    showSidebar,
    setShowSidebar,
    closeOnCompact,
    showInspector,
    setShowInspector,
    inspectorMounted,
    setInspectorMounted,
    showTerminal,
    handleOpenPreview,
    handleToggleSplit,
    handleTouchStart,
    handleTouchEnd,
  } = usePanes();
  const { themePref, setThemePref, resolvedTheme, handleToggleTheme } = useTheme(isCompact);

  const [quickAgent, setQuickAgent] = useState<AgentKind>("claude_bridge");
  const quickAgentTouchedRef = useRef(false);

  const [showPalette, setShowPalette] = useState(false);
  const [paletteOpenFile, setPaletteOpenFile] = useState<{ path: string; nonce: number } | null>(null);
  const [inspectorRequestedTab, setInspectorRequestedTab] = useState<{
    tab: "diff" | "files" | "board" | "issues";
    nonce: number;
  } | null>(null);
  const [attachingTui, setAttachingTui] = useState(false);
  const [tuiError, setTuiError] = useState<{ sessionId: string; message: string } | null>(null);
  const [changedFilesCount, setChangedFilesCount] = useState(0);
  const [composerDraft, setComposerDraft] = useState("");
  const [editingTitle, setEditingTitle] = useState(false);
  const [sessionMenuOpen, setSessionMenuOpen] = useState(false);
  const [showNewProject, setShowNewProject] = useState(false);
  const [showNewSession, setShowNewSession] = useState(false);
  const [modalMode, setModalMode] = useState<"spawn" | "handoff" | null>(null);
  const [settingsInitialTab, setSettingsInitialTab] = useState<SettingsTab>("engines");
  const [settingsInitialKey, setSettingsInitialKey] = useState<string | null>(null);

  const [closeChatOverlay, registerChatOverlayCloser] = useOverlayCloser();
  const [closeTermOverlay, registerTermOverlayCloser] = useOverlayCloser();
  const [closeSidebarOverlay, registerSidebarOverlayCloser] = useOverlayCloser();

  const dismiss = (open: boolean, close: () => void) => () => {
    if (open) close();
    return open;
  };
  useBackButton([
    dismiss(showPalette, () => setShowPalette(false)),
    dismiss(sessionMenuOpen, () => setSessionMenuOpen(false)),
    closeSidebarOverlay,
    closeChatOverlay,
    closeTermOverlay,
    dismiss(showSettings, () => setShowSettings(false)),
    dismiss(showNewSession, () => setShowNewSession(false)),
    dismiss(modalMode !== null, () => setModalMode(null)),
    dismiss(showNewProject, () => setShowNewProject(false)),
    dismiss(showInspector && isNarrowInspector, () => setShowInspector(false)),
    dismiss(showSidebar && isCompact, () => setShowSidebar(false)),
    dismiss(centerMode !== "chat", () => setCenterMode("chat")),
  ]);

  useEffect(() => setEditingTitle(false), [activeSessionId]);

  // Auto-select first installed engine for quick chat until user explicitly chooses one.
  useEffect(() => {
    if (!daemonInfo || quickAgentTouchedRef.current) return;
    const ready = NATIVE_ENGINE_SPECS.find((spec) =>
      isEngineReady(spec.kind, daemonInfo, daemonInfo.engines)
    );
    setQuickAgent(ready?.kind || "direct_llm");
  }, [daemonInfo]);

  // Global Cmd/Ctrl+K shortcut for Command Palette.
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setShowPalette((v) => !v);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const openNewProjectModal = () => {
    setShowNewProject(true);
    closeOnCompact();
  };

  const openNewSession = () => {
    if (!activeProjectId) openNewProjectModal();
    else setShowNewSession(true);
  };

  const openSettings = (tab: SettingsTab = "engines", key?: string) => {
    setSettingsInitialTab(tab);
    setSettingsInitialKey(key ?? null);
    setShowSettings(true);
    closeOnCompact();
  };

  const showProject = (project: Project, worktree: Worktree) => {
    setProjects((prev) => [project, ...prev.filter((p) => p.id !== project.id)]);
    setActiveProjectId(project.id);
    setWorktrees([worktree]);
    notify(`Opened project "${project.name}"`);
  };

  /** Opens a folder as a project, or goes to the project that already has it. */
  const handleOpenFolder = async (path: string) => {
    try {
      const { project, worktree } = await api.createProject("", path, false);
      showProject(project, worktree);
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : "Could not open the folder");
    }
  };

  const handleDeleteProject = async (id: string) => {
    try {
      await api.deleteProject(id);
      const remaining = projects.filter((p) => p.id !== id);
      setProjects(remaining);
      if (activeProjectId === id) {
        const nextPid = remaining[0]?.id || null;
        setActiveProjectId(nextPid);
        if (!nextPid) {
          setWorktrees([]);
          setSessions([]);
          setActiveSessionId(null);
          setEvents([]);
        }
      }
      notify("Removed workspace from list");
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : "Failed to remove workspace");
    }
  };

  // Sessions of this project whose context can go along with a message, latest first.
  const contextSources = useMemo(() => {
    if (!activeSession || activeSession.agent_kind === "pty_terminal") return [];
    return sessions
      .filter(
        (s) =>
          s.project_id === activeSession.project_id &&
          s.id !== activeSession.id &&
          s.agent_kind !== "pty_terminal"
      )
      .sort((a, b) => Date.parse(b.updated_at) - Date.parse(a.updated_at));
  }, [sessions, activeSession]);

  // Suggest one when work moved on elsewhere, or when the last turn here failed and may
  // be sent again. A session that ended in an error has nothing new to pass on.
  const suggestedContext = useMemo(() => {
    if (!activeSession) return null;
    return (
      contextSources.find(
        (s) =>
          s.status !== "error" &&
          s.parent_session_id !== activeSession.id &&
          (activeSession.status === "error" ||
            Date.parse(s.updated_at) > Date.parse(activeSession.updated_at))
      ) ?? null
    );
  }, [contextSources, activeSession]);

  const handleOpenTerminal = useCallback(
    async (targetSession?: Session | null) => {
      showTerminal();
      const sess = targetSession ?? activeSession;
      if (!sess) return;
      setAttachingTui(true);
      setTuiError(null);
      try {
        const res = await api.attachSessionTui(sess.id);
        setSessions((prev) =>
          prev.map((s) => (s.id === sess.id ? { ...s, pty_id: res.id } : s))
        );
      } catch (e: unknown) {
        const message = e instanceof Error ? e.message : "Failed to attach session terminal";
        setTuiError({ sessionId: sess.id, message });
        notify(message);
      } finally {
        setAttachingTui(false);
      }
    },
    [activeSession, showTerminal, notify, setSessions]
  );

  const handleOpenBoard = useCallback(() => {
    setInspectorMounted(true);
    setShowInspector(true);
    setInspectorRequestedTab({ tab: "board", nonce: Date.now() });
  }, []);

  const handleOpenPaletteFile = useCallback((path: string) => {
    setInspectorMounted(true);
    setShowInspector(true);
    setInspectorRequestedTab({ tab: "files", nonce: Date.now() });
    setPaletteOpenFile({ path, nonce: Date.now() });
  }, []);

  const handleWorktreeChanged = useCallback(() => {
    if (activeProjectId) {
      api.listWorktrees(activeProjectId).then(setWorktrees).catch(() => {});
    }
    refreshWorktreeFiles();
    setDiffRefreshTick((t) => t + 1);
  }, [activeProjectId, refreshWorktreeFiles]);

  const handleStartIssueWorktree = useCallback(
    async (issue: GithubIssue) => {
      if (!activeProjectId) {
        notify("Open or create a project first");
        return;
      }
      try {
        const wtName = `issue-${issue.number}`;
        const branch = `feat/issue-${issue.number}`;
        let wt = worktrees.find((w) => w.name === wtName || w.branch === branch) || null;
        if (!wt) {
          wt = await api.createWorktree(activeProjectId, wtName, branch);
          setWorktrees((prev) => (prev.some((x) => x.id === wt!.id) ? prev : [...prev, wt!]));
        }
        const cfg = quickConfigFor(quickAgent);
        const s = await api.createSession({
          project_id: activeProjectId,
          worktree_id: wt.id,
          title: `Issue #${issue.number}: ${issue.title}`.slice(0, 60),
          agent_kind: quickAgent,
          provider: cfg.provider,
          command: cfg.command,
          auto_approve: false,
        });
        setSessions((prev) => upsertSession(prev, s));
        setActiveSessionId(s.id);
        setCenterMode("chat");
        if (isNarrowInspector) setShowInspector(false);
        const prompt = [
          `Work on GitHub Issue #${issue.number}: ${issue.title}`,
          `URL: ${issue.url}`,
          issue.body?.trim() ? `\n${issue.body.trim().slice(0, 2000)}` : "",
          `\nPlease inspect the repo and propose or implement a minimal fix on branch \`${wt.branch}\`.`,
        ]
          .filter(Boolean)
          .join("\n");
        setComposerDraft(prompt);
        notify(`Prepared worktree ${wt.branch} for Issue #${issue.number}`);
      } catch (e: unknown) {
        notify(e instanceof Error ? e.message : "Failed to start issue worktree");
      }
    },
    [activeProjectId, worktrees, quickAgent, isNarrowInspector, notify]
  );

  const handleOpenChat = useCallback(() => {
    setCenterMode("chat");
    refreshInfo();
  }, [refreshInfo, setCenterMode]);

  const handleSelectSession = (idOrSession: string | Session) => {
    const sessObj =
      typeof idOrSession === "string"
        ? sessions.find((x) => x.id === idOrSession) || null
        : idOrSession;
    const id = typeof idOrSession === "string" ? idOrSession : idOrSession.id;

    setActiveSessionId(id);
    closeOnCompact();
    if (sessObj?.agent_kind === "pty_terminal") {
      void handleOpenTerminal(sessObj);
    } else {
      setCenterMode("chat");
    }
  };

  const handleNewChat = () => {
    if (!activeProjectId) {
      openNewProjectModal();
      return;
    }
    setActiveSessionId(null);
    setCenterMode("chat");
    setEvents([]);
    closeOnCompact();
  };

  const handleQuickStartPrompt = async (
    prompt: string,
    agentOverride?: AgentKind,
    mode?: string
  ) => {
    const kind = agentOverride || quickAgent;
    if (!activeProjectId) {
      setComposerDraft(prompt);
      openNewProjectModal();
      notify("Create or open a workspace first");
      return;
    }
    const cfg = quickConfigFor(kind);
    try {
      const s = await api.createSession({
        project_id: activeProjectId,
        worktree_id: activeWorktree?.id,
        title: deriveQuickTitle(prompt, kind),
        agent_kind: kind,
        provider: cfg.provider,
        mode,
        command: cfg.command,
        auto_approve: false,
      });
      setSessions((prev) => upsertSession(prev, s));
      setActiveSessionId(s.id);
      setCenterMode("chat");
      startStream(s.id);
      await api.sendTurn(s.id, prompt);
    } catch (e: unknown) {
      setComposerDraft(prompt);
      notify(e instanceof Error ? e.message : "Failed to start chat");
    }
  };

  const launchTui = async (installed: boolean) => {
    if (installed) await handleOpenTerminal();
    else openSettings("engines");
  };

  const createEngineSession = async (kind: AgentKind, provider?: string) => {
    if (!activeProjectId) {
      notify("Open or create a project first");
      return null;
    }
    const label = engineSpecForKind(kind)?.label || agentLabel(kind);
    const cfg = defaultConfigForKind(kind);
    try {
      const s = await api.createSession({
        project_id: activeProjectId,
        worktree_id: activeWorktree?.id,
        title: label,
        agent_kind: kind,
        provider: provider || cfg.provider,
        command: cfg.command || undefined,
        auto_approve: false,
      });
      setSessions((prev) => upsertSession(prev, s));
      setShowSettings(false);
      return s;
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : `Failed to start ${label}`);
      return null;
    }
  };

  const handleStartEngineSession = async (kind: AgentKind, provider?: string) => {
    const s = await createEngineSession(kind, provider);
    if (!s) return;
    handleSelectSession(s);
    notify(`Started "${s.title}"`);
  };

  const handleOpenEngineTerminal = async (kind: AgentKind) => {
    const s = await createEngineSession(kind);
    if (!s) return;
    setActiveSessionId(s.id);
    closeOnCompact();
    await handleOpenTerminal(s);
  };

  const handleDeleteSession = async (id: string) => {
    try {
      await api.deleteSession(id);
      setSessions((prev) => prev.filter((s) => s.id !== id));
      if (activeSessionId === id) {
        setActiveSessionId(null);
      }
      setSessionMenuOpen(false);
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : "Failed to delete session");
    }
  };

  const handleResolveApproval = async (id: string, approved: boolean) => {
    try {
      await api.resolveApproval(id, approved);
      setApprovals((prev) => prev.filter((a) => a.id !== id));
      notify(approved ? "Allowed tool call" : "Rejected tool call");
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : "Failed to resolve approval");
    }
  };

  const handleSendPrompt = async (prompt: string, contextFrom?: string): Promise<boolean> => {
    if (!activeSessionId) return false;
    startStream(activeSessionId);
    try {
      await api.sendTurn(activeSessionId, prompt, contextFrom);
      return true;
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : "Failed to send message");
      return false;
    }
  };

  const handleCancelTurn = async () => {
    if (!activeSessionId) return;
    try {
      await api.cancelTurn(activeSessionId);
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : "Failed to stop turn");
    }
  };

  const handleSaveRename = async (title: string) => {
    const trimmed = title.trim();
    if (!activeSessionId || !trimmed) {
      setEditingTitle(false);
      return;
    }
    try {
      const updated = await api.renameSession(activeSessionId, trimmed);
      setSessions((prev) => upsertSession(prev, updated));
      setEditingTitle(false);
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : "Failed to rename session");
    }
  };

  const handleQuoteToAgent = (snippet: string) => {
    setComposerDraft((prev) => (prev ? `${prev}\n\n${snippet}` : snippet));
    if (!isSplit) setCenterMode("chat");
    if (isNarrowInspector) setShowInspector(false);
    notify("Quoted into composer");
  };

  const activeStream = activeSessionId ? streamBuffers[activeSessionId] : undefined;
  const pendingCount = approvals.filter((a) => a.status === "pending").length;
  const nativeClaudeInstalled = !!daemonInfo?.claude_native?.claude_installed;
  const nativeAgyInstalled = !!daemonInfo?.agy_native?.installed;
  const nativeCodexInstalled = !!daemonInfo?.codex_native?.installed;
  const shellClasses = [
    "app-shell",
    showSidebar ? "sidebar-open" : "sidebar-collapsed",
    showInspector ? "with-inspector" : "",
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <div
      className={shellClasses}
      onTouchStart={handleTouchStart}
      onTouchEnd={handleTouchEnd}
    >
      {/* Mobile / Narrow Backdrop */}
      {((isCompact && showSidebar) || (isNarrowInspector && showInspector)) && (
        <div
          className="drawer-backdrop"
          onClick={() => {
            if (isNarrowInspector && showInspector) setShowInspector(false);
            if (isCompact && showSidebar) setShowSidebar(false);
          }}
          aria-hidden="true"
        />
      )}

      {/* Left Navigation Drawer / Sidebar */}
      <div className="pane-sidebar">
        <Sidebar
          projects={projects}
          activeProjectId={activeProjectId}
          worktrees={worktrees}
          sessions={sessions}
          activeSessionId={activeSessionId}
          approvals={approvals}
          resolvedTheme={resolvedTheme}
          onToggleTheme={handleToggleTheme}
          onToggleSidebar={() => setShowSidebar((v) => !v)}
          onSelectProject={setActiveProjectId}
          onNewProject={openNewProjectModal}
          onDeleteProject={handleDeleteProject}
          onSelectSession={(id) => handleSelectSession(id)}
          onDeleteSession={handleDeleteSession}
          onNewChat={handleNewChat}
          onNewSession={() => {
            setShowNewSession(true);
            if (isCompact) setShowSidebar(false);
          }}
          onResolveApproval={handleResolveApproval}
          onOpenSettings={() => openSettings("engines")}
          onRegisterOverlayCloser={registerSidebarOverlayCloser}
          hasUpdate={!!(otaCheck?.web_update_available || otaCheck?.app_update_available)}
        />
      </div>

      {/* Center Canvas */}
      <main className="pane-center">
        <AppHeader
          session={activeSession}
          editingTitle={editingTitle}
          onRename={(title) => void handleSaveRename(title)}
          isCompact={isCompact}
          isSplit={isSplit}
          showSidebar={showSidebar}
          showInspector={showInspector}
          terminalVisible={terminalVisible}
          previewVisible={previewVisible}
          pendingCount={pendingCount}
          changedFilesCount={changedFilesCount}
          onOpenSidebar={() => setShowSidebar(true)}
          onOpenSessionMenu={() => setSessionMenuOpen(true)}
          onOpenPalette={() => setShowPalette(true)}
          onNewChat={handleNewChat}
          onOpenChat={handleOpenChat}
          onOpenTerminal={() => void handleOpenTerminal()}
          onOpenPreview={handleOpenPreview}
          onToggleSplit={handleToggleSplit}
          onToggleInspector={() => setShowInspector((v) => !v)}
        />

        <div className="center-body">
          <RecoveryBanner notice={daemonInfo?.recovery_notice} />
          {updates.updateOffered && otaCheck && (
            <UpdateBanner
              check={otaCheck}
              applying={updates.otaApplyingWeb}
              onApplyWeb={() => void updates.handleQuickApplyWebOta()}
              onShowSettings={() => openSettings("system")}
              onDismiss={updates.dismissUpdate}
            />
          )}
          <div className={`center-panes ${isSplit ? "is-split" : ""}`}>
            <div className={isSplit || centerMode === "chat" ? "split-left-pane" : "hidden"}>
              <ErrorBoundary name="Chat" resetKey={activeSessionId}>
                <ChatPane
                  visible={isSplit || centerMode === "chat"}
                  session={activeSession}
                  projects={projects}
                  activeProject={activeProject}
                  activeWorktreeBranch={activeWorktree?.branch || null}
                  worktreeFiles={worktreeFiles}
                  onRefreshWorktreeFiles={refreshWorktreeFiles}
                  onOpenPreview={handleOpenPreview}
                  onOpenBoard={handleOpenBoard}
                  onNewChat={handleNewChat}
                  quickAgent={quickAgent}
                  onSelectQuickAgent={(kind) => {
                    quickAgentTouchedRef.current = true;
                    setQuickAgent(kind);
                  }}
                  onSelectProject={setActiveProjectId}
                  onNewProject={openNewProjectModal}
                  onOpenFolder={(path) => void handleOpenFolder(path)}
                  onQuickStartPrompt={handleQuickStartPrompt}
                  onRegisterOverlayCloser={registerChatOverlayCloser}
                  onOpenInspector={() => setShowInspector(true)}
                  onOpenAdvancedNewSession={openNewSession}
                  events={events}
                  hasEarlier={hasEarlierEvents}
                  onLoadEarlier={handleLoadEarlier}
                  approvals={approvals}
                  composerDraft={composerDraft}
                  streamingText={activeStream?.text || ""}
                  streamingThinking={activeStream?.thinking || ""}
                  nativeClaudeInstalled={nativeClaudeInstalled}
                  nativeAgyInstalled={nativeAgyInstalled}
                  nativeCodexInstalled={nativeCodexInstalled}
                  opencodeAvailable={!!daemonInfo?.opencode_available}
                  engines={daemonInfo?.engines}
                  onOpenClaudeSettings={() => openSettings("engines")}
                  onOpenKeySettings={(key) => openSettings("keys", key)}
                  onComposerDraftChange={setComposerDraft}
                  onSendPrompt={handleSendPrompt}
                  contextSources={contextSources}
                  suggestedContext={suggestedContext}
                  onCancelTurn={handleCancelTurn}
                  onResolveApproval={handleResolveApproval}
                  onJumpSession={(id) => handleSelectSession(id)}
                  onOpenSpawn={() => setModalMode("spawn")}
                  onOpenHandoff={() => setModalMode("handoff")}
                  onSwitchTerminal={() => {
                    void handleOpenTerminal();
                  }}
                  onLaunchClaudeTui={() => void launchTui(nativeClaudeInstalled)}
                  onLaunchAgyTui={() => void launchTui(nativeAgyInstalled)}
                  onLaunchCodexTui={() => void launchTui(nativeCodexInstalled)}
                  onCopyNotice={notify}
                />
              </ErrorBoundary>
            </div>
            <div className={isSplit ? "split-right-pane" : centerMode !== "chat" ? "fill" : "hidden"}>
              {isSplit && (
                <div className="split-right-bar">
                  <button
                    type="button"
                    className={`split-tab ${splitRightPane === "terminal" ? "active" : ""}`}
                    onClick={() => {
                      setTerminalMounted(true);
                      setSplitRightPane("terminal");
                    }}
                  >
                    <TerminalSquare size={13} /> Terminal
                  </button>
                  <button
                    type="button"
                    className={`split-tab ${splitRightPane === "preview" ? "active" : ""}`}
                    onClick={() => {
                      setPreviewMounted(true);
                      setSplitRightPane("preview");
                    }}
                  >
                    <Globe size={13} /> Preview
                  </button>
                  <button
                    type="button"
                    className="icon-btn"
                    style={{ marginLeft: "auto", width: 28, height: 28 }}
                    onClick={() => setSplitMode(false)}
                    aria-label="Close split view"
                    title="Exit split view"
                  >
                    <X size={14} />
                  </button>
                </div>
              )}
              <div className={terminalVisible ? "fill" : "hidden"}>
                {terminalMounted && (
                  <ErrorBoundary name="Terminal" resetKey={activeSessionId}>
                    <Suspense fallback={null}>
                      <TerminalPane
                        session={activeSession}
                        worktreePath={activeWorktree?.path || null}
                        theme={resolvedTheme}
                        engines={daemonInfo?.engines}
                        opencodeAvailable={!!daemonInfo?.opencode_available}
                        nativeClaudeInstalled={nativeClaudeInstalled}
                        nativeAgyInstalled={nativeAgyInstalled}
                        nativeCodexInstalled={nativeCodexInstalled}
                        attaching={attachingTui}
                        attachError={
                          tuiError && tuiError.sessionId === activeSession?.id ? tuiError.message : null
                        }
                        onResumeSessionTui={() => {
                          void handleOpenTerminal();
                        }}
                        onOpenClaudeSettings={() => openSettings("engines")}
                        onOpenEnginesSettings={() => openSettings("engines")}
                        onRegisterOverlayCloser={registerTermOverlayCloser}
                        onError={notify}
                        visible={terminalVisible}
                        onPtyAttached={(sid, ptyId) => {
                          setSessions((prev) =>
                            prev.map((s) => (s.id === sid ? { ...s, pty_id: ptyId } : s))
                          );
                        }}
                      />
                    </Suspense>
                  </ErrorBoundary>
                )}
              </div>
              <div className={previewVisible ? "fill" : "hidden"}>
                {previewMounted && (
                  <ErrorBoundary name="Preview">
                    <Suspense fallback={null}>
                      <PreviewPane
                        visible={previewVisible}
                        onQuoteToAgent={handleQuoteToAgent}
                        onOpenTerminal={() => {
                          void handleOpenTerminal();
                        }}
                        onNotice={notify}
                      />
                    </Suspense>
                  </ErrorBoundary>
                )}
              </div>
            </div>
          </div>
        </div>
      </main>

      {/* Right Slide-Over Inspector */}
      <div className="pane-inspector">
        {inspectorMounted && (
          <ErrorBoundary name="Changes and files" resetKey={activeWorktree?.id}>
            <Suspense fallback={null}>
              <DiffFilesPane
                projectId={activeProjectId}
                worktree={activeWorktree}
                boardTick={boardTick}
                refreshTick={diffRefreshTick + pkgDoneTick}
                initialOpenFile={paletteOpenFile}
                requestedTab={inspectorRequestedTab}
                onChangedCount={setChangedFilesCount}
                onQuoteToAgent={handleQuoteToAgent}
                onStartIssueWorktree={handleStartIssueWorktree}
                onWorktreeChanged={handleWorktreeChanged}
                onOpenTools={() => openSettings("tools")}
                onClose={isNarrowInspector ? () => setShowInspector(false) : undefined}
              />
            </Suspense>
          </ErrorBoundary>
        )}
      </div>

      {/* Session Actions Bottom Sheet */}
      <SessionMenu
        open={sessionMenuOpen}
        session={activeSession}
        branch={activeWorktree?.branch}
        inTerminal={centerMode === "terminal"}
        onClose={() => setSessionMenuOpen(false)}
        onOpenChat={handleOpenChat}
        onOpenTerminal={() => void handleOpenTerminal()}
        onHandoff={() => setModalMode("handoff")}
        onSpawn={() => setModalMode("spawn")}
        onRename={() => setEditingTitle(true)}
        onNewSession={openNewSession}
        onDelete={(id) => void handleDeleteSession(id)}
      />

      {/* Modals (responsive bottom sheets on mobile) */}
      {showNewProject && (
        <NewProjectModal
          defaultBase={daemonInfo?.default_project_base || "/data/data/com.prb.cc/files/usr/home"}
          gitAvailable={!daemonInfo || daemonInfo.git_available}
          onClose={() => setShowNewProject(false)}
          onOpened={showProject}
        />
      )}

      {showNewSession && activeProjectId && (
        <NewSessionModal
          projectId={activeProjectId}
          worktrees={worktrees}
          bridges={bridges}
          engines={daemonInfo?.engines}
          nativeClaudeInstalled={nativeClaudeInstalled}
          nativeAgyInstalled={nativeAgyInstalled}
          nativeCodexInstalled={nativeCodexInstalled}
          opencodeAvailable={!!daemonInfo?.opencode_available}
          onClose={() => setShowNewSession(false)}
          onCreate={async (payload) => {
            const s = await api.createSession(payload);
            setSessions((prev) => upsertSession(prev, s));
            handleSelectSession(s);
            notify(`Started "${s.title}"`);
          }}
        />
      )}

      {modalMode && activeSession && (
        <HandoffModal
          mode={modalMode}
          sourceSession={activeSession}
          onClose={() => setModalMode(null)}
          onSubmitSpawn={async (payload) => {
            const worker = await api.spawnWorker(activeSession.id, payload);
            setSessions((prev) => upsertSession(prev, worker));
            if (activeProjectId) {
              api.listWorktrees(activeProjectId).then(setWorktrees).catch(() => {});
            }
            handleSelectSession(worker);
            notify(`Spawned worker "${worker.title}"`);
          }}
          onSubmitHandoff={async (payload) => {
            const res = await api.handoff(activeSession.id, payload);
            setSessions((prev) => upsertSession(prev, res.target_session));
            if (activeProjectId) {
              api.listWorktrees(activeProjectId).then(setWorktrees).catch(() => {});
            }
            handleSelectSession(res.target_session);
            notify(`Handed off to "${res.target_session.title}"`);
          }}
        />
      )}

      {showSettings && (
        <ErrorBoundary name="Settings" onClose={() => setShowSettings(false)}>
          <Suspense fallback={null}>
            <SettingsModal
              initialTab={settingsInitialTab}
              initialKey={settingsInitialKey}
              themePref={themePref}
              onChangeThemePref={setThemePref}
              pkgDoneTick={pkgDoneTick}
              onClose={() => setShowSettings(false)}
              pkgLogs={pkgLogs}
              pkgJob={pkgJob}
              onRunPkgJob={runPkgJob}
              onBridgesChanged={setBridges}
              onStartEngineSession={handleStartEngineSession}
              onOpenEngineTerminal={handleOpenEngineTerminal}
              otaStatus={updates.otaStatus}
              otaCheck={otaCheck}
              otaProgress={updates.otaProgress}
              onOtaStatusChange={updates.setOtaStatus}
              onOtaCheckChange={(c) => {
                updates.setOtaCheck(c);
                updates.showUpdateAgain();
              }}
              onOtaNotify={notify}
            />
          </Suspense>
        </ErrorBoundary>
      )}

      {showPalette && (
        <ErrorBoundary name="Search" onClose={() => setShowPalette(false)}>
          <Suspense fallback={null}>
            <CommandPalette
              open={showPalette}
              projects={projects}
              sessions={sessions}
              files={worktreeFiles}
              canSplit={!isCompact}
              splitMode={isSplit}
              onClose={() => setShowPalette(false)}
              onNewChat={handleNewChat}
              onSelectProject={setActiveProjectId}
              onSelectSession={(s) => handleSelectSession(s)}
              onOpenFile={handleOpenPaletteFile}
              onOpenTerminal={() => {
                void handleOpenTerminal();
              }}
              onOpenPreview={handleOpenPreview}
              onToggleSplit={handleToggleSplit}
              onOpenHandoff={() => setModalMode("handoff")}
              onOpenSpawn={() => setModalMode("spawn")}
              onOpenSettings={() => openSettings("engines")}
              onToggleTheme={handleToggleTheme}
            />
          </Suspense>
        </ErrorBoundary>
      )}

      {toast && <div className="toast">{toast}</div>}
    </div>
  );
};
