import React, { useEffect, useMemo, useState } from "react";
import {
  Eye,
  FileCode2,
  Folder,
  GitCommit,
  GitMerge,
  MessageSquarePlus,
  Pencil,
  RefreshCw,
  Save,
  Search,
  X,
} from "lucide-react";
import { api, BoardDoc, FileEntry, GitFileStatus, Worktree } from "../api/client";
import { MarkdownBody } from "./MarkdownBody";

interface DiffFilesPaneProps {
  projectId: string | null;
  worktree: Worktree | null;
  boardTick: number;
  refreshTick: number;
  onChangedCount?: (count: number) => void;
  onQuoteToAgent: (snippet: string) => void;
  onClose?: () => void;
}

export const DiffFilesPane: React.FC<DiffFilesPaneProps> = ({
  projectId,
  worktree,
  boardTick,
  refreshTick,
  onChangedCount,
  onQuoteToAgent,
  onClose,
}) => {
  const [tab, setTab] = useState<"diff" | "files" | "board">("diff");
  const [diffText, setDiffText] = useState("");
  const [statusFiles, setStatusFiles] = useState<GitFileStatus[]>([]);
  const [commitMsg, setCommitMsg] = useState("");
  const [gitFeedback, setGitFeedback] = useState("");
  const [selectedLine, setSelectedLine] = useState<{ idx: number; text: string } | null>(null);
  const [inlineComment, setInlineComment] = useState("");

  const [files, setFiles] = useState<FileEntry[]>([]);
  const [fileQuery, setFileQuery] = useState("");
  const [selectedFile, setSelectedFile] = useState<string | null>(null);
  const [fileContent, setFileContent] = useState("");
  const [savedFileContent, setSavedFileContent] = useState("");

  const [docs, setDocs] = useState<BoardDoc[]>([]);
  const [activeDoc, setActiveDoc] = useState("BOARD.md");
  const [docDraft, setDocDraft] = useState("");
  const [savedDocContent, setSavedDocContent] = useState("");
  const [boardSavedMsg, setBoardSavedMsg] = useState("");
  const [boardMode, setBoardMode] = useState<"preview" | "edit">("preview");

  const showBanner = (msg: string, ms = 2800) => {
    setGitFeedback(msg);
    window.setTimeout(() => setGitFeedback((cur) => (cur === msg ? "" : cur)), ms);
  };

  const refreshDiff = async () => {
    if (!worktree) return;
    try {
      const [st, d] = await Promise.all([api.gitStatus(worktree.id), api.gitDiff(worktree.id)]);
      setStatusFiles(st);
      setDiffText(d.diff || "");
      onChangedCount?.(st.length);
    } catch {
      // ignore transient git errors on non-git dirs
    }
  };

  const refreshFiles = async () => {
    if (!worktree) return;
    try {
      setFiles(await api.listFiles(worktree.id));
    } catch (e: unknown) {
      showBanner(e instanceof Error ? e.message : "Failed to list files");
    }
  };

  const refreshBoard = async () => {
    if (!projectId) return;
    try {
      const list = await api.listBoard(projectId);
      setDocs(list);
      const found = list.find((d) => d.name === activeDoc) || list[0];
      if (found) {
        setActiveDoc(found.name);
        setDocDraft(found.content);
        setSavedDocContent(found.content);
      }
    } catch (e: unknown) {
      setBoardSavedMsg(e instanceof Error ? e.message : "Failed to load board");
    }
  };

  useEffect(() => {
    if (tab === "diff") refreshDiff();
    if (tab === "files") refreshFiles();
    if (tab === "board") refreshBoard();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tab, worktree?.id, projectId]);

  useEffect(() => {
    refreshDiff();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [refreshTick, worktree?.id]);

  useEffect(() => {
    if (tab === "board") refreshBoard();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [boardTick]);

  const handleOpenFile = async (entry: FileEntry) => {
    if (!worktree || entry.is_dir) return;
    try {
      const res = await api.readFile(worktree.id, entry.path);
      setSelectedFile(res.path);
      setFileContent(res.content);
      setSavedFileContent(res.content);
    } catch (e: unknown) {
      showBanner(e instanceof Error ? e.message : `Failed to open ${entry.path}`);
    }
  };

  const handleSaveFile = async () => {
    if (!worktree || !selectedFile) return;
    try {
      await api.writeFile(worktree.id, selectedFile, fileContent);
      setSavedFileContent(fileContent);
      showBanner(`Saved ${selectedFile}`, 2400);
    } catch (e: unknown) {
      showBanner(e instanceof Error ? e.message : `Failed to save ${selectedFile}`);
    }
  };

  const handleCommit = async () => {
    if (!worktree || !commitMsg.trim()) return;
    try {
      await api.gitCommit(worktree.id, commitMsg.trim());
      setCommitMsg("");
      showBanner("Committed changes.");
      refreshDiff();
    } catch (e: unknown) {
      showBanner(e instanceof Error ? e.message : "Commit failed");
    }
  };

  const handleMerge = async () => {
    if (!worktree || worktree.is_main) return;
    try {
      await api.gitMerge(worktree.id);
      showBanner(`Merged ${worktree.branch} into main.`);
      refreshDiff();
    } catch (e: unknown) {
      showBanner(e instanceof Error ? e.message : "Merge failed");
    }
  };

  const handleSaveBoard = async () => {
    if (!projectId) return;
    try {
      await api.writeBoard(projectId, activeDoc, docDraft, false);
      setSavedDocContent(docDraft);
      setBoardSavedMsg("Saved");
      window.setTimeout(() => setBoardSavedMsg((cur) => (cur === "Saved" ? "" : cur)), 2000);
    } catch (e: unknown) {
      setBoardSavedMsg(e instanceof Error ? e.message : "Failed to save board");
    }
  };

  const filteredFiles = useMemo(() => {
    const q = fileQuery.trim().toLowerCase();
    if (!q) return files;
    return files.filter((f) => f.path.toLowerCase().includes(q));
  }, [files, fileQuery]);

  const fileDirty = selectedFile !== null && fileContent !== savedFileContent;
  const boardDirty = docDraft !== savedDocContent;
  const diffLines = diffText ? diffText.split("\n") : [];

  return (
    <aside className="inspector">
      <div className="inspector-tabs">
        <button className={tab === "diff" ? "active" : ""} onClick={() => setTab("diff")}>
          Changes {statusFiles.length > 0 && <span className="pill-count">{statusFiles.length}</span>}
        </button>
        <button className={tab === "files" ? "active" : ""} onClick={() => setTab("files")}>
          Files
        </button>
        <button className={tab === "board" ? "active" : ""} onClick={() => setTab("board")}>
          Board
        </button>
        <div className="inspector-tab-actions ml-auto">
          <button
            type="button"
            className="icon-btn"
            onClick={() => {
              if (tab === "diff") refreshDiff();
              if (tab === "files") refreshFiles();
              if (tab === "board") refreshBoard();
            }}
            title="Refresh"
            aria-label="Refresh inspector"
          >
            <RefreshCw size={15} />
          </button>
          {onClose && (
            <button
              type="button"
              className="icon-btn"
              onClick={onClose}
              title="Close panel"
              aria-label="Close changes panel"
            >
              <X size={17} />
            </button>
          )}
        </div>
      </div>

      {gitFeedback && <div className="inspector-banner">{gitFeedback}</div>}

      {tab === "diff" && (
        <div className="inspector-body">
          {!worktree ? (
            <div className="muted-empty">No workspace open.</div>
          ) : (
            <>
              <div className="diff-meta-bar">
                <span className="mono">{worktree.branch}</span>
                {!worktree.is_main && (
                  <button className="btn-sm btn-secondary" onClick={handleMerge}>
                    <GitMerge size={13} /> Merge
                  </button>
                )}
              </div>

              {statusFiles.length > 0 && (
                <div className="commit-box">
                  <input
                    className="input-sm"
                    placeholder="Commit message…"
                    value={commitMsg}
                    onChange={(e) => setCommitMsg(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") handleCommit();
                    }}
                  />
                  <button
                    className="btn-sm btn-primary"
                    onClick={handleCommit}
                    disabled={!commitMsg.trim()}
                  >
                    <GitCommit size={13} /> Commit
                  </button>
                </div>
              )}

              {diffLines.length === 0 ? (
                <div className="muted-empty">
                  No uncommitted changes yet.
                </div>
              ) : (
                <div className="diff-view">
                  {diffLines.map((line, idx) => {
                    const cls =
                      line.startsWith("+") && !line.startsWith("+++")
                        ? "add"
                        : line.startsWith("-") && !line.startsWith("---")
                        ? "del"
                        : line.startsWith("@@")
                        ? "hunk"
                        : line.startsWith("diff --git")
                        ? "file"
                        : "";
                    return (
                      <div key={idx}>
                        <div
                          className={`diff-line ${cls}`}
                          onClick={() => setSelectedLine({ idx, text: line })}
                          title="Tap to comment and send to agent"
                        >
                          <span className="diff-ln">{idx + 1}</span>
                          <span className="diff-code">{line || " "}</span>
                        </div>
                        {selectedLine?.idx === idx && (
                          <div className="inline-comment-box">
                            <input
                              className="input-sm"
                              placeholder="Review note for agent…"
                              value={inlineComment}
                              onChange={(e) => setInlineComment(e.target.value)}
                              autoFocus
                            />
                            <button
                              className="btn-sm btn-primary"
                              onClick={() => {
                                const note = inlineComment.trim() || "Please review this line.";
                                onQuoteToAgent(
                                  `Regarding diff line ${idx + 1}:\n\`\`\`diff\n${line}\n\`\`\`\n${note}`
                                );
                                setInlineComment("");
                                setSelectedLine(null);
                              }}
                            >
                              <MessageSquarePlus size={13} /> Send
                            </button>
                          </div>
                        )}
                      </div>
                    );
                  })}
                </div>
              )}
            </>
          )}
        </div>
      )}

      {tab === "files" && (
        <div className="inspector-body files-split">
          <div className="file-search-bar">
            <Search size={13} className="muted-icon" />
            <input
              className="file-search-input"
              placeholder="Filter files…"
              value={fileQuery}
              onChange={(e) => setFileQuery(e.target.value)}
            />
          </div>
          <div className="file-list">
            {filteredFiles.length === 0 ? (
              <div className="muted-empty">No matching files.</div>
            ) : (
              filteredFiles.map((f) => (
                <button
                  key={f.path}
                  className={`file-row ${selectedFile === f.path ? "active" : ""}`}
                  onClick={() => handleOpenFile(f)}
                >
                  {f.is_dir ? <Folder size={13} /> : <FileCode2 size={13} />}
                  <span className="mono truncate">{f.path}</span>
                </button>
              ))
            )}
          </div>
          {selectedFile && (
            <div className="file-editor">
              <div className="file-editor-head">
                <span className="mono truncate">{selectedFile}</span>
                <button className="btn-sm btn-primary" onClick={handleSaveFile}>
                  {fileDirty && <span className="dirty-dot" aria-label="Unsaved changes" />}
                  <Save size={13} /> {fileDirty ? "Save*" : "Save"}
                </button>
              </div>
              <textarea
                className="code-textarea"
                value={fileContent}
                onChange={(e) => setFileContent(e.target.value)}
                spellCheck={false}
              />
            </div>
          )}
        </div>
      )}

      {tab === "board" && (
        <div className="inspector-body board-panel">
          <div className="board-doc-tabs">
            <div className="board-doc-list">
              {docs.map((d) => (
                <button
                  key={d.name}
                  className={`doc-tab ${activeDoc === d.name ? "active" : ""}`}
                  onClick={() => {
                    setActiveDoc(d.name);
                    setDocDraft(d.content);
                    setSavedDocContent(d.content);
                  }}
                >
                  {d.name}
                </button>
              ))}
            </div>
            <div className="segmented board-mode-toggle">
              <button
                type="button"
                className={boardMode === "preview" ? "active" : ""}
                onClick={() => setBoardMode("preview")}
                title="Preview formatted Markdown"
              >
                <Eye size={12} /> Preview
              </button>
              <button
                type="button"
                className={boardMode === "edit" ? "active" : ""}
                onClick={() => setBoardMode("edit")}
                title="Edit raw Markdown"
              >
                <Pencil size={12} /> Edit
              </button>
            </div>
          </div>
          {boardMode === "preview" ? (
            <div className="board-preview">
              <MarkdownBody text={docDraft || "_No content yet. Switch to Edit to add context._"} />
            </div>
          ) : (
            <textarea
              className="code-textarea board-textarea"
              value={docDraft}
              onChange={(e) => setDocDraft(e.target.value)}
              placeholder="Shared project context visible to all connected agents…"
            />
          )}
          <div className="board-footer">
            <span className="muted-label">
              {boardSavedMsg || (boardDirty ? "Unsaved changes" : "Stored in .prabu/context/")}
            </span>
            <button className="btn-sm btn-primary" onClick={handleSaveBoard}>
              <Save size={13} /> {boardDirty ? `Save* ${activeDoc}` : `Save ${activeDoc}`}
            </button>
          </div>
        </div>
      )}
    </aside>
  );
};
