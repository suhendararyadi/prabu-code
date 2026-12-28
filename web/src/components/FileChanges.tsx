import React, { useState } from "react";
import { ChevronDown, ChevronRight, FileDiff, FolderOutput, Undo2 } from "lucide-react";
import { api, CanonicalEvent, FileChange, FilesChanged, OutsideFolder } from "../api/client";
import { DiffLines } from "./MarkdownBody";

const MAX_NAMED = 6;

const UNDO_EFFECT: Record<FileChange["status"], string> = {
  added: "comes back",
  modified: "changes back",
  deleted: "is deleted",
};

const files = (count: number) => `${count} file${count === 1 ? "" : "s"}`;

const LineCounts: React.FC<{ added: number; removed: number }> = ({ added, removed }) => (
  <span className="changes-counts">
    {added > 0 && <span className="added">+{added}</span>}
    {removed > 0 && <span className="removed">−{removed}</span>}
  </span>
);

const FileRow: React.FC<{ sessionId: string; eventId: string; file: FileChange }> = ({
  sessionId,
  eventId,
  file,
}) => {
  const [open, setOpen] = useState(false);
  const [diff, setDiff] = useState<string | null>(null);

  const toggle = () => {
    setOpen(!open);
    if (open || diff !== null) return;
    api
      .undoDiff(sessionId, eventId, file.path)
      .then((result) => {
        const start = result.diff.indexOf("\n@@");
        setDiff(start < 0 ? "No text to show." : result.diff.slice(start + 1).trimEnd());
      })
      .catch((err) => setDiff(err.message));
  };

  return (
    <div>
      <button type="button" className="changes-file" onClick={toggle} aria-expanded={open}>
        <span className={`git-badge git-${file.status}`} title={file.status}>
          {file.status.charAt(0).toUpperCase()}
        </span>
        <span className="changes-path">{file.path}</span>
        <LineCounts added={file.added} removed={file.removed} />
      </button>
      {open && (
        <pre className="tool-step-pre changes-diff">
          {diff === null ? "Loading…" : <DiffLines code={diff} />}
        </pre>
      )}
    </div>
  );
};

/** The files that changed in a turn, with a way back to before it. */
export const FileChanges: React.FC<{
  event: CanonicalEvent;
  change: FilesChanged;
  /** The last change in this chat, which may be this one. */
  latest: CanonicalEvent;
  busy: boolean;
}> = ({ event, change, latest, busy }) => {
  const [open, setOpen] = useState(false);
  const [plan, setPlan] = useState<FileChange[] | null>(null);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState("");

  const isLatest = latest.id === event.id;
  const undone =
    !isLatest &&
    latest.payload.type === "files_changed" &&
    !!latest.payload.restored &&
    latest.payload.after === change.before;

  const run = async (action: () => Promise<void>) => {
    setWorking(true);
    setError("");
    try {
      await action();
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setWorking(false);
    }
  };

  const ask = () =>
    run(async () => setPlan((await api.undoPlan(event.session_id, event.id)).files));

  const restore = () =>
    run(async () => {
      await api.undoRestore(event.session_id, event.id);
      setPlan(null);
    });

  const added = change.files.reduce((sum, f) => sum + f.added, 0);
  const removed = change.files.reduce((sum, f) => sum + f.removed, 0);
  const unlisted = change.file_count - change.files.length;

  return (
    <div className="changes-card">
      <div className="changes-head">
        <button
          type="button"
          className="changes-toggle"
          onClick={() => setOpen(!open)}
          aria-expanded={open}
        >
          {change.restored ? <Undo2 size={15} /> : <FileDiff size={15} />}
          <span>
            {files(change.file_count)} {change.restored ? "put back" : "changed"}
          </span>
          <LineCounts added={added} removed={removed} />
          {open ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
        </button>
        {undone ? (
          <span className="changes-undone">Undone</span>
        ) : (
          !plan && (
            <button
              type="button"
              className="btn-sm btn-secondary"
              onClick={ask}
              disabled={busy || working}
              title={isLatest ? undefined : "Go back to before this change"}
            >
              {isLatest ? "Undo" : "Go back"}
            </button>
          )
        )}
      </div>

      {plan && !undone && (
        <div className="changes-confirm">
          {plan.length === 0 ? (
            <p>The files already look like they did before this. There is nothing to undo.</p>
          ) : (
            <>
              <p>
                {files(plan.length)} will look like before this change. Later edits to{" "}
                {plan.length === 1 ? "it" : "them"}, by you or an agent, are undone too.
              </p>
              <ul>
                {plan.slice(0, MAX_NAMED).map((f) => (
                  <li key={f.path}>
                    <span className="changes-path">{f.path}</span> {UNDO_EFFECT[f.status]}
                  </li>
                ))}
                {plan.length > MAX_NAMED && <li>and {plan.length - MAX_NAMED} more</li>}
              </ul>
              <p>Git commits stay as they are, and you can undo this again.</p>
            </>
          )}
          <div className="changes-actions">
            <button type="button" className="btn-sm btn-secondary" onClick={() => setPlan(null)}>
              {plan.length === 0 ? "Close" : "Cancel"}
            </button>
            {plan.length > 0 && (
              <button
                type="button"
                className="btn-sm btn-primary"
                onClick={restore}
                disabled={busy || working}
              >
                Put {files(plan.length)} back
              </button>
            )}
          </div>
        </div>
      )}
      {error && (
        <p className="changes-error" role="alert">
          {error}
        </p>
      )}

      {open && (
        <div className="changes-files">
          {change.files.map((f) => (
            <FileRow key={f.path} sessionId={event.session_id} eventId={event.id} file={f} />
          ))}
          {unlisted > 0 && <p className="changes-more">and {files(unlisted)} more</p>}
        </div>
      )}
    </div>
  );
};

const shortPath = (path: string) =>
  path
    .replace(/^\/data\/(user\/0|data)\/[^/]+\/files\/usr\/home(?=\/|$)/, "~")
    .replace(/^\/storage\/emulated\/0(?=\/|$)/, "/sdcard");

/** Files that changed outside the project while the agent worked, which Undo leaves alone. */
export const OutsideChanges: React.FC<{
  folders: OutsideFolder[];
  onOpenFolder: (path: string) => void;
}> = ({ folders, onOpenFolder }) => {
  const [open, setOpen] = useState(false);
  const count = folders.reduce((sum, folder) => sum + folder.file_count, 0);

  return (
    <div className="changes-card">
      <div className="changes-head">
        <button
          type="button"
          className="changes-toggle"
          onClick={() => setOpen(!open)}
          aria-expanded={open}
        >
          <FolderOutput size={15} />
          <span>{files(count)} changed outside this project. Undo does not cover them.</span>
          {open ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
        </button>
      </div>
      {folders.map((folder) => (
        <div key={folder.path} className="changes-folder">
          <div className="changes-folder-head">
            <span className="changes-path">{shortPath(folder.path)}</span>
            {folder.is_repo && (
              <button
                type="button"
                className="btn-sm btn-secondary"
                onClick={() => onOpenFolder(folder.path)}
              >
                Open as project
              </button>
            )}
          </div>
          {open && (
            <ul>
              {folder.files.map((file) => (
                <li key={file} className="changes-path">
                  {file}
                </li>
              ))}
              {folder.file_count > folder.files.length && (
                <li>and {files(folder.file_count - folder.files.length)} more</li>
              )}
            </ul>
          )}
        </div>
      ))}
    </div>
  );
};
