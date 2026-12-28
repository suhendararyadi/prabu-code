import React, { useEffect, useRef, useState } from "react";
import {
  Cpu,
  Download,
  KeyRound,
  Package,
  RefreshCw,
  SlidersHorizontal,
  Trash2,
  X,
} from "lucide-react";
import {
  AgentKind,
  api,
  BridgeConfig,
  DaemonInfo,
  InstalledPkg,
  installHostApk,
  NativeEngineStatus,
  OtaCheckResult,
  OtaProgressEvent,
  OtaStatus,
  PkgPreset,
  PkgRecord,
  reloadHostWebApp,
  ThemePreference,
} from "../api/client";
import { KeyStatuses } from "../api/keys";
import { EngineJob, SettingsEngines } from "./SettingsEngines";
import { SettingsKeys } from "./SettingsKeys";

export type SettingsTab = "engines" | "keys" | "packages" | "system";

interface SettingsModalProps {
  initialTab?: SettingsTab;
  /** Opens this key in the API keys tab. */
  initialKey?: string | null;
  themePref: ThemePreference;
  onChangeThemePref: (pref: ThemePreference) => void;
  pkgDoneTick: number;
  onClose: () => void;
  pkgLogs: string[];
  onClearPkgLogs: () => void;
  onBridgesChanged: (list: BridgeConfig[]) => void;
  onStartEngineSession: (kind: AgentKind, provider?: string) => Promise<void>;
  onOpenEngineTerminal: (kind: AgentKind) => Promise<void>;
  otaStatus: OtaStatus | null;
  otaCheck: OtaCheckResult | null;
  otaProgress: OtaProgressEvent | null;
  onOtaStatusChange: (s: OtaStatus) => void;
  onOtaCheckChange: (c: OtaCheckResult | null) => void;
  onOtaNotify: (msg: string) => void;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  initialTab = "engines",
  initialKey = null,
  themePref,
  onChangeThemePref,
  pkgDoneTick,
  onClose,
  pkgLogs,
  onClearPkgLogs,
  onBridgesChanged,
  onStartEngineSession,
  onOpenEngineTerminal,
  otaStatus,
  otaCheck,
  otaProgress,
  onOtaStatusChange,
  onOtaCheckChange,
  onOtaNotify,
}) => {
  const [tab, setTab] = useState<SettingsTab>(initialTab);
  const [info, setInfo] = useState<DaemonInfo | null>(null);
  const [enginesList, setEnginesList] = useState<NativeEngineStatus[]>([]);
  const [keys, setKeys] = useState<KeyStatuses>({});
  const [openEngine, setOpenEngine] = useState<string | null>(null);
  const [openKey, setOpenKey] = useState<string | null>(initialKey);
  const [engineJob, setEngineJob] = useState<EngineJob | null>(null);
  /** Claude Code, while the packages it needs are being installed first. */
  const claudeNext = useRef<NativeEngineStatus | null>(null);
  const [busy, setBusy] = useState(false);

  const [presets, setPresets] = useState<PkgPreset[]>([]);
  const [installed, setInstalled] = useState<InstalledPkg[]>([]);
  const [searchQ, setSearchQ] = useState("");
  const [searchResults, setSearchResults] = useState<PkgRecord[]>([]);
  const [pkgMsg, setPkgMsg] = useState("");

  const [bridges, setBridges] = useState<BridgeConfig[]>([]);
  const [showSshForm, setShowSshForm] = useState(false);
  const [bridgeName, setBridgeName] = useState("Dev Server SSH");
  const [bridgeKind, setBridgeKind] = useState<BridgeConfig["kind"]>("ssh_host");
  const [bridgeHost, setBridgeHost] = useState("");
  const [bridgePort, setBridgePort] = useState(22);
  const [bridgeUser, setBridgeUser] = useState("");
  const [bridgeWorkdir, setBridgeWorkdir] = useState("~");
  const [bridgeCmd, setBridgeCmd] = useState("claude");
  const [bridgeErr, setBridgeErr] = useState("");

  const [maxWorkers, setMaxWorkers] = useState(3);
  const [permissionProfile, setPermissionProfile] = useState<"ask" | "workspace" | "full_auto">("workspace");
  const [sysMsg, setSysMsg] = useState("");
  const [sysErr, setSysErr] = useState("");

  const [otaFeedDraft, setOtaFeedDraft] = useState(otaStatus?.feed_url || "");
  const [otaAutoCheck, setOtaAutoCheck] = useState(otaStatus?.auto_check ?? true);
  const [otaBusy, setOtaBusy] = useState(false);
  const [otaMsg, setOtaMsg] = useState("");
  const [otaErr, setOtaErr] = useState("");

  useEffect(() => {
    if (otaStatus) {
      setOtaFeedDraft(otaStatus.feed_url || "");
      setOtaAutoCheck(otaStatus.auto_check);
    }
  }, [otaStatus]);

  const handleSaveOtaConfig = async () => {
    setOtaBusy(true);
    setOtaErr("");
    setOtaMsg("");
    try {
      const updated = await api.otaUpdateConfig({
        feed_url: otaFeedDraft.trim(),
        auto_check: otaAutoCheck,
      });
      onOtaStatusChange(updated);
      onOtaCheckChange(updated.last_check);
      setOtaMsg(updated.feed_url ? "Update feed saved." : "Update feed cleared.");
    } catch (e: unknown) {
      setOtaErr(e instanceof Error ? e.message : "Failed saving update feed");
    } finally {
      setOtaBusy(false);
    }
  };

  const handleToggleOtaAutoCheck = async (next: boolean) => {
    try {
      const updated = await api.otaUpdateConfig({ auto_check: next });
      onOtaStatusChange(updated);
    } catch (e: unknown) {
      setOtaErr(e instanceof Error ? e.message : "Failed saving auto-check preference");
    }
  };

  const handleCheckUpdates = async () => {
    setOtaBusy(true);
    setOtaErr("");
    setOtaMsg("");
    try {
      const feed = otaFeedDraft.trim();
      if (feed && feed !== (otaStatus?.feed_url || "")) {
        const saved = await api.otaUpdateConfig({ feed_url: feed, auto_check: otaAutoCheck });
        onOtaStatusChange(saved);
      }
      const res = await api.otaCheck(feed || undefined);
      onOtaCheckChange(res);
      const updated = await api.otaStatus();
      onOtaStatusChange(updated);
      if (!res.web_update_available && !res.app_update_available && !res.web_requires_app_update) {
        setOtaMsg("You are already on the latest version.");
      }
    } catch (e: unknown) {
      setOtaErr(e instanceof Error ? e.message : "Failed checking for updates");
    } finally {
      setOtaBusy(false);
    }
  };

  const handleApplyWebOta = async () => {
    setOtaBusy(true);
    setOtaErr("");
    setOtaMsg("");
    try {
      const res = await api.otaApplyWeb();
      onOtaNotify(`Web UI updated to v${res.web_version}. Reloading…`);
      window.setTimeout(() => reloadHostWebApp(), 350);
    } catch (e: unknown) {
      setOtaErr(e instanceof Error ? e.message : "Failed applying Web UI update");
      setOtaBusy(false);
    }
  };

  const handleRollbackWeb = async () => {
    setOtaBusy(true);
    setOtaErr("");
    setOtaMsg("");
    try {
      const res = await api.otaRollbackWeb();
      onOtaNotify(`Rolled back Web UI to v${res.web_version}. Reloading…`);
      window.setTimeout(() => reloadHostWebApp(), 350);
    } catch (e: unknown) {
      setOtaErr(e instanceof Error ? e.message : "Failed rolling back Web UI");
      setOtaBusy(false);
    }
  };

  const handleDownloadAndInstallApk = async () => {
    setOtaBusy(true);
    setOtaErr("");
    setOtaMsg("");
    try {
      const infoRes = await api.otaDownloadApk();
      const updated = await api.otaStatus();
      onOtaStatusChange(updated);
      const action = installHostApk(infoRes.file_name);
      if (action === "started") {
        setOtaMsg(`Opening Android installer for v${infoRes.version}…`);
      } else if (action === "needs_permission") {
        setOtaMsg(
          "Enable 'Allow from this source' in Android Settings — the update will open automatically when you return."
        );
      } else if (action === "not_found") {
        setOtaErr("Downloaded APK was not found by the Android installer.");
      } else {
        setOtaMsg(`APK verified & saved as ${infoRes.file_name} in data/updates/.`);
      }
    } catch (e: unknown) {
      setOtaErr(e instanceof Error ? e.message : "Failed downloading APK update");
    } finally {
      setOtaBusy(false);
    }
  };

  const loadAll = async () => {
    try {
      const [i, sec, cat, br, set, engs] = await Promise.all([
        api.getInfo(),
        api.getSecrets(),
        api.pkgCatalog(),
        api.listBridges(),
        api.getSettings(),
        api.getEnginesStatus(),
      ]);
      setInfo(i);
      setKeys(sec);
      setPresets(cat.presets);
      setInstalled(cat.installed);
      setBridges(br);
      setMaxWorkers(set.max_workers);
      if (set.permission_profile) {
        setPermissionProfile(set.permission_profile);
      }
      setEnginesList(engs);
      return i;
    } catch {
      return null; // ignore transient refresh failure
    }
  };

  const runEngineJob = async (engineId: string, text: string, start: () => Promise<unknown>) => {
    onClearPkgLogs();
    setEngineJob({ engineId, text, running: true });
    try {
      await start();
    } catch (e: unknown) {
      const reason = e instanceof Error ? e.message : "Could not start the installation";
      setEngineJob({ engineId, text: reason, running: false });
    }
  };

  const claudeReady = (i: DaemonInfo | null) =>
    !!i?.claude_native?.glibc_installed && !!i.claude_native.bash_installed;

  const handleInstallEngine = (engine: NativeEngineStatus) => {
    setOpenEngine(engine.id);
    if (engine.id === "claude" && !claudeReady(info)) {
      claudeNext.current = engine;
      void runEngineJob(engine.id, "Step 1 of 2: glibc and bash…", () =>
        api.pkgInstall(["glibc", "bash"])
      );
      return;
    }
    const text = engine.installed ? "Updating…" : "Installing…";
    void runEngineJob(engine.id, text, () => api.installEngine(engine.id));
  };

  useEffect(() => {
    const lastLine = pkgLogs[pkgLogs.length - 1];
    setPkgMsg("");
    void loadAll().then((i) => {
      const claude = claudeNext.current;
      claudeNext.current = null;
      if (claude && claudeReady(i)) {
        void runEngineJob(claude.id, "Step 2 of 2: Claude Code…", () =>
          api.installEngine(claude.id)
        );
        return;
      }
      setEngineJob((job) =>
        job?.running ? { ...job, running: false, text: lastLine || "Done." } : job
      );
    });
  }, [pkgDoneTick]);

  const handlePkgUpdate = async () => {
    setPkgMsg("Updating package index…");
    try {
      const res = await api.pkgUpdate();
      setPkgMsg(`Indexed ${res.packages_indexed} ARM64 packages.`);
    } catch (e: unknown) {
      setPkgMsg(e instanceof Error ? e.message : "Update failed");
    }
  };

  const handlePkgInstall = async (pkgs: string[]) => {
    onClearPkgLogs();
    setPkgMsg(`Installing ${pkgs.join(", ")}…`);
    try {
      await api.pkgInstall(pkgs);
    } catch (e: unknown) {
      setPkgMsg(e instanceof Error ? e.message : "Install failed");
    }
  };

  const handlePkgSearch = async () => {
    try {
      setSearchResults(await api.pkgSearch(searchQ));
    } catch (e: unknown) {
      setPkgMsg(e instanceof Error ? e.message : "Search failed (update index first)");
    }
  };

  const handleSaveBridge = async (e: React.FormEvent) => {
    e.preventDefault();
    setBridgeErr("");
    try {
      await api.upsertBridge({
        name: bridgeName.trim(),
        kind: bridgeKind,
        host: bridgeHost.trim(),
        port: Number(bridgePort) || 22,
        username: bridgeUser.trim(),
        distro: "",
        remote_workdir: bridgeWorkdir.trim() || "~",
        command: bridgeCmd.trim() || "claude",
      });
      const list = await api.listBridges();
      setBridges(list);
      onBridgesChanged(list);
      setShowSshForm(false);
    } catch (e: unknown) {
      setBridgeErr(e instanceof Error ? e.message : "Failed saving host");
    }
  };

  const handleDeleteBridge = async (id: string) => {
    setBridgeErr("");
    try {
      await api.deleteBridge(id);
      const list = await api.listBridges();
      setBridges(list);
      onBridgesChanged(list);
    } catch (e: unknown) {
      setBridgeErr(e instanceof Error ? e.message : "Failed deleting host");
    }
  };

  const handleSaveWorkers = async () => {
    setSysErr("");
    try {
      const res = await api.updateSettings({ max_workers: maxWorkers });
      setMaxWorkers(res.max_workers);
      setSysMsg(`Concurrency limit set to ${res.max_workers}.`);
      window.setTimeout(() => setSysMsg(""), 2500);
    } catch (e: unknown) {
      setSysErr(e instanceof Error ? e.message : "Failed updating settings");
    }
  };

  const handleSavePermissionProfile = async (profile: "ask" | "workspace" | "full_auto") => {
    setPermissionProfile(profile);
    setSysErr("");
    try {
      const res = await api.updateSettings({ permission_profile: profile });
      setPermissionProfile(res.permission_profile);
      const label =
        res.permission_profile === "ask"
          ? "Ask"
          : res.permission_profile === "full_auto"
          ? "Full Auto"
          : "Workspace";
      setSysMsg(`Default permission profile set to ${label}.`);
      window.setTimeout(() => setSysMsg(""), 2500);
    } catch (e: unknown) {
      setSysErr(e instanceof Error ? e.message : "Failed updating permission profile");
    }
  };

  const runSessionStarter = async (fn: () => Promise<void>) => {
    setBusy(true);
    try {
      await fn();
    } finally {
      setBusy(false);
    }
  };

  const startChat = (kind: AgentKind, provider?: string) =>
    void runSessionStarter(() => onStartEngineSession(kind, provider));

  const showEngine = (id: string) => {
    setOpenEngine(id);
    setTab("engines");
  };

  const showKey = (key: string) => {
    setOpenKey(key);
    setTab("keys");
  };

  return (
    <div className="modal-backdrop sheet-responsive" onClick={onClose}>
      <div className="modal modal-wide modal-settings" onClick={(e) => e.stopPropagation()}>
        <div className="sheet-handle-wrap" aria-hidden="true">
          <div className="sheet-handle" />
        </div>
        <div className="modal-head">
          <div className="modal-title">
            <span>Settings</span>
          </div>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close">
            <X size={18} />
          </button>
        </div>

        <div className="settings-tabs">
          <button
            className={tab === "engines" ? "active" : ""}
            onClick={() => setTab("engines")}
          >
            <SlidersHorizontal size={14} /> Engines
          </button>
          <button className={tab === "keys" ? "active" : ""} onClick={() => setTab("keys")}>
            <KeyRound size={14} /> API keys
          </button>
          <button
            className={tab === "packages" ? "active" : ""}
            onClick={() => setTab("packages")}
          >
            <Package size={14} /> Packages
          </button>
          <button
            className={tab === "system" ? "active" : ""}
            onClick={() => setTab("system")}
          >
            <Cpu size={14} /> System
          </button>
        </div>

        <div className="modal-body settings-scroll">
          {tab === "keys" && (
            <SettingsKeys
              keys={keys}
              engines={enginesList}
              openKey={openKey}
              busy={busy}
              onOpenKey={setOpenKey}
              onKeysChange={setKeys}
              onShowEngine={showEngine}
              onStartChat={startChat}
            />
          )}

          {tab === "engines" && (
            <div className="settings-stack">
              <SettingsEngines
                engines={enginesList}
                keys={keys}
                openEngine={openEngine}
                busy={busy}
                job={engineJob}
                logs={pkgLogs}
                onOpenEngine={setOpenEngine}
                onRefresh={() => void loadAll()}
                onInstall={handleInstallEngine}
                onStartChat={startChat}
                onOpenTerminal={(kind) => void runSessionStarter(() => onOpenEngineTerminal(kind))}
                onShowKey={showKey}
              />

              <div className="section-split-head">
                <span className="section-label">Remote SSH Hosts</span>
                <button
                  type="button"
                  className="btn-sm btn-secondary"
                  onClick={() => setShowSshForm((v) => !v)}
                >
                  {showSshForm ? "Cancel" : "+ Add Host"}
                </button>
              </div>

              {bridgeErr && <div className="error-banner">{bridgeErr}</div>}

              {bridges.length > 0 && (
                <div className="settings-group">
                  {bridges.map((b) => (
                    <div key={b.id} className="provider-row compact">
                      <div>
                        <strong>{b.name}</strong>
                        <div className="mono preset-desc">
                          {b.kind === "ssh_host"
                            ? `ssh · ${b.username ? `${b.username}@` : ""}${b.host}:${b.port} → ${b.command}`
                            : `${b.kind} → ${b.command}`}
                        </div>
                      </div>
                      <button
                        className="icon-btn"
                        onClick={() => handleDeleteBridge(b.id)}
                        title="Delete profile"
                        aria-label={`Delete ${b.name}`}
                      >
                        <Trash2 size={15} />
                      </button>
                    </div>
                  ))}
                </div>
              )}

              {showSshForm && (
                <form className="bridge-form" onSubmit={handleSaveBridge}>
                  <div className="field-row">
                    <label className="field">
                      <span>Name</span>
                      <input
                        value={bridgeName}
                        onChange={(e) => setBridgeName(e.target.value)}
                        required
                      />
                    </label>
                    <label className="field">
                      <span>Kind</span>
                      <select
                        value={bridgeKind}
                        onChange={(e) => setBridgeKind(e.target.value as BridgeConfig["kind"])}
                      >
                        <option value="ssh_host">Remote SSH Host</option>
                        <option value="custom_local_command">Custom Local Command</option>
                      </select>
                    </label>
                  </div>
                  {bridgeKind === "ssh_host" && (
                    <div className="field-row">
                      <label className="field">
                        <span>Host</span>
                        <input
                          value={bridgeHost}
                          onChange={(e) => setBridgeHost(e.target.value)}
                          placeholder="server.example.com"
                          required
                        />
                      </label>
                      <label className="field">
                        <span>Port</span>
                        <input
                          type="number"
                          value={bridgePort}
                          onChange={(e) => setBridgePort(Number(e.target.value))}
                        />
                      </label>
                      <label className="field">
                        <span>Username</span>
                        <input
                          value={bridgeUser}
                          onChange={(e) => setBridgeUser(e.target.value)}
                          placeholder="dev"
                        />
                      </label>
                    </div>
                  )}
                  <div className="field-row">
                    {bridgeKind === "ssh_host" && (
                      <label className="field">
                        <span>Remote Workdir</span>
                        <input
                          value={bridgeWorkdir}
                          onChange={(e) => setBridgeWorkdir(e.target.value)}
                        />
                      </label>
                    )}
                    <label className="field">
                      <span>Command</span>
                      <input
                        className="mono"
                        value={bridgeCmd}
                        onChange={(e) => setBridgeCmd(e.target.value)}
                      />
                    </label>
                  </div>
                  <button className="btn-primary" type="submit">
                    Save Host
                  </button>
                </form>
              )}
            </div>
          )}

          {tab === "packages" && (
            <div className="settings-stack">
              <p className="modal-desc">
                Native ARM64 packages rewritten for <code>com.prb.cc</code>.
              </p>
              <div className="pkg-toolbar">
                <button className="btn-sm btn-secondary" onClick={handlePkgUpdate}>
                  <RefreshCw size={13} /> Update Index
                </button>
                <div className="pkg-search">
                  <input
                    placeholder="Search packages…"
                    value={searchQ}
                    onChange={(e) => setSearchQ(e.target.value)}
                    onKeyDown={(e) => e.key === "Enter" && handlePkgSearch()}
                  />
                  <button className="btn-sm btn-primary" onClick={handlePkgSearch}>
                    Search
                  </button>
                </div>
              </div>
              {pkgMsg && <div className="inspector-banner">{pkgMsg}</div>}

              <div className="preset-grid">
                {presets.filter((p) => p.name !== "opencode").map((p) => {
                  const isInst = installed.some((i) => i.package === p.name);
                  return (
                    <div key={p.name} className="preset-card">
                      <div>
                        <div className="mono preset-name">{p.name}</div>
                        <div className="preset-desc">{p.description}</div>
                      </div>
                      <button
                        className={`btn-sm ${isInst ? "btn-secondary" : "btn-primary"}`}
                        onClick={() => handlePkgInstall([p.name])}
                      >
                        <Download size={12} /> {isInst ? "Reinstall" : "Install"}
                      </button>
                    </div>
                  );
                })}
              </div>

              {searchResults.length > 0 && (
                <div className="settings-group">
                  {searchResults.slice(0, 15).map((r) => (
                    <div key={r.package} className="provider-row compact">
                      <div>
                        <span className="mono">{r.package}</span>{" "}
                        <span className="muted-label">{r.version}</span>
                        <div className="preset-desc">{r.description}</div>
                      </div>
                      <button
                        className="btn-sm btn-primary"
                        onClick={() => handlePkgInstall([r.package])}
                      >
                        Install
                      </button>
                    </div>
                  ))}
                </div>
              )}

              {pkgLogs.length > 0 && (
                <pre className="pkg-log-box">{pkgLogs.join("\n")}</pre>
              )}
            </div>
          )}

          {tab === "system" && (
            <div className="settings-stack">
              <div className="engine-card">
                <div className="secret-head">
                  <span>Appearance</span>
                </div>
                <div className="segmented theme-segmented" role="group" aria-label="Theme">
                  {(["dark", "light", "system"] as ThemePreference[]).map((opt) => (
                    <button
                      key={opt}
                      type="button"
                      className={themePref === opt ? "active" : ""}
                      onClick={() => onChangeThemePref(opt)}
                    >
                      {opt === "dark" ? "Dark" : opt === "light" ? "Light" : "System"}
                    </button>
                  ))}
                </div>
              </div>

              <div className="engine-card">
                <div className="engine-card-head">
                  <div>
                    <div className="engine-card-title">Updates</div>
                    <div className="engine-card-sub">
                      App v{otaStatus?.app_version || info?.version || "1.5.1"} (build{" "}
                      {otaStatus?.version_code ?? info?.version_code ?? 14}) · Web UI v
                      {otaStatus?.web_version || info?.web_version || info?.version || "1.5.1"}
                      {otaStatus?.web_is_ota ? " (OTA)" : ""}
                    </div>
                  </div>
                  <span
                    className={`status-pill ${
                      otaCheck?.web_update_available || otaCheck?.app_update_available
                        ? "ok"
                        : ""
                    }`}
                  >
                    {otaCheck?.web_update_available || otaCheck?.app_update_available
                      ? "Update available"
                      : otaStatus?.feed_url
                      ? "Up to date"
                      : "Not configured"}
                  </span>
                </div>

                <div className="secret-input-row">
                  <input
                    type="text"
                    placeholder="suhendararyadi/prabu-code or https://.../manifest.json"
                    value={otaFeedDraft}
                    onChange={(e) => setOtaFeedDraft(e.target.value)}
                  />
                  <button
                    type="button"
                    className="btn-sm btn-secondary"
                    onClick={handleSaveOtaConfig}
                    disabled={otaBusy}
                  >
                    Save
                  </button>
                </div>

                <label className="check-label">
                  <input
                    type="checkbox"
                    checked={otaAutoCheck}
                    onChange={(e) => {
                      const next = e.target.checked;
                      setOtaAutoCheck(next);
                      void handleToggleOtaAutoCheck(next);
                    }}
                  />
                  <span>Check automatically on launch</span>
                </label>

                <div className="engine-actions">
                  <button
                    type="button"
                    className="btn-sm btn-secondary"
                    onClick={handleCheckUpdates}
                    disabled={otaBusy || (!otaFeedDraft.trim() && !otaStatus?.feed_url)}
                  >
                    <RefreshCw size={13} className={otaBusy ? "spin" : ""} /> Check for Updates
                  </button>
                  {otaStatus?.web_has_backup && (
                    <button
                      type="button"
                      className="btn-sm btn-secondary"
                      onClick={handleRollbackWeb}
                      disabled={otaBusy}
                    >
                      Rollback Web UI
                    </button>
                  )}
                </div>

                {otaProgress && otaProgress.stage !== "error" && (
                  <div className="ota-progress-wrap">
                    <div className="ota-progress-track">
                      <div
                        className="ota-progress-fill"
                        style={{ width: `${Math.max(4, Math.min(100, otaProgress.percent))}%` }}
                      />
                    </div>
                    <span className="ota-progress-label">{otaProgress.message}</span>
                  </div>
                )}

                {otaCheck?.notes &&
                  (otaCheck.web_update_available || otaCheck.app_update_available) && (
                    <div className="ota-notes">{otaCheck.notes}</div>
                  )}

                {otaCheck?.web_requires_app_update && (
                  <div className="engine-note">
                    A newer Web UI (v{otaCheck.manifest.web?.version}) requires updating the app APK first.
                  </div>
                )}

                {otaCheck &&
                  (otaCheck.web_update_available || otaCheck.app_update_available) && (
                    <div className="engine-actions">
                      {otaCheck.web_update_available && otaCheck.manifest.web && (
                        <button
                          type="button"
                          className="btn-sm btn-primary"
                          onClick={handleApplyWebOta}
                          disabled={otaBusy}
                        >
                          <Download size={13} /> Install Web Update (v
                          {otaCheck.manifest.web.version})
                        </button>
                      )}
                      {otaCheck.app_update_available && otaCheck.manifest.app && (
                        <button
                          type="button"
                          className="btn-sm btn-primary"
                          onClick={handleDownloadAndInstallApk}
                          disabled={otaBusy}
                        >
                          <Download size={13} /> Download &amp; Update App (v
                          {otaCheck.manifest.app.version})
                        </button>
                      )}
                    </div>
                  )}

                {otaMsg && <div className="inspector-banner">{otaMsg}</div>}
                {otaErr && <div className="error-banner">{otaErr}</div>}
              </div>

              {info && (
                <div className="health-grid">
                  <div className="health-item">
                    <span>Version</span>
                    <strong className="mono">{info.version}</strong>
                  </div>
                  <div className="health-item">
                    <span>Package ID</span>
                    <strong className="mono">{info.pkg_id}</strong>
                  </div>
                  <div className="health-item">
                    <span>Runtime</span>
                    <strong>Native Android</strong>
                  </div>
                  <div className="health-item">
                    <span>Shell</span>
                    <strong>
                      {info.dash_installed
                        ? "dash"
                        : info.sh_available
                        ? "sh (fallback)"
                        : "Missing"}
                    </strong>
                  </div>
                  <div className="health-item">
                    <span>Git</span>
                    <strong>{info.git_available ? "Available" : "Missing"}</strong>
                  </div>
                  <div className="health-item">
                    <span>prabu-ctl MCP</span>
                    <strong>{info.prabu_ctl_available ? "Ready" : "Unavailable"}</strong>
                  </div>
                  <div className="health-item">
                    <span>SSH Client</span>
                    <strong>{info.ssh_available ? "Installed" : "Not installed"}</strong>
                  </div>
                </div>
              )}

              <div className="engine-card">
                <div className="secret-head">
                  <span>Default Permission Profile</span>
                </div>
                <div className="segmented-control" role="radiogroup" aria-label="Default permission profile">
                  {(
                    [
                      { id: "ask", label: "Ask" },
                      { id: "workspace", label: "Workspace" },
                      { id: "full_auto", label: "Full Auto" },
                    ] as const
                  ).map((opt) => (
                    <button
                      key={opt.id}
                      type="button"
                      className={`seg-btn ${permissionProfile === opt.id ? "active" : ""}`}
                      onClick={() => void handleSavePermissionProfile(opt.id)}
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
                <div className="muted-label">
                  {permissionProfile === "ask"
                    ? "Claude asks before edits; Codex defaults to read-only."
                    : permissionProfile === "full_auto"
                    ? "New sessions auto-approve tools (bypass permissions / full access)."
                    : "Balanced default: Claude acceptEdits, Codex workspace-write."}
                </div>
              </div>

              <div className="engine-card">
                <div className="secret-head">
                  <span>Max Parallel Workers</span>
                  <span className="mono-badge">{maxWorkers}</span>
                </div>
                <div className="secret-input-row">
                  <input
                    type="range"
                    min={1}
                    max={8}
                    value={maxWorkers}
                    onChange={(e) => setMaxWorkers(Number(e.target.value))}
                  />
                  <button className="btn-sm btn-primary" onClick={handleSaveWorkers}>
                    Apply
                  </button>
                </div>
                {sysMsg && <div className="muted-label">{sysMsg}</div>}
                {sysErr && <div className="error-banner">{sysErr}</div>}
              </div>

              <div className="engine-note">
                Set Android battery usage for Prabu Code to <strong>Unrestricted</strong> to keep the background daemon active when switching apps.
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
