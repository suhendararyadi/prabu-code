import React, { useState } from "react";
import {
  Check,
  Columns2,
  Globe,
  MoreHorizontal,
  PanelLeft,
  PanelRight,
  Search,
  SquarePen,
  TerminalSquare,
} from "lucide-react";
import { Session } from "../api/client";

const RenameForm: React.FC<{ title: string; onSave: (title: string) => void }> = ({ title, onSave }) => {
  const [draft, setDraft] = useState(title);
  return (
    <form
      className="rename-form"
      onSubmit={(e) => {
        e.preventDefault();
        onSave(draft);
      }}
    >
      <input
        className="rename-input"
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        autoFocus
        onBlur={() => onSave(draft)}
      />
      <button type="submit" className="icon-btn" aria-label="Save title">
        <Check size={15} />
      </button>
    </form>
  );
};

interface AppHeaderProps {
  session: Session | null;
  editingTitle: boolean;
  onRename: (title: string) => void;
  isCompact: boolean;
  isSplit: boolean;
  showSidebar: boolean;
  showInspector: boolean;
  terminalVisible: boolean;
  previewVisible: boolean;
  pendingCount: number;
  changedFilesCount: number;
  onOpenSidebar: () => void;
  onOpenSessionMenu: () => void;
  onOpenPalette: () => void;
  onNewChat: () => void;
  onOpenChat: () => void;
  onOpenTerminal: () => void;
  onOpenPreview: () => void;
  onToggleSplit: () => void;
  onToggleInspector: () => void;
}

export const AppHeader: React.FC<AppHeaderProps> = ({
  session,
  editingTitle,
  onRename,
  isCompact,
  isSplit,
  showSidebar,
  showInspector,
  terminalVisible,
  previewVisible,
  pendingCount,
  changedFilesCount,
  onOpenSidebar,
  onOpenSessionMenu,
  onOpenPalette,
  onNewChat,
  onOpenChat,
  onOpenTerminal,
  onOpenPreview,
  onToggleSplit,
  onToggleInspector,
}) => (
  <header className="workbench-header">
    <div className="header-left-wrap">
      {(!showSidebar || isCompact) && (
        <button
          type="button"
          className="icon-btn header-icon-btn"
          onClick={onOpenSidebar}
          title="Open menu"
          aria-label="Open navigation drawer"
        >
          <PanelLeft size={19} />
          {pendingCount > 0 && <span className="nav-alert-dot" aria-label="Pending approvals" />}
        </button>
      )}

      <div className="header-title-area">
        {session && editingTitle ? (
          <RenameForm title={session.title} onSave={onRename} />
        ) : session ? (
          <button
            type="button"
            className="session-heading-btn"
            onClick={onOpenSessionMenu}
            title="Session options"
          >
            {(session.status === "working" ||
              session.status === "blocked" ||
              session.status === "error") && (
              <span className={`status-dot status-${session.status}`} />
            )}
            <span className="session-heading">{session.title}</span>
          </button>
        ) : !showSidebar || isCompact ? (
          <span className="header-brand-wordmark">Prabu Code</span>
        ) : null}
      </div>
    </div>

    <div className="header-actions">
      <button
        type="button"
        className="icon-btn header-icon-btn"
        onClick={onOpenPalette}
        title="Search & commands (Ctrl+K)"
        aria-label="Open command palette"
      >
        <Search size={17} />
      </button>

      <button
        type="button"
        className="icon-btn header-icon-btn"
        onClick={onNewChat}
        title="New chat"
        aria-label="New chat"
      >
        <SquarePen size={18} />
      </button>

      <button
        type="button"
        className={`icon-btn header-icon-btn ${terminalVisible ? "active" : ""}`}
        onClick={terminalVisible && !isSplit ? onOpenChat : onOpenTerminal}
        title={terminalVisible && !isSplit ? "Back to chat" : "Open terminal"}
        aria-label={terminalVisible && !isSplit ? "Back to chat" : "Open terminal"}
      >
        <TerminalSquare size={18} />
      </button>

      <button
        type="button"
        className={`icon-btn header-icon-btn ${previewVisible ? "active" : ""}`}
        onClick={previewVisible && !isSplit ? onOpenChat : onOpenPreview}
        title={previewVisible && !isSplit ? "Back to chat" : "Live preview"}
        aria-label={previewVisible && !isSplit ? "Back to chat" : "Open live preview"}
      >
        <Globe size={18} />
      </button>

      {!isCompact && (
        <button
          type="button"
          className={`icon-btn header-icon-btn ${isSplit ? "active" : ""}`}
          onClick={onToggleSplit}
          title={isSplit ? "Exit split view" : "Split view"}
          aria-label={isSplit ? "Exit split view" : "Toggle split view"}
        >
          <Columns2 size={18} />
        </button>
      )}

      <button
        type="button"
        className={`icon-btn header-icon-btn inspector-toggle ${showInspector ? "active" : ""}`}
        onClick={onToggleInspector}
        title="Changes & files"
        aria-label="Toggle changes and files"
      >
        <PanelRight size={18} />
        {changedFilesCount > 0 && !showInspector && (
          <span className="toggle-badge">{changedFilesCount}</span>
        )}
      </button>

      {session && (
        <button
          type="button"
          className="icon-btn header-icon-btn"
          onClick={onOpenSessionMenu}
          title="More actions"
          aria-label="Session actions"
        >
          <MoreHorizontal size={19} />
        </button>
      )}
    </div>
  </header>
);
