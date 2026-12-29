import React from "react";
import { ArrowRightLeft, GitFork, Pencil, Plus, TerminalSquare, Trash2 } from "lucide-react";
import { agentLabel, Session } from "../api/client";
import { BottomSheet, SheetOptionRow } from "./BottomSheet";

interface SessionMenuProps {
  open: boolean;
  session: Session | null;
  branch?: string;
  inTerminal: boolean;
  onClose: () => void;
  onOpenChat: () => void;
  onOpenTerminal: () => void;
  onHandoff: () => void;
  onSpawn: () => void;
  onRename: () => void;
  onNewSession: () => void;
  onDelete: (id: string) => void;
}

export const SessionMenu: React.FC<SessionMenuProps> = ({
  open,
  session,
  branch,
  inTerminal,
  onClose,
  onOpenChat,
  onOpenTerminal,
  onHandoff,
  onSpawn,
  onRename,
  onNewSession,
  onDelete,
}) => {
  const choose = (action: () => void) => () => {
    onClose();
    action();
  };
  return (
    <BottomSheet
      open={open && !!session}
      title={session?.title || "Session"}
      subtitle={session ? `${agentLabel(session.agent_kind)}${branch ? ` · ${branch}` : ""}` : undefined}
      onClose={onClose}
    >
      <SheetOptionRow
        icon={<TerminalSquare size={18} />}
        label={inTerminal ? "Switch to Chat" : "Open Terminal TUI"}
        description="Keep the same session context"
        onClick={choose(inTerminal ? onOpenChat : onOpenTerminal)}
      />
      <SheetOptionRow
        icon={<ArrowRightLeft size={18} />}
        label="Handoff to another agent"
        description="Continue this task in a different CLI"
        onClick={choose(onHandoff)}
      />
      <SheetOptionRow
        icon={<GitFork size={18} />}
        label="Spawn worker"
        description="Create a linked child session"
        onClick={choose(onSpawn)}
      />
      <SheetOptionRow icon={<Pencil size={18} />} label="Rename chat" onClick={choose(onRename)} />
      <SheetOptionRow
        icon={<Plus size={18} />}
        label="Advanced new session"
        description="Choose worktree, command, or SSH runtime"
        onClick={choose(onNewSession)}
      />
      <SheetOptionRow
        icon={<Trash2 size={18} />}
        label="Delete chat"
        danger
        onClick={() => {
          if (session) onDelete(session.id);
        }}
      />
    </BottomSheet>
  );
};
