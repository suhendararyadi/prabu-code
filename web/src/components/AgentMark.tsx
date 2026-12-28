import React from "react";
import { TerminalSquare } from "lucide-react";
import { AgentKind } from "../api/client";
import { engineSpecForKind, shortAgentName } from "../api/engines";

/** Two letters that stand for an engine in lists. */
export const AgentMark: React.FC<{ kind: AgentKind }> = ({ kind }) => (
  <span className="agent-mark" title={shortAgentName(kind)} aria-label={shortAgentName(kind)}>
    {kind === "pty_terminal" ? (
      <TerminalSquare size={13} />
    ) : (
      engineSpecForKind(kind)?.mark ?? (kind === "direct_llm" ? "Api" : "Acp")
    )}
  </span>
);
