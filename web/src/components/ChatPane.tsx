import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { flushSync } from "react-dom";
import {
  ArrowDown,
  ArrowRightLeft,
  ArrowUp,
  Check,
  ChevronDown,
  FileCode2,
  FolderGit2,
  GitFork,
  Globe,
  ImagePlus,
  KeyRound,
  Loader2,
  MessageSquareShare,
  Mic,
  Pencil,
  Plus,
  RefreshCw,
  ShieldAlert,
  SlidersHorizontal,
  Square,
  Terminal,
  X,
} from "lucide-react";
import {
  AgentKind,
  agentLabel,
  api,
  ApprovalItem,
  attachmentUrl,
  CanonicalEvent,
  FileEntry,
  hostCap,
  NativeEngineStatus,
  Project,
  Session,
} from "../api/client";
import { isAcpAgentKind, NATIVE_ENGINE_SPECS, shortAgentName } from "../api/engines";
import { keyNamedIn } from "../api/keys";
import { BottomSheet, SheetOptionRow } from "./BottomSheet";
import { useEngineOptions } from "./engineOptions";
import { ModelPicker, ModePicker } from "./ModelPicker";
import { Activity } from "./Activity";
import { ChatEntry, chatEntries, joinMessage, splitMessage, summarizeActivity } from "./chatEntries";
import { AssistantMessage, UserMessage } from "./ChatMessage";
import { ErrorBoundary } from "./ErrorBoundary";
import { FileChanges, OutsideChanges } from "./FileChanges";
import { MarkdownBody } from "./MarkdownBody";
import { Popover } from "./Popover";

/** How close to the top of the chat earlier messages start to load. */
const LOAD_EARLIER_PX = 400;

interface SlashCommandItem {
  cmd: string;
  label: string;
  desc: string;
  prompt?: string;
}

const SLASH_COMMANDS: SlashCommandItem[] = [
  { cmd: "/diff", label: "Review diff", desc: "Inspect uncommitted changes", prompt: "Review the current uncommitted git diff and summarize any risks or bugs." },
  { cmd: "/review", label: "Code review", desc: "Audit recent edits", prompt: "Do a focused code review of the recent changes and suggest minimal improvements." },
  { cmd: "/compact", label: "Summarize session", desc: "Distill key decisions & next steps", prompt: "Summarize what we have accomplished so far, key decisions made, and the exact next steps." },
  { cmd: "/handoff", label: "Handoff", desc: "Transfer context to another agent" },
  { cmd: "/spawn", label: "Spawn worker", desc: "Start a parallel child session" },
  { cmd: "/terminal", label: "Terminal", desc: "Open interactive PTY shell / TUI" },
  { cmd: "/preview", label: "Live Preview", desc: "Preview local dev server & Design Mode" },
  { cmd: "/board", label: "Board", desc: "Open shared project context notes" },
  { cmd: "/clear", label: "New chat", desc: "Start a fresh session" },
];

type ComposerSheet =
  | null
  | { kind: "actions" }
  | { kind: "context" }
  | { kind: "project" }
  | { kind: "quick_agent" }
  | { kind: "model" }
  | { kind: "mode" };

interface ChatPaneProps {
  /** Whether the chat is on screen, rather than only the terminal. */
  visible: boolean;
  session: Session | null;
  projects: Project[];
  activeProject: Project | null;
  activeWorktreeBranch?: string | null;
  worktreeFiles?: FileEntry[];
  onRefreshWorktreeFiles?: () => void;
  onOpenPreview?: () => void;
  onOpenBoard?: () => void;
  onNewChat?: () => void;
  quickAgent: AgentKind;
  onSelectQuickAgent: (kind: AgentKind) => void;
  onSelectProject: (id: string) => void;
  onNewProject: () => void;
  onOpenFolder: (path: string) => void;
  onQuickStartPrompt: (prompt: string, agentOverride?: AgentKind, mode?: string) => Promise<void>;
  onRegisterOverlayCloser: (fn: (() => boolean) | null) => void;
  onOpenInspector: () => void;
  onOpenAdvancedNewSession: () => void;
  events: CanonicalEvent[];
  hasEarlier: boolean;
  /** Resolves to a function that adds the earlier messages, or null when that failed. */
  onLoadEarlier: () => Promise<(() => void) | null>;
  approvals: ApprovalItem[];
  composerDraft: string;
  streamingText: string;
  streamingThinking: string;
  nativeClaudeInstalled: boolean;
  opencodeAvailable: boolean;
  nativeAgyInstalled: boolean;
  nativeCodexInstalled: boolean;
  engines?: NativeEngineStatus[];
  onOpenClaudeSettings: () => void;
  onOpenKeySettings: (key: string) => void;
  onComposerDraftChange: (val: string) => void;
  /** Resolves to false when the message could not be sent. */
  onSendPrompt: (text: string, contextFrom?: string) => Promise<boolean>;
  contextSources: Session[];
  suggestedContext: Session | null;
  onCancelTurn: () => void;
  onResolveApproval: (id: string, approved: boolean) => void;
  onJumpSession: (id: string) => void;
  onOpenSpawn: () => void;
  onOpenHandoff: () => void;
  onSwitchTerminal: () => void;
  onLaunchClaudeTui: () => void;
  onLaunchAgyTui: () => void;
  onLaunchCodexTui: () => void;
  onCopyNotice?: (msg: string) => void;
}

function needsClaudeLoginHint(text: string): boolean {
  const low = text.toLowerCase();
  return (
    low.includes("claude tui") ||
    low.includes("oauth") ||
    low.includes("/login") ||
    low.includes("not logged in") ||
    low.includes("authentication")
  );
}

function needsClaudeInstallHint(text: string): boolean {
  const low = text.toLowerCase();
  return low.includes("not installed yet") || low.includes("native claude code");
}

function needsAgyLoginHint(text: string): boolean {
  const low = text.toLowerCase();
  return low.includes("agy login") || low.includes("-32000") || low.includes("agy cli authentication");
}

function needsCodexLoginHint(text: string): boolean {
  const low = text.toLowerCase();
  return low.includes("codex login") || low.includes("401 unauthorized") || low.includes("missing bearer");
}

export const ChatPane: React.FC<ChatPaneProps> = ({
  visible,
  session,
  projects,
  activeProject,
  activeWorktreeBranch,
  worktreeFiles,
  onRefreshWorktreeFiles,
  onOpenPreview,
  onOpenBoard,
  onNewChat,
  quickAgent,
  onSelectQuickAgent,
  onSelectProject,
  onNewProject,
  onOpenFolder,
  onQuickStartPrompt,
  onRegisterOverlayCloser,
  onOpenInspector,
  onOpenAdvancedNewSession,
  events,
  hasEarlier,
  onLoadEarlier,
  approvals,
  composerDraft,
  streamingText,
  streamingThinking,
  nativeClaudeInstalled,
  opencodeAvailable,
  nativeAgyInstalled,
  nativeCodexInstalled,
  engines,
  onOpenClaudeSettings,
  onOpenKeySettings,
  onComposerDraftChange,
  onSendPrompt,
  contextSources,
  suggestedContext,
  onCancelTurn,
  onResolveApproval,
  onJumpSession,
  onOpenSpawn,
  onOpenHandoff,
  onSwitchTerminal,
  onLaunchClaudeTui,
  onLaunchAgyTui,
  onLaunchCodexTui,
  onCopyNotice,
}) => {
  const scrollRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const actionsRef = useRef<HTMLButtonElement>(null);
  const [showThinking, setShowThinking] = useState(false);
  const [sheet, setSheet] = useState<ComposerSheet>(null);
  const [isNearBottom, setIsNearBottom] = useState(true);
  const [loadingEarlier, setLoadingEarlier] = useState(false);
  const loadingEarlierRef = useRef(false);
  const [startingQuick, setStartingQuick] = useState(false);
  const [attachments, setAttachments] = useState<string[]>([]);
  /** What was in the composer before a sent message was put there to edit. */
  const [beforeEdit, setBeforeEdit] = useState<{ draft: string; attachments: string[] } | null>(null);
  const [uploadingImage, setUploadingImage] = useState(false);
  const [contextChoice, setContextChoice] = useState<"offered" | "added" | "dismissed">("offered");
  const [pickedContextId, setPickedContextId] = useState<string | null>(null);
  const contextSource =
    contextSources.find((s) => s.id === pickedContextId) ?? suggestedContext;
  const [pickerDismissed, setPickerDismissed] = useState(false);
  const [pickerIndex, setPickerIndex] = useState(0);
  const [voiceListening, setVoiceListening] = useState(false);
  useEffect(() => {
    setContextChoice("offered");
    setPickedContextId(null);
    setBeforeEdit(null);
  }, [session?.id]);

  const sessionIdRef = useRef(session?.id);
  sessionIdRef.current = session?.id;
  const draftRef = useRef(composerDraft);
  useEffect(() => {
    draftRef.current = composerDraft;
  }, [composerDraft]);

  const hasNativeVoice = useMemo(() => {
    const cap = hostCap();
    try {
      return !!(cap && window.PrabuHost?.hasVoiceDictation?.(cap));
    } catch {
      return false;
    }
  }, []);

  const hasWebSpeech = useMemo(() => {
    const w = window as unknown as Record<string, unknown>;
    return typeof w.SpeechRecognition === "function" || typeof w.webkitSpeechRecognition === "function";
  }, []);

  const voiceSupported = hasNativeVoice || hasWebSpeech;

  useEffect(() => {
    const onVoice = (e: Event) => {
      const text = (e as CustomEvent<string>).detail;
      if (!text) return;
      const cur = draftRef.current;
      const next = cur && !cur.endsWith(" ") && !cur.endsWith("\n") ? `${cur} ${text}` : `${cur}${text}`;
      onComposerDraftChange(next);
      setVoiceListening(false);
    };
    window.addEventListener("prabu:voice-result", onVoice);
    return () => window.removeEventListener("prabu:voice-result", onVoice);
  }, [onComposerDraftChange]);

  const handleStartVoice = () => {
    if (!voiceSupported) return;
    if (hasNativeVoice) {
      const cap = hostCap();
      if (cap && window.PrabuHost?.startVoiceDictation?.(cap, "")) {
        setVoiceListening(true);
        window.setTimeout(() => setVoiceListening(false), 15000);
      }
      return;
    }
    const w = window as unknown as {
      SpeechRecognition?: new () => {
        lang: string;
        interimResults: boolean;
        onresult: ((ev: { results: ArrayLike<ArrayLike<{ transcript: string }>> }) => void) | null;
        onerror: (() => void) | null;
        onend: (() => void) | null;
        start: () => void;
      };
      webkitSpeechRecognition?: new () => {
        lang: string;
        interimResults: boolean;
        onresult: ((ev: { results: ArrayLike<ArrayLike<{ transcript: string }>> }) => void) | null;
        onerror: (() => void) | null;
        onend: (() => void) | null;
        start: () => void;
      };
    };
    const Ctor = w.SpeechRecognition || w.webkitSpeechRecognition;
    if (!Ctor) return;
    try {
      const rec = new Ctor();
      rec.lang = navigator.language || "en-US";
      rec.interimResults = false;
      rec.onresult = (ev) => {
        const transcript = ev.results?.[0]?.[0]?.transcript?.trim();
        if (transcript) {
          const cur = draftRef.current;
          onComposerDraftChange(
            cur && !cur.endsWith(" ") && !cur.endsWith("\n") ? `${cur} ${transcript}` : `${cur}${transcript}`
          );
        }
      };
      rec.onerror = () => setVoiceListening(false);
      rec.onend = () => setVoiceListening(false);
      setVoiceListening(true);
      rec.start();
    } catch {
      setVoiceListening(false);
    }
  };

  const handleUploadFiles = async (fileList: FileList | File[]) => {
    const imgs = Array.from(fileList).filter((f) => f.type.startsWith("image/") || /\.(png|jpe?g|webp|gif)$/i.test(f.name));
    if (imgs.length === 0) return;
    setUploadingImage(true);
    try {
      for (const file of imgs.slice(0, 4)) {
        const uploaded = await api.uploadAttachment(file);
        setAttachments((prev) => [...prev, uploaded.path]);
      }
    } catch (e: unknown) {
      onCopyNotice?.(e instanceof Error ? e.message : "Failed attaching image");
    } finally {
      setUploadingImage(false);
      if (fileInputRef.current) fileInputRef.current.value = "";
    }
  };

  const slashQueryMatch = useMemo(() => {
    if (pickerDismissed) return null;
    if (composerDraft.includes("\n")) return null;
    const m = composerDraft.match(/^\/([a-zA-Z0-9_-]*)$/);
    return m ? m[1].toLowerCase() : null;
  }, [composerDraft, pickerDismissed]);

  const mentionMatch = useMemo(() => {
    if (pickerDismissed || slashQueryMatch !== null) return null;
    const m = composerDraft.match(/(?:^|\s)@([^\s@]*)$/);
    return m ? m[1].toLowerCase() : null;
  }, [composerDraft, pickerDismissed, slashQueryMatch]);

  const slashMatches = useMemo(() => {
    if (slashQueryMatch === null) return [];
    return SLASH_COMMANDS.filter(
      (c) =>
        !slashQueryMatch ||
        c.cmd.slice(1).includes(slashQueryMatch) ||
        c.label.toLowerCase().includes(slashQueryMatch)
    );
  }, [slashQueryMatch]);

  const mentionMatches = useMemo(() => {
    if (mentionMatch === null) return [];
    const list = (worktreeFiles || []).filter((f) => !f.is_dir);
    return list
      .filter((f) => !mentionMatch || f.path.toLowerCase().includes(mentionMatch))
      .slice(0, 8);
  }, [mentionMatch, worktreeFiles]);

  useEffect(() => {
    setPickerIndex(0);
    if (mentionMatch !== null && (!worktreeFiles || worktreeFiles.length === 0)) {
      onRefreshWorktreeFiles?.();
    }
  }, [mentionMatch, slashQueryMatch, worktreeFiles, onRefreshWorktreeFiles]);

  const insertFileMention = (filePath: string) => {
    const next = composerDraft.replace(/@([^\s@]*)$/, `@${filePath} `);
    onComposerDraftChange(next);
    setPickerDismissed(false);
    textareaRef.current?.focus();
  };

  const runSlashCommand = (item: SlashCommandItem) => {
    onComposerDraftChange("");
    setPickerDismissed(false);
    if (item.prompt) {
      void submitText(item.prompt);
      return;
    }
    switch (item.cmd) {
      case "/handoff":
        onOpenHandoff();
        break;
      case "/spawn":
        onOpenSpawn();
        break;
      case "/terminal":
        if (isClaude) onLaunchClaudeTui();
        else if (isAgy) onLaunchAgyTui();
        else if (isCodex) onLaunchCodexTui();
        else onSwitchTerminal();
        break;
      case "/preview":
        onOpenPreview?.();
        break;
      case "/board":
        onOpenBoard?.();
        break;
      case "/clear":
        onNewChat?.();
        break;
    }
  };

  // Register overlay closer so native Android Back closes open sheets first.
  useEffect(() => {
    onRegisterOverlayCloser(() => {
      if (sheet) {
        setSheet(null);
        return true;
      }
      return false;
    });
    return () => onRegisterOverlayCloser(null);
  }, [sheet, onRegisterOverlayCloser]);

  // Auto-grow composer textarea smoothly from 1 line up to its CSS max-height.
  useEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  }, [composerDraft]);

  const groupedEntries = useMemo(() => chatEntries(events), [events]);

  // Force scroll to bottom when switching sessions.
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    el.scrollTop = el.scrollHeight;
    setIsNearBottom(true);
  }, [session?.id]);

  // Smart auto-scroll while streaming: only follow if user is near the bottom.
  useEffect(() => {
    const el = scrollRef.current;
    if (!el || !isNearBottom) return;
    el.scrollTop = el.scrollHeight;
  }, [groupedEntries.length, streamingText, streamingThinking, isNearBottom]);

  const handleScroll = () => {
    const el = scrollRef.current;
    if (!el) return;
    const dist = el.scrollHeight - el.scrollTop - el.clientHeight;
    setIsNearBottom(dist < 96);
    if (el.scrollTop < LOAD_EARLIER_PX) void loadEarlier();
  };

  const loadEarlier = async () => {
    if (!hasEarlier || loadingEarlierRef.current) return;
    loadingEarlierRef.current = true;
    setLoadingEarlier(true);
    const show = await onLoadEarlier();
    const el = scrollRef.current;
    const belowTop = el ? el.scrollHeight - el.scrollTop : 0;
    flushSync(() => {
      show?.();
      setLoadingEarlier(false);
    });
    // The messages being read stay where they are.
    if (el) el.scrollTop = el.scrollHeight - belowTop;
    loadingEarlierRef.current = false;
  };

  const scrollToBottom = () => {
    const el = scrollRef.current;
    if (!el) return;
    el.scrollTo({ top: el.scrollHeight, behavior: "smooth" });
    setIsNearBottom(true);
  };

  const isWorking = session?.status === "working";
  const isAgy = session?.agent_kind === "agy_cli";
  const isCodex = session?.agent_kind === "codex_cli";
  const isOpenCode = session?.agent_kind === "open_code_acp";
  const isAcp = isAcpAgentKind(session?.agent_kind);
  const isClaude = session?.agent_kind === "claude_bridge";

  const isQuickReady = (kind: AgentKind): boolean => {
    const found = engines?.find((e) => e.agent_kind === kind);
    if (found) return found.installed;
    if (kind === "claude_bridge") return nativeClaudeInstalled;
    if (kind === "open_code_acp") return opencodeAvailable;
    if (kind === "agy_cli") return nativeAgyInstalled;
    if (kind === "codex_cli") return nativeCodexInstalled;
    return kind === "direct_llm" || kind === "generic_acp";
  };

  const quickNativeItems: Array<{ kind: AgentKind; label: string; desc: string; ready: boolean }> =
    NATIVE_ENGINE_SPECS.map((spec) => {
      const ready = isQuickReady(spec.kind);
      const st = engines?.find((e) => e.agent_kind === spec.kind);
      const ver = st?.version ? `v${st.version} · ` : "";
      return {
        kind: spec.kind,
        label: spec.label,
        desc: ready ? `${ver}${spec.meta} · ready` : `${spec.meta} · tap to install in Engines`,
        ready,
      };
    });
  quickNativeItems.sort((a, b) => Number(b.ready) - Number(a.ready));

  const quickAgentItems: Array<{ kind: AgentKind; label: string; desc: string; ready: boolean }> = [
    ...quickNativeItems,
    {
      kind: "direct_llm",
      label: "Direct API",
      desc: "Anthropic, Gemini, OpenAI, OpenRouter, Ollama",
      ready: true,
    },
  ];

  const selectedQuickInfo =
    quickAgentItems.find((a) => a.kind === quickAgent) || quickAgentItems[0];

  const engine = useEngineOptions({
    session,
    agentKind: quickAgent,
    projectId: activeProject?.id ?? null,
    enabled: visible && (session ? isQuickReady(session.agent_kind) : selectedQuickInfo.ready),
    onError: (message) => onCopyNotice?.(message),
  });
  // While an agent works its options come from memory, so a notice is no error then.
  const agentProblem = isAcp && !isWorking && engine.options?.notice;
  const problemKey = agentProblem && keyNamedIn(agentProblem);

  const homeQuickPills: typeof quickAgentItems = (() => {
    const picked: typeof quickAgentItems = [selectedQuickInfo];
    for (const item of quickAgentItems) {
      if (picked.length >= 4) break;
      if (!picked.some((p) => p.kind === item.kind)) {
        picked.push(item);
      }
    }
    return picked;
  })();

  const pendingForSession = new Map<string, ApprovalItem>();
  if (session) {
    for (const a of approvals) {
      if (a.session_id === session.id && a.status === "pending") {
        pendingForSession.set(a.id, a);
      }
    }
  }

  const submitText = async (raw: string) => {
    const t = raw.trim();
    if ((!t && attachments.length === 0) || startingQuick || uploadingImage) return;
    const finalPrompt = joinMessage(attachments, t);
    // Sending an edited message brings back what was being written before it.
    setAttachments(beforeEdit?.attachments ?? []);
    setBeforeEdit(null);
    setPickerDismissed(false);
    if (!session) {
      setStartingQuick(true);
      onComposerDraftChange("");
      try {
        await onQuickStartPrompt(finalPrompt, quickAgent, engine.nextMode ?? undefined);
      } finally {
        setStartingQuick(false);
      }
      return;
    }
    const contextFrom = contextChoice === "added" ? contextSource?.id : undefined;
    setContextChoice("offered");
    setPickedContextId(null);
    draftRef.current = beforeEdit?.draft ?? "";
    onComposerDraftChange(draftRef.current);
    setIsNearBottom(true);
    void onSendPrompt(finalPrompt, contextFrom).then((sent) => {
      // Nothing typed is lost, unless something new was typed or another chat was opened.
      if (sent || draftRef.current || sessionIdRef.current !== session.id) return;
      onComposerDraftChange(t);
      setAttachments((now) => (now.length > 0 ? now : attachments));
    });
    window.requestAnimationFrame(() => {
      const el = scrollRef.current;
      if (el) el.scrollTop = el.scrollHeight;
    });
  };

  const editMessage = (message: string) => {
    const { images, text } = splitMessage(message);
    setBeforeEdit((before) => before ?? { draft: composerDraft, attachments });
    setAttachments(images);
    onComposerDraftChange(text);
    textareaRef.current?.focus();
  };

  const cancelEdit = () => {
    if (!beforeEdit) return;
    setAttachments(beforeEdit.attachments);
    onComposerDraftChange(beforeEdit.draft);
    setBeforeEdit(null);
  };

  const retryMessage = (message: string) => {
    setIsNearBottom(true);
    void onSendPrompt(message);
  };

  const handleStarterPrompt = (prompt: string) => {
    void submitText(prompt);
  };

  const lastEntry = groupedEntries[groupedEntries.length - 1];
  const toolRunning =
    !!isWorking && lastEntry?.kind === "activity" && summarizeActivity(lastEntry.steps, true).running;
  const lastUserMessageId = [...events].reverse().find((e) => e.payload.type === "user_message")?.id;
  const latestChange = [...events].reverse().find((e) => e.payload.type === "files_changed");
  const canSend = (!!composerDraft.trim() || attachments.length > 0) && !startingQuick && !uploadingImage;

  const showHomeCanvas = !session || (groupedEntries.length === 0 && !isWorking);

  const renderEntry = (entry: ChatEntry) => {
    if (entry.kind === "assistant") {
      return <AssistantMessage text={entry.text} />;
    }
    if (entry.kind === "activity") {
      return <Activity steps={entry.steps} live={!!isWorking && entry === lastEntry} />;
    }

    const ev = entry.event;
    const p = ev.payload;
    switch (p.type) {
      case "user_message":
        return (
          <UserMessage
            message={p.text}
            fromTerminal={p.terminal}
            onEdit={() => editMessage(p.text)}
            onRetry={
              ev.id === lastUserMessageId && !isWorking ? () => retryMessage(p.text) : undefined
            }
          />
        );
      case "approval_request": {
        const pending = pendingForSession.get(p.approval_id);
        return (
          <div className="approval-card">
            <div className="approval-head">
              <ShieldAlert size={16} />
              <span>Permission needed</span>
              <span className="mono-badge">{p.tool_name}</span>
            </div>
            <div className="approval-summary mono">{p.summary}</div>
            {pending && (
              <div className="approval-actions">
                <button
                  className="btn-approval btn-reject"
                  onClick={() => onResolveApproval(p.approval_id, false)}
                >
                  <X size={15} /> Reject
                </button>
                <button
                  className="btn-approval btn-allow"
                  onClick={() => onResolveApproval(p.approval_id, true)}
                >
                  <Check size={15} /> Allow
                </button>
              </div>
            )}
          </div>
        );
      }
      case "approval_decision":
        return (
          <div className="system-pill">
            {p.approved ? "Allowed" : "Rejected"}
            {p.reason ? ` — ${p.reason}` : ""}
          </div>
        );
      case "handoff_notice":
        return (
          <button
            className="handoff-banner"
            onClick={() => onJumpSession(p.peer_session_id)}
          >
            <ArrowRightLeft size={14} />
            <span>
              {p.direction === "outgoing" ? "Handed off to" : "Continued from"}{" "}
              <strong>{p.peer_agent}</strong> · {p.summary}
            </span>
          </button>
        );
      case "agent_message":
        return (
          <div className="agent-msg-card">
            <div className="agent-msg-head">
              <MessageSquareShare size={13} />
              <span>Agent message</span>
            </div>
            <div className="prewrap">{p.text}</div>
          </div>
        );
      case "system_notice": {
        const showAgyLogin = p.level === "error" && needsAgyLoginHint(p.text);
        const showCodexLogin =
          p.level === "error" && !showAgyLogin && needsCodexLoginHint(p.text);
        const showClaudeLogin =
          p.level === "error" &&
          !showAgyLogin &&
          !showCodexLogin &&
          needsClaudeLoginHint(p.text);
        const showSetup =
          p.level === "error" &&
          !showAgyLogin &&
          !showCodexLogin &&
          !showClaudeLogin &&
          needsClaudeInstallHint(p.text);
        const missingKey = p.level === "error" && keyNamedIn(p.text);
        const isRichNotice =
          p.level !== "error" &&
          (p.text.includes("\n") || p.text.startsWith("**Plan**"));
        return (
          <div className="system-notice-wrap">
            {isRichNotice ? (
              <div className="system-pill level-plan">
                <MarkdownBody text={p.text} />
              </div>
            ) : (
              <div className={`system-pill level-${p.level}`}>{p.text}</div>
            )}
            {showAgyLogin && (
              <button className="btn-sm btn-secondary" onClick={onLaunchAgyTui}>
                <Terminal size={13} /> Open AGY Login
              </button>
            )}
            {showCodexLogin && (
              <button className="btn-sm btn-secondary" onClick={onLaunchCodexTui}>
                <Terminal size={13} /> Open Codex Login
              </button>
            )}
            {showClaudeLogin && (
              <button className="btn-sm btn-secondary" onClick={onLaunchClaudeTui}>
                <Terminal size={13} /> Open Claude Login
              </button>
            )}
            {showSetup && (
              <button className="btn-sm btn-primary" onClick={onOpenClaudeSettings}>
                Open Engines
              </button>
            )}
            {missingKey && (
              <button
                className="btn-sm btn-secondary"
                onClick={() => onOpenKeySettings(missingKey)}
              >
                <KeyRound size={13} /> Add API key
              </button>
            )}
          </div>
        );
      }
      case "files_changed":
        return (
          <FileChanges event={ev} change={p} latest={latestChange ?? ev} busy={!!isWorking} />
        );
      case "changed_outside":
        return <OutsideChanges folders={p.folders} onOpenFolder={onOpenFolder} />;
      default:
        return null;
    }
  };

  return (
    <div className="chat-pane">
      {/* Subtle inline recovery bars when an engine needs setup */}
      {session && agentProblem && (
        <div className="inline-recovery-bar">
          <span className="acp-error-text">{agentProblem}</span>
          <div className="acp-error-actions">
            {isAgy && needsAgyLoginHint(agentProblem) && (
              <button className="btn-sm btn-primary" onClick={onLaunchAgyTui}>
                <Terminal size={12} /> Login
              </button>
            )}
            {problemKey && (
              <button
                className="btn-sm btn-secondary"
                onClick={() => onOpenKeySettings(problemKey)}
              >
                <KeyRound size={12} /> API key
              </button>
            )}
            <button className="btn-sm btn-secondary" onClick={onOpenClaudeSettings}>
              Engines
            </button>
            <button className="btn-sm btn-secondary" onClick={engine.refresh}>
              <RefreshCw size={12} />
            </button>
          </div>
        </div>
      )}

      {session && isClaude && !nativeClaudeInstalled && (
        <div className="inline-recovery-bar">
          <span className="acp-error-text">Claude Code is not installed yet.</span>
          <button className="btn-sm btn-primary" onClick={onOpenClaudeSettings}>
            Open Engines
          </button>
        </div>
      )}

      {session && isOpenCode && !opencodeAvailable && (
        <div className="inline-recovery-bar">
          <span className="acp-error-text">OpenCode is not installed yet.</span>
          <button className="btn-sm btn-primary" onClick={onOpenClaudeSettings}>
            Open Engines
          </button>
        </div>
      )}

      {session && isAgy && !nativeAgyInstalled && (
        <div className="inline-recovery-bar">
          <span className="acp-error-text">AGY CLI is not installed yet.</span>
          <button className="btn-sm btn-primary" onClick={onOpenClaudeSettings}>
            Open Engines
          </button>
        </div>
      )}

      {session && isCodex && !nativeCodexInstalled && (
        <div className="inline-recovery-bar">
          <span className="acp-error-text">Codex CLI is not installed yet.</span>
          <button className="btn-sm btn-primary" onClick={onOpenClaudeSettings}>
            Open Engines
          </button>
        </div>
      )}

      {/* Main chat scroll stream */}
      <div className="chat-scroll" ref={scrollRef} onScroll={handleScroll}>
        <div className={`chat-stream ${showHomeCanvas ? "is-empty" : ""}`}>
          {showHomeCanvas ? (
            <div className="chat-welcome">
              <button
                type="button"
                className="workspace-pill"
                onClick={() => (projects.length > 0 ? setSheet({ kind: "project" }) : onNewProject())}
              >
                <FolderGit2 size={14} />
                <span className="truncate">{activeProject ? activeProject.name : "Open workspace"}</span>
                {projects.length > 0 && <ChevronDown size={13} className="muted-icon" />}
              </button>

              <h1>{session ? session.title : "What are we building?"}</h1>
              <p className="welcome-sub">
                {session
                  ? `${agentLabel(session.agent_kind)}${activeWorktreeBranch ? ` · ${activeWorktreeBranch}` : ""}`
                  : activeProject
                  ? `Choose an agent and start chatting directly in ${activeProject.name}.`
                  : "Open a project folder to begin working with native agents."}
              </p>

              {!session && (
                <>
                  <div className="quick-agent-row horizontal-scroll" role="tablist" aria-label="Select agent">
                    {homeQuickPills.map((item) => (
                      <button
                        key={item.kind}
                        type="button"
                        role="tab"
                        aria-selected={quickAgent === item.kind}
                        className={`quick-agent-pill ${quickAgent === item.kind ? "active" : ""}`}
                        onClick={() => onSelectQuickAgent(item.kind)}
                      >
                        <span className={`readiness-dot ${item.ready ? "ready" : ""}`} />
                        <span>{shortAgentName(item.kind)}</span>
                      </button>
                    ))}
                    <button
                      type="button"
                      className="quick-agent-pill"
                      onClick={() => setSheet({ kind: "quick_agent" })}
                      aria-label="Choose from all 12 engines"
                    >
                      <span>More</span>
                      <ChevronDown size={13} />
                    </button>
                  </div>
                  {!selectedQuickInfo.ready && (
                    <button
                      type="button"
                      className="inline-setup-link"
                      onClick={onOpenClaudeSettings}
                    >
                      {selectedQuickInfo.label} is not installed yet · Open Engines
                    </button>
                  )}
                </>
              )}

              <div className="starter-grid">
                <button
                  type="button"
                  className="starter-chip"
                  onClick={() => handleStarterPrompt("Explain the structure of this codebase and key entry points.")}
                >
                  <span className="starter-title">Explain this codebase</span>
                  <span className="starter-sub">Architecture & key files</span>
                </button>
                <button
                  type="button"
                  className="starter-chip"
                  onClick={() => handleStarterPrompt("Review the recent changes and highlight any risks or improvements.")}
                >
                  <span className="starter-title">Review recent changes</span>
                  <span className="starter-sub">Spot regressions early</span>
                </button>
                <button
                  type="button"
                  className="starter-chip"
                  onClick={() => handleStarterPrompt("Find likely bugs or edge cases and propose a minimal fix.")}
                >
                  <span className="starter-title">Find and fix bugs</span>
                  <span className="starter-sub">Inspect & patch issues</span>
                </button>
                <button
                  type="button"
                  className="starter-chip"
                  onClick={() => {
                    if (isClaude) onLaunchClaudeTui();
                    else if (isAgy) onLaunchAgyTui();
                    else if (isCodex) onLaunchCodexTui();
                    else onSwitchTerminal();
                  }}
                >
                  <span className="starter-title">Open Terminal</span>
                  <span className="starter-sub">Interactive shell or TUI</span>
                </button>
              </div>
            </div>
          ) : (
            <>
              {hasEarlier && (
                <button
                  type="button"
                  className="load-earlier"
                  onClick={loadEarlier}
                  disabled={loadingEarlier}
                >
                  {loadingEarlier ? "Loading earlier messages…" : "Show earlier messages"}
                </button>
              )}
              {groupedEntries.map((entry) => (
                <ErrorBoundary
                  key={entry.kind === "event" ? entry.event.id : entry.id}
                  name="message"
                  compact
                >
                  {renderEntry(entry)}
                </ErrorBoundary>
              ))}
            </>
          )}

          {isWorking && (
            <div className="streaming-block">
              {streamingThinking && (
                <div className="activity">
                  <button
                    type="button"
                    className="activity-line"
                    onClick={() => setShowThinking(!showThinking)}
                    aria-expanded={showThinking}
                  >
                    <span className="activity-title">Thinking…</span>
                    <ChevronDown size={14} className={showThinking ? undefined : "closed"} />
                  </button>
                  {showThinking && <pre className="thought-body">{streamingThinking}</pre>}
                </div>
              )}
              {streamingText ? (
                <div className="msg msg-assistant live">
                  <MarkdownBody text={streamingText} />
                  <span className="streaming-cursor" aria-hidden="true" />
                </div>
              ) : (
                !streamingThinking &&
                !toolRunning && (
                  <div className="streaming-pulse">
                    <span className="pulse-dot" />
                    <span>Working…</span>
                  </div>
                )
              )}
            </div>
          )}
        </div>
      </div>

      <div className="composer-wrap">
        {!isNearBottom && groupedEntries.length > 0 && (
          <button
            type="button"
            className="scroll-bottom-fab"
            onClick={scrollToBottom}
            aria-label="Jump to latest message"
          >
            <ArrowDown size={17} />
          </button>
        )}
        <div className="composer-card">
          {slashMatches.length > 0 && (
            <div className="composer-popover" role="listbox" aria-label="Slash commands">
              {slashMatches.map((item, idx) => (
                <button
                  key={item.cmd}
                  type="button"
                  className={`composer-popover-row ${idx === pickerIndex ? "active" : ""}`}
                  onClick={() => runSlashCommand(item)}
                >
                  <span className="mono popover-cmd">{item.cmd}</span>
                  <span className="popover-desc truncate">{item.desc}</span>
                </button>
              ))}
            </div>
          )}

          {mentionMatches.length > 0 && (
            <div className="composer-popover" role="listbox" aria-label="Mention file">
              {mentionMatches.map((file, idx) => (
                <button
                  key={file.path}
                  type="button"
                  className={`composer-popover-row ${idx === pickerIndex ? "active" : ""}`}
                  onClick={() => insertFileMention(file.path)}
                >
                  <FileCode2 size={13} className="muted-icon" />
                  <span className="mono truncate">{file.path}</span>
                </button>
              ))}
            </div>
          )}

          {session && contextSource && contextChoice !== "dismissed" && (
            <div className="context-offer">
              <ArrowRightLeft size={14} />
              <button
                type="button"
                className="context-offer-text"
                onClick={() => setSheet({ kind: "context" })}
                disabled={contextSources.length < 2}
                title="Choose another session"
              >
                <span>
                  {contextChoice === "added"
                    ? `Context from “${contextSource.title}” will be sent along`
                    : `Bring context from “${contextSource.title}”?`}
                </span>
                {contextSources.length > 1 && <ChevronDown size={13} />}
              </button>
              {contextChoice === "offered" && (
                <button
                  type="button"
                  className="btn-sm btn-secondary"
                  onClick={() => setContextChoice("added")}
                >
                  Add
                </button>
              )}
              <button
                type="button"
                className="icon-btn"
                onClick={() => setContextChoice(contextChoice === "added" ? "offered" : "dismissed")}
                aria-label={contextChoice === "added" ? "Remove context" : "Dismiss"}
              >
                <X size={14} />
              </button>
            </div>
          )}

          {beforeEdit && (
            <div className="context-offer">
              <Pencil size={14} />
              <span className="context-offer-text">Edited copy, sent as a new message</span>
              <button type="button" className="icon-btn" onClick={cancelEdit} aria-label="Cancel edit">
                <X size={14} />
              </button>
            </div>
          )}

          {(attachments.length > 0 || uploadingImage) && (
            <div className="attachment-strip horizontal-scroll">
              {attachments.map((path) => (
                <div key={path} className="attachment-chip">
                  <img src={attachmentUrl(path)} alt="Attached" className="attachment-thumb" />
                  <button
                    type="button"
                    className="attachment-remove"
                    onClick={() => setAttachments((prev) => prev.filter((p) => p !== path))}
                    aria-label="Remove attachment"
                  >
                    <X size={11} />
                  </button>
                </div>
              ))}
              {uploadingImage && (
                <div className="attachment-chip is-loading">
                  <Loader2 size={16} className="spin" />
                </div>
              )}
            </div>
          )}

          <input
            ref={fileInputRef}
            type="file"
            accept="image/*"
            multiple
            className="hidden"
            onChange={(e) => {
              if (e.target.files) void handleUploadFiles(e.target.files);
            }}
          />

          <textarea
            ref={textareaRef}
            className="composer-input"
            placeholder={
              isWorking
                ? "Send a message to interrupt…"
                : !session
                ? `Message ${shortAgentName(quickAgent)}… (@ file, / cmd)`
                : "Reply… (@ file, / cmd)"
            }
            rows={1}
            value={composerDraft}
            onChange={(e) => {
              setPickerDismissed(false);
              onComposerDraftChange(e.target.value);
            }}
            onPaste={(e) => {
              const items = e.clipboardData?.files;
              if (items && items.length > 0) {
                const hasImg = Array.from(items).some((f) => f.type.startsWith("image/"));
                if (hasImg) {
                  e.preventDefault();
                  void handleUploadFiles(items);
                }
              }
            }}
            onKeyDown={(e) => {
              if (slashMatches.length > 0) {
                if (e.key === "ArrowDown") {
                  e.preventDefault();
                  setPickerIndex((i) => Math.min(i + 1, slashMatches.length - 1));
                  return;
                }
                if (e.key === "ArrowUp") {
                  e.preventDefault();
                  setPickerIndex((i) => Math.max(i - 1, 0));
                  return;
                }
                if (e.key === "Escape") {
                  e.preventDefault();
                  setPickerDismissed(true);
                  return;
                }
                if ((e.key === "Enter" && !e.shiftKey) || e.key === "Tab") {
                  e.preventDefault();
                  runSlashCommand(slashMatches[pickerIndex] || slashMatches[0]);
                  return;
                }
              }
              if (mentionMatches.length > 0) {
                if (e.key === "ArrowDown") {
                  e.preventDefault();
                  setPickerIndex((i) => Math.min(i + 1, mentionMatches.length - 1));
                  return;
                }
                if (e.key === "ArrowUp") {
                  e.preventDefault();
                  setPickerIndex((i) => Math.max(i - 1, 0));
                  return;
                }
                if (e.key === "Escape") {
                  e.preventDefault();
                  setPickerDismissed(true);
                  return;
                }
                if ((e.key === "Enter" && !e.shiftKey) || e.key === "Tab") {
                  e.preventDefault();
                  insertFileMention((mentionMatches[pickerIndex] || mentionMatches[0]).path);
                  return;
                }
              }
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                void submitText(composerDraft);
              }
            }}
          />

          <div className="composer-bar">
            <div className="composer-left">
              <button
                ref={actionsRef}
                type="button"
                className="composer-icon-btn"
                onClick={() => setSheet({ kind: "actions" })}
                title="Attach and more"
                aria-label="Attach and more"
              >
                <Plus size={20} />
              </button>

              <div className="composer-pills horizontal-scroll">
                {session?.agent_kind !== "pty_terminal" && (
                  <>
                    <ModelPicker
                      options={engine.options}
                      loading={engine.loading}
                      engineName={shortAgentName(session?.agent_kind ?? quickAgent)}
                      engines={
                        session
                          ? undefined
                          : {
                              items: quickAgentItems,
                              current: quickAgent,
                              onSelect: onSelectQuickAgent,
                            }
                      }
                      allowCustomModel={!isAcpAgentKind(session?.agent_kind ?? quickAgent)}
                      open={sheet?.kind === "model"}
                      onOpenChange={(open) => setSheet(open ? { kind: "model" } : null)}
                      onChoose={engine.choose}
                      onRefresh={engine.refresh}
                    />
                    <ModePicker
                      options={engine.options}
                      open={sheet?.kind === "mode"}
                      onOpenChange={(open) => setSheet(open ? { kind: "mode" } : null)}
                      onChoose={engine.choose}
                    />
                  </>
                )}
              </div>
            </div>

            <div className="composer-right">
              {voiceSupported && (
                <button
                  type="button"
                  className={`composer-icon-btn ${voiceListening ? "active" : ""}`}
                  onClick={handleStartVoice}
                  title="Voice dictation"
                  aria-label="Voice dictation"
                >
                  <Mic size={18} />
                </button>
              )}
              {isWorking && (
                <button
                  type="button"
                  className="btn-stop-circle"
                  onClick={onCancelTurn}
                  aria-label="Stop response"
                >
                  <Square size={13} fill="currentColor" />
                </button>
              )}
              {(!isWorking || canSend) && (
                <button
                  type="button"
                  className="btn-send-circle"
                  onClick={() => void submitText(composerDraft)}
                  disabled={!canSend}
                  aria-label={isWorking ? "Stop and send message" : "Send message"}
                >
                  {startingQuick ? <Loader2 size={16} className="spin" /> : <ArrowUp size={18} />}
                </button>
              )}
            </div>
          </div>
        </div>
      </div>

      {/* Bottom Sheets */}
      <BottomSheet
        open={sheet?.kind === "context"}
        title="Bring context from"
        onClose={() => setSheet(null)}
      >
        {contextSources.map((s) => (
          <SheetOptionRow
            key={s.id}
            label={s.title}
            description={agentLabel(s.agent_kind)}
            badge={s.status === "error" ? "Last turn failed" : undefined}
            badgeTone="muted"
            selected={s.id === contextSource?.id}
            onClick={() => {
              setPickedContextId(s.id);
              setContextChoice("added");
              setSheet(null);
            }}
          />
        ))}
      </BottomSheet>

      <Popover
        open={sheet?.kind === "actions"}
        title="Attach and more"
        anchor={actionsRef}
        width={340}
        onClose={() => setSheet(null)}
      >
        <SheetOptionRow
          icon={<ImagePlus size={18} />}
          label="Attach image or screenshot"
          description="Send visual context to the agent"
          onClick={() => {
            setSheet(null);
            fileInputRef.current?.click();
          }}
        />
        {onOpenPreview && (
          <SheetOptionRow
            icon={<Globe size={18} />}
            label="Live Preview"
            description="Open local server preview & Design Mode"
            onClick={() => {
              setSheet(null);
              onOpenPreview();
            }}
          />
        )}
        <SheetOptionRow
          icon={<Terminal size={18} />}
          label="Open Terminal TUI"
          description="Interactive shell or native CLI interface"
          onClick={() => {
            setSheet(null);
            if (isClaude) onLaunchClaudeTui();
            else if (isAgy) onLaunchAgyTui();
            else if (isCodex) onLaunchCodexTui();
            else onSwitchTerminal();
          }}
        />
        {session && (
          <>
            <SheetOptionRow
              icon={<ArrowRightLeft size={18} />}
              label="Handoff to another agent"
              description="Transfer context, decisions, and diff"
              onClick={() => {
                setSheet(null);
                onOpenHandoff();
              }}
            />
            <SheetOptionRow
              icon={<GitFork size={18} />}
              label="Spawn worker"
              description="Run a linked child session in parallel"
              onClick={() => {
                setSheet(null);
                onOpenSpawn();
              }}
            />
          </>
        )}
        <SheetOptionRow
          icon={<FolderGit2 size={18} />}
          label="Changes & Files"
          description="Inspect git diff, files, and board notes"
          onClick={() => {
            setSheet(null);
            onOpenInspector();
          }}
        />
        <SheetOptionRow
          icon={<Plus size={18} />}
          label="New session options"
          description="Pick custom worktree, runtime, or command"
          onClick={() => {
            setSheet(null);
            onOpenAdvancedNewSession();
          }}
        />
        <SheetOptionRow
          icon={<SlidersHorizontal size={18} />}
          label="Engines & Settings"
          description="Manage CLI agents, API keys, and theme"
          onClick={() => {
            setSheet(null);
            onOpenClaudeSettings();
          }}
        />
      </Popover>

      <BottomSheet
        open={sheet?.kind === "project"}
        title="Workspace"
        subtitle="Switch active project folder"
        onClose={() => setSheet(null)}
      >
        {projects.map((p) => (
          <SheetOptionRow
            key={p.id}
            icon={<FolderGit2 size={18} />}
            label={p.name}
            description={p.root_path}
            selected={p.id === activeProject?.id}
            onClick={() => {
              onSelectProject(p.id);
              setSheet(null);
            }}
          />
        ))}
        <SheetOptionRow
          icon={<Plus size={18} />}
          label="Open another project"
          description="Add or create a local workspace"
          onClick={() => {
            setSheet(null);
            onNewProject();
          }}
        />
      </BottomSheet>

      <BottomSheet
        open={sheet?.kind === "quick_agent"}
        title="Choose Agent"
        subtitle="Your first message starts a session immediately"
        onClose={() => setSheet(null)}
      >
        {quickAgentItems.map((item) => (
          <SheetOptionRow
            key={item.kind}
            label={item.label}
            description={item.desc}
            badge={item.ready ? "Ready" : "Setup"}
            badgeTone={item.ready ? "ok" : "muted"}
            selected={quickAgent === item.kind}
            onClick={() => {
              onSelectQuickAgent(item.kind);
              setSheet(null);
            }}
          />
        ))}
        <SheetOptionRow
          icon={<SlidersHorizontal size={17} />}
          label="Manage engines"
          description="Install or update all 12 native CLIs"
          onClick={() => {
            setSheet(null);
            onOpenClaudeSettings();
          }}
        />
      </BottomSheet>
    </div>
  );
};
