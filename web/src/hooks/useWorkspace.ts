import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  api,
  ApprovalItem,
  BridgeConfig,
  CanonicalEvent,
  DaemonInfo,
  FileEntry,
  getHostToken,
  hostCap,
  OtaProgressEvent,
  Project,
  Session,
  Worktree,
  WsMessage,
} from "../api/client";
import { loadNewEvents, mergeEvents } from "../api/events";
import { dedupeSessions, upsertSession } from "../utils/sessions";
import { useEventSocket } from "./useEventSocket";
import { useStreamBuffers } from "./useStreamBuffers";

interface Listeners {
  notify: (message: string) => void;
  /** Runs once, after the first load. Must not change between renders. */
  onReady: () => Promise<void>;
  onReconnect: () => void;
  onPkgLog: (line: string, done: boolean, error: string | null) => void;
  onOtaProgress: (progress: OtaProgressEvent) => void;
}

/** Projects, sessions and the open chat, kept up to date by the events of the daemon. */
export function useWorkspace({ notify, onReady, onReconnect, onPkgLog, onOtaProgress }: Listeners) {
  const [daemonInfo, setDaemonInfo] = useState<DaemonInfo | null>(null);
  const [projects, setProjects] = useState<Project[]>([]);
  const [activeProjectId, setActiveProjectId] = useState<string | null>(null);
  const [worktrees, setWorktrees] = useState<Worktree[]>([]);
  const [sessions, setSessions] = useState<Session[]>([]);
  const [activeSessionId, setActiveSessionId] = useState<string | null>(null);
  const [events, setEvents] = useState<CanonicalEvent[]>([]);
  const [approvals, setApprovals] = useState<ApprovalItem[]>([]);
  const [bridges, setBridges] = useState<BridgeConfig[]>([]);
  const [worktreeFiles, setWorktreeFiles] = useState<FileEntry[]>([]);
  const [diffRefreshTick, setDiffRefreshTick] = useState(0);
  const [boardTick, setBoardTick] = useState(0);
  const { streamBuffers, addDelta, finishPart, dropStream, startStream } = useStreamBuffers();

  const activeProjectIdRef = useRef<string | null>(null);
  const activeSessionIdRef = useRef<string | null>(null);
  const lastEventSeqRef = useRef<number>(0);

  const loadWorkspace = useCallback(
    async (preferredProjId?: string | null) => {
      try {
        const [info, projs, aps, brs] = await Promise.all([
          api.getInfo(),
          api.listProjects(),
          api.listApprovals(true),
          api.listBridges(),
        ]);
        setDaemonInfo(info);
        setProjects(projs);
        setApprovals(aps);
        setBridges(brs);

        const pid =
          preferredProjId && projs.some((p) => p.id === preferredProjId)
            ? preferredProjId
            : projs[0]?.id || null;
        setActiveProjectId(pid);

        if (pid) {
          const [wts, sess] = await Promise.all([
            api.listWorktrees(pid),
            api.listSessions(pid),
          ]);
          const cleanSess = dedupeSessions(sess);
          setWorktrees(wts);
          setSessions(cleanSess);
          setActiveSessionId((cur) =>
            cur && cleanSess.some((s) => s.id === cur) ? cur : cleanSess[0]?.id || null
          );
        } else {
          setWorktrees([]);
          setSessions([]);
          setActiveSessionId(null);
        }
      } catch (e: unknown) {
        if (e instanceof Error && e.message.includes("401")) {
          notify("Unauthorized — open via Prabu Code Android app or pass ?token=...");
        }
      }
    },
    [notify]
  );

  useEffect(() => {
    const boot = async () => {
      const tok = getHostToken();
      if (tok) {
        try {
          await api.exchangeAuth(tok);
        } catch {
          // Bearer header is still attached
        }
      }
      await loadWorkspace();
      await onReady();
    };
    boot();
  }, [loadWorkspace, onReady]);

  useEffect(() => {
    if (!activeProjectId) return;
    let cancelled = false;
    Promise.all([api.listWorktrees(activeProjectId), api.listSessions(activeProjectId)])
      .then(([wts, sess]) => {
        if (cancelled) return;
        const cleanSess = dedupeSessions(sess);
        setWorktrees(wts);
        setSessions(cleanSess);
        setActiveSessionId((cur) =>
          cur && cleanSess.some((s) => s.id === cur) ? cur : cleanSess[0]?.id || null
        );
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [activeProjectId]);

  const activeProject = useMemo(
    () => projects.find((p) => p.id === activeProjectId) || null,
    [projects, activeProjectId]
  );

  const activeSession = useMemo(
    () => sessions.find((s) => s.id === activeSessionId) || null,
    [sessions, activeSessionId]
  );

  useEffect(() => {
    lastEventSeqRef.current = 0;
    if (!activeSessionId) {
      setEvents([]);
      return;
    }
    let cancelled = false;
    api
      .listEvents(activeSessionId)
      .then((evs) => {
        if (cancelled) return;
        // Keeps what arrived live while this was loading.
        setEvents((prev) =>
          mergeEvents(evs, prev.filter((ev) => ev.session_id === activeSessionId))
        );
      })
      .catch(() => {});

    return () => {
      cancelled = true;
    };
  }, [activeSessionId]);

  // The open chat is read as soon as it can be seen, also when its turn ends later.
  const activeUnread = activeSession?.unread ?? false;
  useEffect(() => {
    if (!activeSessionId || !activeUnread) return;
    const markRead = () => {
      if (document.visibilityState === "visible") api.markRead(activeSessionId).catch(() => {});
    };
    markRead();
    document.addEventListener("visibilitychange", markRead);
    return () => document.removeEventListener("visibilitychange", markRead);
  }, [activeSessionId, activeUnread]);

  // Keep latest IDs/callbacks in refs so the global event WebSocket never reconnects on session switches.
  useEffect(() => {
    activeProjectIdRef.current = activeProjectId;
  }, [activeProjectId]);

  useEffect(() => {
    activeSessionIdRef.current = activeSessionId;
  }, [activeSessionId]);

  useEffect(() => {
    lastEventSeqRef.current = events.reduce(
      (max, ev) =>
        ev.session_id === activeSessionIdRef.current && ev.seq > max ? ev.seq : max,
      0
    );
  }, [events]);

  const loadMissedEvents = useCallback(async () => {
    const sid = activeSessionIdRef.current;
    if (!sid) return;
    try {
      const missed = await loadNewEvents(sid, lastEventSeqRef.current);
      if (activeSessionIdRef.current === sid) setEvents((prev) => mergeEvents(prev, missed));
    } catch {
      // The next reconnect or return to the app tries again.
    }
  }, []);

  const firstEvent = events.find((ev) => ev.session_id === activeSessionId);
  const hasEarlierEvents = !!firstEvent && firstEvent.seq > 1;

  /** Loads the page before the first message shown. The caller adds it to the chat. */
  const handleLoadEarlier = async () => {
    if (!firstEvent) return null;
    const { session_id: sid, seq } = firstEvent;
    try {
      const earlier = await api.listEvents(sid, { beforeSeq: seq });
      return () => {
        if (activeSessionIdRef.current === sid) setEvents((prev) => mergeEvents(prev, earlier));
      };
    } catch (e: unknown) {
      notify(e instanceof Error ? e.message : "Could not load earlier messages");
      return null;
    }
  };

  const reloadMissed = () => {
    onReconnect();
    void loadWorkspace(activeProjectIdRef.current);
    void loadMissedEvents();
  };

  const refreshInfo = useCallback(() => {
    api.getInfo().then(setDaemonInfo).catch(() => {});
  }, []);

  const handleMessage = (msg: WsMessage) => {
    switch (msg.type) {
      case "resync":
        reloadMissed();
        break;
      case "session_updated":
        setSessions((prev) => {
          const projId = activeProjectIdRef.current;
          if (projId && msg.session.project_id !== projId) {
            return prev;
          }
          return upsertSession(prev, msg.session);
        });
        if (msg.session.status !== "working") {
          dropStream(msg.session.id);
          if (msg.session.status === "done") {
            setDiffRefreshTick((t) => t + 1);
          }
        }
        break;
      case "stream_delta":
        addDelta(msg.session_id, msg.kind === "text" ? "text" : "thinking", msg.delta);
        break;
      case "event_appended":
        if (msg.event.payload.type === "assistant_message") finishPart(msg.event.session_id, "text");
        if (msg.event.payload.type === "thinking") finishPart(msg.event.session_id, "thinking");
        if (msg.event.payload.type === "files_changed") {
          setDiffRefreshTick((t) => t + 1);
        }
        if (msg.event.session_id === activeSessionIdRef.current) {
          if (msg.event.seq > lastEventSeqRef.current) {
            lastEventSeqRef.current = msg.event.seq;
          }
          setEvents((prev) =>
            prev.some((x) => x.id === msg.event.id)
              ? prev.map((x) => (x.id === msg.event.id ? msg.event : x))
              : [...prev, msg.event]
          );
        }
        break;
      case "approval_created":
        setApprovals((prev) =>
          prev.some((a) => a.id === msg.approval.id) ? prev : [...prev, msg.approval]
        );
        break;
      case "approval_resolved":
        setApprovals((prev) =>
          prev.map((a) => (a.id === msg.approval.id ? msg.approval : a))
        );
        break;
      case "board_updated":
        if (msg.project_id === activeProjectIdRef.current) {
          setBoardTick((t) => t + 1);
        }
        break;
      case "pkg_log":
        onPkgLog(msg.line, msg.done, msg.error);
        if (msg.done) refreshInfo();
        break;
      case "ota_progress":
        onOtaProgress({
          target: msg.target,
          stage: msg.stage,
          percent: msg.percent,
          message: msg.message,
        });
        if (msg.stage === "error") {
          notify(msg.message);
        }
        break;
      case "handoff_created":
        notify(`Handoff created: ${msg.handoff.goal}`);
        break;
      case "open_external_url": {
        const cap = hostCap();
        if (cap && window.PrabuHost?.openExternalUrl) {
          window.PrabuHost.openExternalUrl(cap, msg.url);
        }
        notify(`Opening browser: ${msg.url}`);
        break;
      }
    }
  };

  useEventSocket(handleMessage, reloadMissed);

  // Android host lifecycle resync
  useEffect(() => {
    const resync = () => {
      loadWorkspace(activeProjectId);
      void loadMissedEvents();
    };
    const onVis = () => {
      if (document.visibilityState === "visible") resync();
    };
    window.addEventListener("prabu:host-resume", resync);
    document.addEventListener("visibilitychange", onVis);
    return () => {
      window.removeEventListener("prabu:host-resume", resync);
      document.removeEventListener("visibilitychange", onVis);
    };
  }, [activeProjectId, loadWorkspace, loadMissedEvents]);

  const activeWorktree = useMemo(
    () =>
      activeSession
        ? worktrees.find((w) => w.id === activeSession.worktree_id) || worktrees[0] || null
        : worktrees[0] || null,
    [worktrees, activeSession]
  );

  const refreshWorktreeFiles = useCallback(() => {
    const wtId = activeWorktree?.id;
    if (!wtId) {
      setWorktreeFiles([]);
      return;
    }
    api
      .listFiles(wtId)
      .then((list) => setWorktreeFiles(list))
      .catch(() => {});
  }, [activeWorktree?.id]);

  useEffect(() => {
    refreshWorktreeFiles();
  }, [refreshWorktreeFiles]);

  return {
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
  };
}
