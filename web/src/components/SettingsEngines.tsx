import React from "react";
import { Download, KeyRound, RefreshCw, TerminalSquare } from "lucide-react";
import { AgentKind, NativeEngineStatus } from "../api/client";
import { KEY_SPECS, KeyStatuses } from "../api/keys";
import { AgentMark } from "./AgentMark";
import { SettingsItem } from "./SettingsItem";
import { PkgJob } from "./ToolsPanel";

interface SettingsEnginesProps {
  engines: NativeEngineStatus[];
  keys: KeyStatuses;
  openEngine: string | null;
  busy: boolean;
  job: PkgJob | null;
  logs: string[];
  onOpenEngine: (id: string | null) => void;
  onRefresh: () => void;
  onInstall: (engine: NativeEngineStatus) => void;
  onStartChat: (kind: AgentKind) => void;
  onOpenTerminal: (kind: AgentKind) => void;
  onShowKey: (key: string) => void;
}

export const SettingsEngines: React.FC<SettingsEnginesProps> = (props) => {
  const { engines, onRefresh } = props;
  const installed = engines.filter((e) => e.installed);
  const available = engines.filter((e) => !e.installed);
  return (
    <>
      <div className="section-split-head">
        <span>Installed ({installed.length})</span>
        <button type="button" className="text-btn" onClick={onRefresh}>
          <RefreshCw size={13} /> Refresh
        </button>
      </div>
      <div className="settings-group">
        {installed.map((engine) => (
          <EngineItem key={engine.id} engine={engine} {...props} />
        ))}
        {!installed.length && <div className="muted-empty">No engine is installed yet.</div>}
      </div>
      {available.length > 0 && (
        <>
          <div className="section-split-head">
            <span>Available ({available.length})</span>
          </div>
          <div className="settings-group">
            {available.map((engine) => (
              <EngineItem key={engine.id} engine={engine} {...props} />
            ))}
          </div>
        </>
      )}
    </>
  );
};

const EngineItem: React.FC<SettingsEnginesProps & { engine: NativeEngineStatus }> = ({
  engine,
  keys,
  openEngine,
  busy,
  job,
  logs,
  onOpenEngine,
  onInstall,
  onStartChat,
  onOpenTerminal,
  onShowKey,
}) => {
  const ownJob = job?.label === engine.name ? job : null;
  const installing = !!job?.running;
  const usableKeys = KEY_SPECS.filter((s) => keys[s.key]?.used_by?.includes(engine.agent_kind));
  const version = engine.version ? `v${engine.version}` : "Installed";
  return (
    <SettingsItem
      mark={<AgentMark kind={engine.agent_kind} />}
      title={engine.name}
      detail={ownJob?.running ? ownJob.line : engine.installed ? version : engine.tagline}
      open={openEngine === engine.id}
      onToggle={() => onOpenEngine(openEngine === engine.id ? null : engine.id)}
      action={
        engine.installed ? (
          <button
            type="button"
            className="btn-sm btn-secondary"
            disabled={busy}
            onClick={() => onStartChat(engine.agent_kind)}
          >
            New chat
          </button>
        ) : (
          <button
            type="button"
            className="btn-sm btn-primary"
            disabled={installing}
            onClick={() => onInstall(engine)}
          >
            {ownJob?.running ? "Installing…" : "Install"}
          </button>
        )
      }
    >
      <p className="modal-desc">{engine.tagline}</p>
      {ownJob && !ownJob.running && (
        <div className={ownJob.error ? "error-banner" : "set-message"}>
          {ownJob.error ?? ownJob.line}
        </div>
      )}
      {ownJob && logs.length > 0 && <pre className="pkg-log-box">{logs.join("\n")}</pre>}

      {usableKeys.length > 0 && (
        <div className="key-engines">
          <div className="set-label">API keys it can use</div>
          <div className="key-chips">
            {usableKeys.map((spec) => {
              const saved = keys[spec.key].configured;
              return (
                <button
                  key={spec.key}
                  type="button"
                  className={`status-pill ${saved ? "ok" : ""}`}
                  onClick={() => onShowKey(spec.key)}
                >
                  <KeyRound size={11} /> {spec.label}
                  {saved ? " · saved" : ""}
                </button>
              );
            })}
          </div>
        </div>
      )}
      <p className="engine-note">{engine.auth_hint}</p>

      {engine.installed && (
        <div className="engine-actions">
          <button
            type="button"
            className="btn-sm btn-secondary"
            disabled={busy}
            onClick={() => onOpenTerminal(engine.agent_kind)}
          >
            <TerminalSquare size={12} /> Open in Terminal
          </button>
          <button
            type="button"
            className="btn-sm btn-secondary"
            disabled={installing}
            onClick={() => onInstall(engine)}
          >
            <Download size={12} /> {ownJob?.running ? "Updating…" : "Update"}
          </button>
        </div>
      )}
      <div className="engine-facts mono">
        {[engine.protocol, engine.prereq_label, engine.sha256 && `sha ${engine.sha256.slice(0, 16)}…`]
          .filter(Boolean)
          .join(" · ")}
      </div>
    </SettingsItem>
  );
};
