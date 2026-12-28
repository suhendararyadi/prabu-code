import React, { useEffect, useMemo, useState } from "react";
import { ChevronDown, ChevronRight, Download, LoaderCircle, RefreshCw, Trash2 } from "lucide-react";
import { api, PkgCatalog, PkgRecord, ToolStatus } from "../api/client";

/** The package job that is running, or the last one that ran. */
export interface PkgJob {
  label: string;
  line: string;
  running: boolean;
  error: string | null;
}

interface ToolsPanelProps {
  job: PkgJob | null;
  logs: string[];
  doneTick: number;
  /** Runs `start` and follows its progress under `label`. */
  onRun: (label: string, start: () => Promise<unknown>) => void;
}

const STATE_LABEL: Record<ToolStatus["state"], string> = {
  missing: "Not installed",
  partial: "Partly installed",
  outdated: "Update available",
  installed: "Installed",
};

function formatSize(bytes: number): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  if (bytes >= 1e6) return `${Math.round(bytes / 1e6)} MB`;
  return `${Math.max(1, Math.round(bytes / 1e3))} KB`;
}

function formatAge(seconds: number): string {
  if (seconds < 90) return "just now";
  if (seconds < 5400) return `${Math.round(seconds / 60)} min ago`;
  if (seconds < 129_600) return `${Math.round(seconds / 3600)} h ago`;
  return `${Math.round(seconds / 86_400)} days ago`;
}

const RemoveButton: React.FC<{ frees?: number; disabled: boolean; onRemove: () => void }> = ({
  frees,
  disabled,
  onRemove,
}) => {
  const [asking, setAsking] = useState(false);
  if (!asking) {
    return (
      <button className="btn-sm btn-secondary" disabled={disabled} onClick={() => setAsking(true)}>
        <Trash2 size={12} /> Remove
      </button>
    );
  }
  return (
    <>
      <button className="btn-sm btn-danger" disabled={disabled} onClick={onRemove}>
        {frees ? `Remove, frees ${formatSize(frees)}` : "Remove for good"}
      </button>
      <button className="btn-sm btn-secondary" onClick={() => setAsking(false)}>
        Keep
      </button>
    </>
  );
};

const JobLine: React.FC<{ line: string }> = ({ line }) => (
  <div className="tool-progress" role="status">
    <LoaderCircle size={14} className="spin" />
    <span>{line}</span>
  </div>
);

export const ToolsPanel: React.FC<ToolsPanelProps> = ({ job, logs, doneTick, onRun }) => {
  const [catalog, setCatalog] = useState<PkgCatalog | null>(null);
  const [error, setError] = useState("");
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<PkgRecord[] | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [showLog, setShowLog] = useState(false);

  const load = async () => {
    try {
      setCatalog(await api.pkgCatalog());
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : "Could not load the tools");
    }
  };

  const refreshList = async () => {
    setRefreshing(true);
    setError("");
    try {
      await api.pkgUpdate();
      await load();
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : "Could not refresh the package list");
    } finally {
      setRefreshing(false);
    }
  };

  useEffect(() => {
    void load();
  }, [doneTick]);

  // A new device has no package list yet, and without one there are no sizes to show.
  const needsList = catalog !== null && catalog.index_age_secs === null;
  useEffect(() => {
    if (needsList) void refreshList();
  }, [needsList]);

  const installed = useMemo(
    () => new Map(catalog?.installed.map((p) => [p.package, p.version])),
    [catalog]
  );
  const outdated = useMemo(
    () => new Map(catalog?.outdated.map((p) => [p.package, p.to])),
    [catalog]
  );

  const running = !!job?.running;
  const locked = running || refreshing;

  const install = (label: string, packages: string[], reinstall = false) =>
    onRun(label, () => api.pkgInstall(packages, reinstall));
  const remove = (label: string, packages: string[]) =>
    onRun(label, () => api.pkgRemove(packages));

  const search = async () => {
    if (!query.trim()) {
      setResults(null);
      return;
    }
    setError("");
    try {
      setResults(await api.pkgSearch(query));
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : "Search failed");
    }
  };

  const renderTool = (tool: ToolStatus) => {
    const present = tool.installed.length > 0;
    const pending = tool.state !== "installed" && !tool.problem;
    const missing = tool.packages.filter((p) => !tool.installed.includes(p));
    const action = { missing: "Install", partial: "Install the rest", outdated: "Update", installed: "" };
    return (
      <div key={tool.id} className="tool-card">
        <div className="tool-head">
          <span className="tool-name">{tool.name}</span>
          <span className={`status-pill ${tool.state === "installed" ? "ok" : ""}`}>
            {STATE_LABEL[tool.state]}
          </span>
        </div>
        <div className="preset-desc">{tool.description}</div>
        <div className="tool-meta">
          {tool.state === "outdated" && tool.version !== tool.latest
            ? `${tool.version} → ${tool.latest}`
            : tool.version || tool.latest}
          {pending && tool.download_bytes > 0 && (
            <> · {formatSize(tool.download_bytes)} download, {formatSize(tool.disk_bytes)} on disk</>
          )}
        </div>
        {tool.state === "partial" && <div className="tool-note">Missing: {missing.join(", ")}</div>}
        {tool.own_copy && (
          <div className="tool-note">
            You already have your own copy in <code>~/.local/bin</code>. This one would be used
            instead of it.
          </div>
        )}
        {tool.problem && <div className="tool-note">{tool.problem}</div>}
        {tool.keep_reason && !pending && <div className="tool-note">{tool.keep_reason}</div>}
        {running && job?.label === tool.id ? (
          <JobLine line={job.line} />
        ) : (
          <div className="tool-actions">
            {pending && (
              <button
                className="btn-sm btn-primary"
                disabled={locked}
                onClick={() => install(tool.id, tool.packages)}
              >
                <Download size={12} /> {action[tool.state]}
              </button>
            )}
            {present && !pending && (
              <button
                className="btn-sm btn-secondary"
                disabled={locked || !!tool.problem}
                onClick={() => install(tool.id, tool.packages, true)}
              >
                <RefreshCw size={12} /> Reinstall
              </button>
            )}
            {present && !tool.keep_reason && (
              <RemoveButton
                frees={tool.frees_bytes}
                disabled={locked}
                onRemove={() => remove(tool.id, tool.installed)}
              />
            )}
          </div>
        )}
      </div>
    );
  };

  const renderPackage = (pkg: { package: string; description: string; version?: string }) => {
    const version = installed.get(pkg.package);
    const latest = outdated.get(pkg.package);
    return (
      <div key={pkg.package} className="provider-row compact">
        <div className="package-text">
          <span className="mono">{pkg.package}</span>{" "}
          <span className="muted-label">{version || pkg.version}</span>
          <div className="preset-desc">{pkg.description}</div>
        </div>
        {running && job?.label === pkg.package ? (
          <LoaderCircle size={16} className="spin" />
        ) : (
          <div className="tool-actions">
            {(!version || latest) && (
              <button
                className="btn-sm btn-primary"
                disabled={locked}
                onClick={() => install(pkg.package, [pkg.package])}
              >
                {version ? "Update" : "Install"}
              </button>
            )}
            {version && (
              <RemoveButton disabled={locked} onRemove={() => remove(pkg.package, [pkg.package])} />
            )}
          </div>
        )}
      </div>
    );
  };

  const packages = results
    ? results.slice(0, 20)
    : (catalog?.presets ?? []).map((p) => ({ package: p.name, description: p.description }));

  return (
    <div className="settings-stack">
      <p className="modal-desc">
        Developer tools for this device. Terminals and agents can use them right after the install.
      </p>
      <div className="tool-status">
        <span className="muted-label">
          {refreshing
            ? "Refreshing the package list…"
            : catalog?.index_age_secs != null
              ? `Package list updated ${formatAge(catalog.index_age_secs)}`
              : "No package list yet"}
        </span>
        <div className="tool-actions">
          {outdated.size > 0 && (
            <button
              className="btn-sm btn-primary"
              disabled={locked}
              onClick={() => onRun("upgrade", api.pkgUpgrade)}
            >
              Update all ({outdated.size})
            </button>
          )}
          <button className="btn-sm btn-secondary" disabled={locked} onClick={refreshList}>
            <RefreshCw size={13} className={refreshing ? "spin" : ""} /> Refresh
          </button>
        </div>
      </div>
      {(error || job?.error) && (
        <div className="error-banner" role="alert">
          {error || job?.error}
        </div>
      )}
      {running && job && !catalog?.tools.some((t) => t.id === job.label) && <JobLine line={job.line} />}

      <div className="tool-grid">{catalog?.tools.map(renderTool)}</div>

      <div className="tool-section-head">More packages</div>
      <div className="pkg-search">
        <input
          placeholder="Search all packages…"
          aria-label="Search all packages"
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            if (!e.target.value) setResults(null);
          }}
          onKeyDown={(e) => e.key === "Enter" && void search()}
        />
        <button className="btn-sm btn-secondary" onClick={() => void search()}>
          Search
        </button>
      </div>
      {packages.length > 0 ? (
        <div className="settings-group">{packages.map(renderPackage)}</div>
      ) : (
        results && <div className="muted-empty">No package matches “{query}”.</div>
      )}

      {logs.length > 0 && (
        <div>
          <button className="btn-sm btn-secondary" onClick={() => setShowLog((v) => !v)}>
            {showLog ? <ChevronDown size={13} /> : <ChevronRight size={13} />} Install log
          </button>
          {showLog && <pre className="pkg-log-box">{logs.join("\n")}</pre>}
        </div>
      )}
    </div>
  );
};
