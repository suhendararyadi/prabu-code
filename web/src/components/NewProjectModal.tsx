import React, { useState } from "react";
import { FolderGit2, X } from "lucide-react";
import { api, Project, Worktree } from "../api/client";

function slugifyName(name: string): string {
  const s = name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return s || "my-project";
}

interface NewProjectModalProps {
  defaultBase: string;
  gitAvailable: boolean;
  onClose: () => void;
  onOpened: (project: Project, worktree: Worktree) => void;
}

export const NewProjectModal: React.FC<NewProjectModalProps> = ({
  defaultBase,
  gitAvailable,
  onClose,
  onOpened,
}) => {
  const [name, setName] = useState("");
  const [path, setPath] = useState(`${defaultBase}/my-project`);
  const [pathEditedManually, setPathEditedManually] = useState(false);
  const [initGit, setInitGit] = useState(true);
  const [error, setError] = useState("");

  const handleNameChange = (val: string) => {
    setName(val);
    if (!pathEditedManually) setPath(`${defaultBase}/${slugifyName(val)}`);
  };

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    setError("");
    try {
      const { project, worktree } = await api.createProject(name.trim(), path.trim(), initGit);
      onOpened(project, worktree);
      onClose();
    } catch (e: unknown) {
      setError(e instanceof Error ? e.message : "Failed to create project");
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
            <FolderGit2 size={18} />
            <span>Open Project</span>
          </div>
          <button className="icon-btn" onClick={onClose} aria-label="Close">
            <X size={18} />
          </button>
        </div>
        <form className="modal-body" onSubmit={handleCreate}>
          {error && <div className="error-banner">{error}</div>}
          <label className="field">
            <span>Project Name</span>
            <input
              value={name}
              onChange={(e) => handleNameChange(e.target.value)}
              placeholder="my-app"
              required
            />
          </label>
          <label className="field">
            <span>Directory Path</span>
            <input
              className="mono"
              value={path}
              onChange={(e) => {
                setPathEditedManually(true);
                setPath(e.target.value);
              }}
              placeholder={`${defaultBase}/my-project`}
              required
            />
            <div className="path-presets">
              <button
                type="button"
                className="btn-sm btn-secondary"
                onClick={() => {
                  setPathEditedManually(false);
                  setPath(`${defaultBase}/${slugifyName(name)}`);
                }}
              >
                App Home
              </button>
              <button
                type="button"
                className="btn-sm btn-secondary"
                onClick={() => {
                  setPathEditedManually(true);
                  setPath(`/storage/emulated/0/Projects/${slugifyName(name)}`);
                }}
              >
                Internal Storage
              </button>
            </div>
          </label>
          <label className="check-label">
            <input
              type="checkbox"
              checked={initGit}
              onChange={(e) => setInitGit(e.target.checked)}
            />
            <span>Initialize Git repository</span>
          </label>
          {initGit && !gitAvailable && (
            <span className="muted-label">
              Git isn’t installed yet. You can add it later in Settings → Tools, then create the
              repository from the Changes tab.
            </span>
          )}
          <div className="modal-footer">
            <button
              type="button"
              className="btn-secondary"
              onClick={onClose}
            >
              Cancel
            </button>
            <button type="submit" className="btn-primary">
              Open
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};
