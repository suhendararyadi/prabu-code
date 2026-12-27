import React, { useState } from "react";
import { ChevronDown, ChevronRight, X } from "lucide-react";
import { AgentKind, BridgeConfig, Worktree } from "../api/client";

interface NewSessionModalProps {
  projectId: string;
  worktrees: Worktree[];
  bridges: BridgeConfig[];
  nativeClaudeInstalled: boolean;
  nativeAgyInstalled: boolean;
  nativeCodexInstalled: boolean;
  opencodeAvailable: boolean;
  onClose: () => void;
  onCreate: (payload: {
    project_id: string;
    worktree_id: string;
    title: string;
    agent_kind: AgentKind;
    provider: string;
    model: string;
    command?: string;
    auto_approve: boolean;
  }) => Promise<void>;
}

function defaultTitleFor(kind: AgentKind): string {
  switch (kind) {
    case "claude_bridge":
      return "Claude Code";
    case "agy_cli":
      return "AGY CLI";
    case "codex_cli":
      return "Codex CLI";
    case "open_code_acp":
      return "OpenCode";
    case "generic_acp":
      return "ACP Session";
    case "pty_terminal":
      return "Terminal";
    case "direct_llm":
      return "Direct API";
  }
}

function defaultsFor(kind: AgentKind): { provider: string; command: string } {
  switch (kind) {
    case "claude_bridge":
      return { provider: "claude-bridge", command: "native_glibc" };
    case "open_code_acp":
      return { provider: "opencode", command: "opencode acp" };
    case "agy_cli":
      return { provider: "agy", command: "agy acp" };
    case "codex_cli":
      return { provider: "codex", command: "codex" };
    case "direct_llm":
      return { provider: "anthropic", command: "" };
    case "generic_acp":
      return { provider: "acp", command: "" };
    case "pty_terminal":
      return { provider: "shell", command: "" };
  }
}

export const NewSessionModal: React.FC<NewSessionModalProps> = ({
  projectId,
  worktrees,
  bridges,
  nativeClaudeInstalled,
  nativeAgyInstalled,
  nativeCodexInstalled,
  opencodeAvailable,
  onClose,
  onCreate,
}) => {
  const initialKind: AgentKind = nativeClaudeInstalled
    ? "claude_bridge"
    : opencodeAvailable
    ? "open_code_acp"
    : nativeAgyInstalled
    ? "agy_cli"
    : nativeCodexInstalled
    ? "codex_cli"
    : "direct_llm";

  const initialDefs = defaultsFor(initialKind);

  const [title, setTitle] = useState(defaultTitleFor(initialKind));
  const [titleEdited, setTitleEdited] = useState(false);
  const [agentKind, setAgentKind] = useState<AgentKind>(initialKind);
  const [provider, setProvider] = useState(initialDefs.provider);
  const [model, setModel] = useState("");
  const [command, setCommand] = useState(initialDefs.command);
  const [worktreeId, setWorktreeId] = useState(worktrees[0]?.id || "");
  const [autoApprove, setAutoApprove] = useState(false);
  const [showAdvanced, setShowAdvanced] = useState(initialKind === "direct_llm");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const [customBridge, setCustomBridge] = useState(false);

  const agentCards: Array<{ kind: AgentKind; label: string; meta: string; ready: boolean }> = [
    { kind: "claude_bridge", label: "Claude Code", meta: "Native glibc", ready: nativeClaudeInstalled },
    { kind: "open_code_acp", label: "OpenCode", meta: "ACP v1 & TUI", ready: opencodeAvailable },
    { kind: "agy_cli", label: "AGY CLI", meta: "Antigravity ACP", ready: nativeAgyInstalled },
    { kind: "codex_cli", label: "Codex CLI", meta: "OpenAI static", ready: nativeCodexInstalled },
    { kind: "direct_llm", label: "Direct API", meta: "BYO key / Ollama", ready: true },
    { kind: "pty_terminal", label: "Terminal", meta: "Shell session", ready: true },
  ];

  const selectAgent = (k: AgentKind) => {
    const defs = defaultsFor(k);
    setAgentKind(k);
    setCustomBridge(false);
    setProvider(defs.provider);
    setCommand(defs.command);
    if (!titleEdited) setTitle(defaultTitleFor(k));
    if (k === "direct_llm" || k === "pty_terminal" || k === "generic_acp") {
      setShowAdvanced(true);
    }
  };

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setErr("");
    try {
      await onCreate({
        project_id: projectId,
        worktree_id: worktreeId || worktrees[0]?.id || "",
        title: title.trim() || defaultTitleFor(agentKind),
        agent_kind: agentKind,
        provider: provider.trim(),
        model: model.trim(),
        command: command.trim() || undefined,
        auto_approve: autoApprove,
      });
      onClose();
    } catch (e: unknown) {
      setErr(e instanceof Error ? e.message : "Failed to create session");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="modal-backdrop sheet-responsive" onClick={onClose}>
      <div className="modal" onClick={(e) => e.stopPropagation()}>
        <div className="sheet-handle-wrap" aria-hidden="true">
          <div className="sheet-handle" />
        </div>
        <div className="modal-head">
          <div className="modal-title">
            <span>New Session</span>
          </div>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close">
            <X size={18} />
          </button>
        </div>

        <form className="modal-body" onSubmit={submit}>
          {err && <div className="error-banner">{err}</div>}

          <div className="agent-card-grid">
            {agentCards.map((c) => (
              <button
                key={c.kind}
                type="button"
                className={`agent-pick-card ${agentKind === c.kind ? "active" : ""}`}
                onClick={() => selectAgent(c.kind)}
              >
                <div className="agent-pick-top">
                  <span className="agent-pick-title">{c.label}</span>
                  <span className={`readiness-dot ${c.ready ? "ready" : ""}`} />
                </div>
                <span className="agent-pick-meta">{c.meta}</span>
              </button>
            ))}
          </div>

          <label className="field">
            <span>Chat Title</span>
            <input
              value={title}
              onChange={(e) => {
                setTitleEdited(true);
                setTitle(e.target.value);
              }}
              placeholder="Give this chat a name"
              required
            />
          </label>

          <button
            type="button"
            className="advanced-toggle"
            onClick={() => setShowAdvanced((v) => !v)}
          >
            {showAdvanced ? <ChevronDown size={15} /> : <ChevronRight size={15} />}
            <span>Advanced options</span>
          </button>

          {showAdvanced && (
            <div className="advanced-section">
              <div className="field-row">
                <label className="field">
                  <span>Worktree</span>
                  <select value={worktreeId} onChange={(e) => setWorktreeId(e.target.value)}>
                    {worktrees.map((w) => (
                      <option key={w.id} value={w.id}>
                        {w.name} ({w.branch})
                      </option>
                    ))}
                  </select>
                </label>

                <label className="field">
                  <span>Engine Mode</span>
                  <select
                    value={agentKind}
                    onChange={(e) => selectAgent(e.target.value as AgentKind)}
                  >
                    <option value="claude_bridge">Claude Code</option>
                    <option value="open_code_acp">OpenCode ACP</option>
                    <option value="agy_cli">AGY CLI</option>
                    <option value="codex_cli">Codex CLI</option>
                    <option value="direct_llm">Direct LLM</option>
                    <option value="generic_acp">Generic ACP</option>
                    <option value="pty_terminal">Terminal</option>
                  </select>
                </label>
              </div>

              {agentKind === "direct_llm" && (
                <div className="field-row">
                  <label className="field">
                    <span>Provider</span>
                    <select value={provider} onChange={(e) => setProvider(e.target.value)}>
                      <option value="anthropic">Anthropic</option>
                      <option value="gemini">Google Gemini</option>
                      <option value="openai">OpenAI</option>
                      <option value="openrouter">OpenRouter</option>
                      <option value="ollama">Ollama (Local)</option>
                      <option value="mock">Mock</option>
                    </select>
                  </label>
                  <label className="field">
                    <span>Model (optional)</span>
                    <input
                      value={model}
                      onChange={(e) => setModel(e.target.value)}
                      placeholder="Default model"
                    />
                  </label>
                </div>
              )}

              {agentKind === "codex_cli" && (
                <label className="field">
                  <span>Model (optional)</span>
                  <input
                    className="mono"
                    value={model}
                    onChange={(e) => setModel(e.target.value)}
                    placeholder="Default model"
                  />
                </label>
              )}

              {(agentKind === "open_code_acp" ||
                agentKind === "agy_cli" ||
                agentKind === "generic_acp" ||
                agentKind === "pty_terminal") && (
                <label className="field">
                  <span>Command</span>
                  <input
                    className="mono"
                    value={command}
                    onChange={(e) => setCommand(e.target.value)}
                    placeholder={
                      agentKind === "open_code_acp"
                        ? "opencode acp"
                        : agentKind === "agy_cli"
                        ? "agy acp"
                        : "sh"
                    }
                  />
                </label>
              )}

              {agentKind === "claude_bridge" && (
                <>
                  <label className="field">
                    <span>Runtime</span>
                    <select
                      value={customBridge ? "__custom__" : command || "native_glibc"}
                      onChange={(e) => {
                        const v = e.target.value;
                        if (v === "__custom__") {
                          setCustomBridge(true);
                          if (command === "native_glibc") setCommand("");
                        } else {
                          setCustomBridge(false);
                          setCommand(v);
                        }
                      }}
                    >
                      <option value="native_glibc">Native glibc (Android)</option>
                      {bridges.map((b) => (
                        <option key={b.id} value={b.id}>
                          {b.kind === "native_glibc_claude"
                            ? `${b.name} (Native glibc)`
                            : b.kind === "ssh_host"
                            ? `${b.name} (${b.host}:${b.port})`
                            : b.name}
                        </option>
                      ))}
                      <option value="__custom__">Custom command…</option>
                    </select>
                  </label>
                  {customBridge && (
                    <label className="field">
                      <span>Custom Command</span>
                      <input
                        className="mono"
                        value={command}
                        onChange={(e) => setCommand(e.target.value)}
                        placeholder="ssh -t user@host claude"
                      />
                    </label>
                  )}
                </>
              )}

              <label className="check-label">
                <input
                  type="checkbox"
                  checked={autoApprove}
                  onChange={(e) => setAutoApprove(e.target.checked)}
                />
                <span>Auto-approve tool calls</span>
              </label>
            </div>
          )}

          <div className="modal-footer">
            <button type="button" className="btn-secondary" onClick={onClose}>
              Cancel
            </button>
            <button type="submit" className="btn-primary" disabled={busy}>
              {busy ? "Starting…" : "Start Session"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};
