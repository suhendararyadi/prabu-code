import React, { useEffect, useState } from "react";
import { AgentKind, api, OptionList } from "../api/client";

interface ModelSelectProps {
  agentKind: AgentKind;
  provider: string;
  projectId: string;
  value: string;
  onChange: (model: string) => void;
  /** What an empty value stands for. */
  emptyLabel?: string;
}

/** A model field for forms: the engine's own list, or free text without one. */
export const ModelSelect: React.FC<ModelSelectProps> = ({
  agentKind,
  provider,
  projectId,
  value,
  onChange,
  emptyLabel = "Default model",
}) => {
  const [models, setModels] = useState<OptionList | null>(null);
  useEffect(() => {
    let current = true;
    setModels(null);
    if (agentKind === "pty_terminal") return;
    api
      .getNewChatOptions({ agent_kind: agentKind, provider, project_id: projectId })
      .then((o) => current && setModels(o.model))
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [agentKind, provider, projectId]);

  if (!models) {
    return (
      <input
        className="mono"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={emptyLabel}
      />
    );
  }
  const known = models.choices.filter((c) => c.value);
  return (
    <select value={value} onChange={(e) => onChange(e.target.value)}>
      <option value="">{emptyLabel}</option>
      {value && !known.some((c) => c.value === value) && <option value={value}>{value}</option>}
      {known.map((c) => (
        <option key={c.value} value={c.value}>
          {c.name}
        </option>
      ))}
    </select>
  );
};
