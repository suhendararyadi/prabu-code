import React, { useCallback, useEffect, useState } from "react";
import { Square } from "lucide-react";
import { api, RunningProgram } from "../api/client";
import { formatDuration, formatSize, shortPath } from "../utils/format";

const REFRESH_MS = 4000;

const GROUPS: { kind: RunningProgram["kind"]; title: string }[] = [
  { kind: "program", title: "Servers and other programs" },
  { kind: "agent", title: "Agents" },
  { kind: "terminal", title: "Terminals" },
];

const Row: React.FC<{ program: RunningProgram; onStop: () => Promise<void> }> = ({
  program,
  onStop,
}) => {
  const [asking, setAsking] = useState(false);
  const [stopping, setStopping] = useState(false);
  const stop = async () => {
    setAsking(false);
    setStopping(true);
    await onStop();
    setStopping(false);
  };

  const { kind, session_title: chat, folder, ports } = program;
  const facts = [
    ...ports.map((port) => `localhost:${port}`),
    kind === "agent" ? (program.working ? "Working" : "Waiting for a message") : "",
    formatSize(program.memory),
    formatDuration(program.seconds),
  ];
  const origin = [
    chat && (kind === "agent" ? chat : `From “${chat}”`),
    folder && shortPath(folder),
  ];

  return (
    <div className="set-item running-row">
      <span className="set-row-text">
        <span className="set-row-title">{program.name}</span>
        <span className="running-facts">{facts.filter(Boolean).join(" · ")}</span>
        <span className="running-facts">{origin.filter(Boolean).join(" · ")}</span>
      </span>
      {asking ? (
        <>
          <button type="button" className="btn-sm btn-danger" onClick={() => void stop()}>
            Stop now
          </button>
          <button type="button" className="btn-sm btn-secondary" onClick={() => setAsking(false)}>
            Keep
          </button>
        </>
      ) : (
        <button
          type="button"
          className="btn-sm btn-secondary"
          onClick={() => setAsking(true)}
          disabled={stopping}
          aria-label={`Stop ${program.name}`}
        >
          <Square size={11} /> {stopping ? "Stopping…" : "Stop"}
        </button>
      )}
    </div>
  );
};

/** What runs in the app right now, with a way to end it. */
export const SettingsRunning: React.FC = () => {
  const [programs, setPrograms] = useState<RunningProgram[] | null>(null);
  const [error, setError] = useState("");

  const refresh = useCallback(async () => {
    try {
      setPrograms(await api.listRunning());
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : "Could not read what is running");
    }
  }, []);

  useEffect(() => {
    void refresh();
    const timer = window.setInterval(() => void refresh(), REFRESH_MS);
    return () => window.clearInterval(timer);
  }, [refresh]);

  const stop = async (program: RunningProgram) => {
    setError("");
    try {
      await api.stopRunning(program.pid, program.started);
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : "Could not stop it");
    }
    await refresh();
  };

  const total = (programs ?? []).reduce((sum, program) => sum + program.memory, 0);

  return (
    <div className="settings-stack">
      <p className="modal-desc">
        Servers that an agent started go on after its chat has ended, and use memory and battery
        until you stop them. Stopping an agent keeps its chat.
      </p>
      {error && (
        <div className="error-banner" role="alert">
          {error}
        </div>
      )}
      {programs?.length === 0 && <div className="muted-empty">Nothing is running.</div>}
      {GROUPS.map(({ kind, title }) => {
        const rows = (programs ?? []).filter((program) => program.kind === kind);
        if (rows.length === 0) return null;
        return (
          <React.Fragment key={kind}>
            <div className="section-split-head">
              <span>{title}</span>
              <span>{rows.length}</span>
            </div>
            <div className="settings-group">
              {rows.map((program) => (
                <Row
                  key={`${program.pid}-${program.started}`}
                  program={program}
                  onStop={() => stop(program)}
                />
              ))}
            </div>
          </React.Fragment>
        );
      })}
      {total > 0 && <p className="modal-desc">Together they use {formatSize(total)} of memory.</p>}
    </div>
  );
};
