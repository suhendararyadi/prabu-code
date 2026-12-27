import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowRightLeft,
  Columns2,
  FileCode2,
  FolderGit2,
  GitFork,
  Globe,
  MessageSquare,
  Search,
  Settings,
  SquarePen,
  SunMoon,
  TerminalSquare,
  X,
} from "lucide-react";
import { FileEntry, Project, Session } from "../api/client";

interface PaletteItem {
  id: string;
  group: "Actions" | "Sessions" | "Projects" | "Files";
  label: string;
  meta?: string;
  icon: React.ReactNode;
  run: () => void;
}

interface CommandPaletteProps {
  open: boolean;
  projects: Project[];
  sessions: Session[];
  files: FileEntry[];
  canSplit: boolean;
  splitMode: boolean;
  onClose: () => void;
  onNewChat: () => void;
  onSelectProject: (id: string) => void;
  onSelectSession: (s: Session) => void;
  onOpenFile: (path: string) => void;
  onOpenTerminal: () => void;
  onOpenPreview: () => void;
  onToggleSplit: () => void;
  onOpenHandoff: () => void;
  onOpenSpawn: () => void;
  onOpenSettings: () => void;
  onToggleTheme: () => void;
}

export const CommandPalette: React.FC<CommandPaletteProps> = ({
  open,
  projects,
  sessions,
  files,
  canSplit,
  splitMode,
  onClose,
  onNewChat,
  onSelectProject,
  onSelectSession,
  onOpenFile,
  onOpenTerminal,
  onOpenPreview,
  onToggleSplit,
  onOpenHandoff,
  onOpenSpawn,
  onOpenSettings,
  onToggleTheme,
}) => {
  const [query, setQuery] = useState("");
  const [activeIdx, setActiveIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (open) {
      setQuery("");
      setActiveIdx(0);
      window.setTimeout(() => inputRef.current?.focus(), 20);
    }
  }, [open]);

  const items = useMemo<PaletteItem[]>(() => {
    const q = query.trim().toLowerCase();
    const match = (s: string) => !q || s.toLowerCase().includes(q);

    const rawActions: PaletteItem[] = [
      { id: "act-new", group: "Actions", label: "New Chat", meta: "Create fresh session", icon: <SquarePen size={15} />, run: onNewChat },
      { id: "act-term", group: "Actions", label: "Open Terminal", meta: "Interactive PTY / TUI", icon: <TerminalSquare size={15} />, run: onOpenTerminal },
      { id: "act-prev", group: "Actions", label: "Live Preview", meta: "Dev server & Design Mode", icon: <Globe size={15} />, run: onOpenPreview },
      ...(canSplit
        ? [
            {
              id: "act-split",
              group: "Actions" as const,
              label: splitMode ? "Exit Split View" : "Toggle Split View",
              meta: "Chat + Terminal / Preview",
              icon: <Columns2 size={15} />,
              run: onToggleSplit,
            },
          ]
        : []),
      { id: "act-handoff", group: "Actions", label: "Handoff Session", meta: "Transfer to another engine", icon: <ArrowRightLeft size={15} />, run: onOpenHandoff },
      { id: "act-spawn", group: "Actions", label: "Spawn Worker", meta: "Parallel child session", icon: <GitFork size={15} />, run: onOpenSpawn },
      { id: "act-settings", group: "Actions", label: "Settings", meta: "Engines, keys, runtime & OTA", icon: <Settings size={15} />, run: onOpenSettings },
      { id: "act-theme", group: "Actions", label: "Toggle Theme", meta: "Light / Dark appearance", icon: <SunMoon size={15} />, run: onToggleTheme },
    ];
    const actions = rawActions.filter((a) => match(`${a.label} ${a.meta || ""}`));

    const sessItems: PaletteItem[] = sessions
      .filter((s) => match(`${s.title} ${s.agent_kind} ${s.provider}`))
      .slice(0, 12)
      .map((s) => ({
        id: `sess-${s.id}`,
        group: "Sessions",
        label: s.title,
        meta: s.provider,
        icon: <MessageSquare size={15} />,
        run: () => onSelectSession(s),
      }));

    const projItems: PaletteItem[] = projects
      .filter((p) => match(`${p.name} ${p.root_path}`))
      .slice(0, 8)
      .map((p) => ({
        id: `proj-${p.id}`,
        group: "Projects",
        label: p.name,
        meta: p.root_path,
        icon: <FolderGit2 size={15} />,
        run: () => onSelectProject(p.id),
      }));

    const fileItems: PaletteItem[] = files
      .filter((f) => !f.is_dir && match(f.path))
      .slice(0, 16)
      .map((f) => ({
        id: `file-${f.path}`,
        group: "Files",
        label: f.name,
        meta: f.path,
        icon: <FileCode2 size={15} />,
        run: () => onOpenFile(f.path),
      }));

    return [...actions, ...sessItems, ...projItems, ...fileItems];
  }, [
    query,
    projects,
    sessions,
    files,
    canSplit,
    splitMode,
    onNewChat,
    onSelectProject,
    onSelectSession,
    onOpenFile,
    onOpenTerminal,
    onOpenPreview,
    onToggleSplit,
    onOpenHandoff,
    onOpenSpawn,
    onOpenSettings,
    onToggleTheme,
  ]);

  useEffect(() => {
    if (activeIdx >= items.length) {
      setActiveIdx(0);
    }
  }, [items.length, activeIdx]);

  if (!open) return null;

  const execItem = (item: PaletteItem) => {
    onClose();
    item.run();
  };

  return (
    <div className="modal-backdrop palette-backdrop" onClick={onClose}>
      <div className="palette-card" onClick={(e) => e.stopPropagation()} role="dialog" aria-label="Command palette">
        <div className="palette-input-row">
          <Search size={16} className="muted-icon" />
          <input
            ref={inputRef}
            className="palette-input"
            placeholder="Jump to session, project, file, or action…"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setActiveIdx(0);
            }}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setActiveIdx((i) => Math.min(i + 1, Math.max(0, items.length - 1)));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setActiveIdx((i) => Math.max(0, i - 1));
              } else if (e.key === "Enter" && items[activeIdx]) {
                e.preventDefault();
                execItem(items[activeIdx]);
              } else if (e.key === "Escape") {
                e.preventDefault();
                onClose();
              }
            }}
          />
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close palette">
            <X size={16} />
          </button>
        </div>

        <div className="palette-list">
          {items.length === 0 ? (
            <div className="muted-empty">No matching commands or files.</div>
          ) : (
            items.map((item, idx) => (
              <button
                key={item.id}
                type="button"
                className={`palette-row ${idx === activeIdx ? "active" : ""}`}
                onMouseEnter={() => setActiveIdx(idx)}
                onClick={() => execItem(item)}
              >
                <span className="palette-icon">{item.icon}</span>
                <span className="palette-label truncate">{item.label}</span>
                <span className="palette-meta truncate">{item.meta || item.group}</span>
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
