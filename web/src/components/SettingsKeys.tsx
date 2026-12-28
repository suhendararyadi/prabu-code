import React, { useState } from "react";
import { AgentKind, api, deleteHostSecret, NativeEngineStatus, saveHostSecret } from "../api/client";
import { engineSpecForKind, isEngineReady, shortAgentName } from "../api/engines";
import { KEY_SPECS, KeySpec, KeyStatus, KeyStatuses } from "../api/keys";
import { AgentMark } from "./AgentMark";
import { SettingsItem } from "./SettingsItem";

interface SettingsKeysProps {
  keys: KeyStatuses;
  engines: NativeEngineStatus[];
  openKey: string | null;
  busy: boolean;
  onOpenKey: (key: string | null) => void;
  onKeysChange: (keys: KeyStatuses) => void;
  onShowEngine: (id: string) => void;
  onStartChat: (kind: AgentKind, provider?: string) => void;
}

const names = (kinds: string[]) => kinds.map((k) => shortAgentName(k as AgentKind)).join(", ");

const USE_NOTES: Partial<Record<AgentKind, string>> = {
  claude_bridge: "Only when it is not signed in to an account",
  codex_cli: "Only when it is not signed in to an account",
  open_code_acp: "Choose one of its models in the chat",
  direct_llm: "Built into Prabu Code, nothing to install",
};

export const SettingsKeys: React.FC<SettingsKeysProps> = ({
  keys,
  engines,
  openKey,
  onOpenKey,
  ...rest
}) => {
  const saved = KEY_SPECS.filter((spec) => keys[spec.key]?.configured).length;
  return (
    <div className="settings-stack">
      <p className="modal-desc">
        A key pays for the model. The engine you choose for a chat does the work, and each engine
        accepts only some keys. Keys are encrypted on this device.
      </p>
      <div className="section-split-head">
        <span>API keys</span>
        <span>{saved ? `${saved} saved` : "None saved"}</span>
      </div>
      <div className="settings-group">
        {KEY_SPECS.map((spec) => {
          const status = keys[spec.key];
          const usedBy = status?.used_by ?? [];
          return (
            <SettingsItem
              key={spec.key}
              title={spec.label}
              detail={usedBy.length ? `Works with ${names(usedBy)}` : spec.key}
              status={
                <span className={status?.configured ? "key-hint" : "set-row-off"}>
                  {status?.configured ? status.hint : "Not set"}
                </span>
              }
              open={openKey === spec.key}
              onToggle={() => onOpenKey(openKey === spec.key ? null : spec.key)}
            >
              <KeyDetails spec={spec} status={status} engines={engines} {...rest} />
            </SettingsItem>
          );
        })}
      </div>
    </div>
  );
};

type KeyDetailsProps = Omit<SettingsKeysProps, "keys" | "openKey" | "onOpenKey"> & {
  spec: KeySpec;
  status?: KeyStatus;
};

const KeyDetails: React.FC<KeyDetailsProps> = ({
  spec,
  status,
  engines,
  busy,
  onKeysChange,
  onShowEngine,
  onStartChat,
}) => {
  const [draft, setDraft] = useState("");
  const [saving, setSaving] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const configured = !!status?.configured;
  const alsoSentTo = status?.also_sent_to ?? [];

  const update = async (value: string) => {
    setSaving(true);
    setError("");
    setMessage("");
    try {
      const onDevice = value ? saveHostSecret(spec.key, value) : deleteHostSecret(spec.key);
      onKeysChange(await api.updateSecrets({ [spec.key]: value }));
      setDraft("");
      setConfirmRemove(false);
      if (!value) setMessage("Removed.");
      else if (onDevice) setMessage("Saved. Open chats use it from the next message.");
      else setMessage("Saved until the app restarts.");
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : "Could not save this");
    } finally {
      setSaving(false);
    }
  };

  return (
    <>
      <form
        className="secret-input-row"
        onSubmit={(e) => {
          e.preventDefault();
          if (draft.trim()) void update(draft.trim());
        }}
      >
        <input
          type={spec.example ? "text" : "password"}
          aria-label={spec.key}
          placeholder={spec.example ?? (configured ? "Paste a new key to replace it" : "Paste the key")}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
        />
        <button type="submit" className="btn-sm btn-primary" disabled={saving || !draft.trim()}>
          {configured ? "Replace" : "Save"}
        </button>
      </form>
      {message && <div className="set-message">{message}</div>}
      {error && <div className="error-banner">{error}</div>}

      {!!status?.used_by?.length && (
        <div className="key-engines">
          <div className="set-label">Works with</div>
          {(status.used_by as AgentKind[]).map((kind) => {
            const engine = engineSpecForKind(kind);
            const ready = isEngineReady(kind, null, engines);
            return (
              <div key={kind} className="key-engine">
                <AgentMark kind={kind} />
                <span className="set-row-text">
                  <span className="key-engine-name">{engine?.label ?? shortAgentName(kind)}</span>
                  {USE_NOTES[kind] && <span className="key-engine-note">{USE_NOTES[kind]}</span>}
                </span>
                {!ready && engine ? (
                  <button
                    type="button"
                    className="btn-sm btn-secondary"
                    onClick={() => onShowEngine(engine.id)}
                  >
                    Set up
                  </button>
                ) : configured ? (
                  <button
                    type="button"
                    className="btn-sm btn-secondary"
                    disabled={busy}
                    onClick={() =>
                      onStartChat(kind, kind === "direct_llm" ? spec.directProvider : undefined)
                    }
                  >
                    New chat
                  </button>
                ) : (
                  <span className="set-row-off">Ready</span>
                )}
              </div>
            );
          })}
        </div>
      )}
      {alsoSentTo.length > 0 && (
        <p className="engine-note">
          Also passed to {names(alsoSentTo)} and your own terminals. Those engines may need their own
          setup before they use it.
        </p>
      )}

      {configured && (
        <button
          type="button"
          className="text-btn danger"
          disabled={saving}
          onClick={() => (confirmRemove ? void update("") : setConfirmRemove(true))}
        >
          {confirmRemove ? "Tap again to remove it from this device" : "Remove"}
        </button>
      )}
    </>
  );
};
