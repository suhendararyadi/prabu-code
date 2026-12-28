import { useCallback, useEffect, useRef, useState } from "react";
import { AgentKind, api, EngineOptions, OptionChoice, OptionList, Session } from "../api/client";

interface Target {
  session: Session | null;
  /** The engine of the next chat, used while there is no session. */
  agentKind: AgentKind;
  projectId: string | null;
  enabled: boolean;
  onError: (message: string) => void;
}

/** What can be chosen for the open chat, or for the next one. */
export function useEngineOptions({ session, agentKind, projectId, enabled, onError }: Target) {
  const [options, setOptions] = useState<EngineOptions | null>(null);
  const [loading, setLoading] = useState(false);
  // The daemon keeps no mode for a chat that does not exist yet.
  const [nextMode, setNextMode] = useState<string | null>(null);
  const latest = useRef(0);

  const sessionId = session?.id ?? null;
  const target = sessionId ?? `new:${agentKind}`;
  const isWorking = session?.status === "working" || session?.status === "blocked";
  const kind = session?.agent_kind ?? agentKind;
  const active = enabled && kind !== "pty_terminal";

  const run = useCallback(async (request: () => Promise<EngineOptions>) => {
    const id = ++latest.current;
    setLoading(true);
    try {
      const reply = await request();
      if (id === latest.current) setOptions(reply);
      return true;
    } catch (e: unknown) {
      if (id === latest.current) onErrorRef.current(e instanceof Error ? e.message : "Failed to read options");
      return false;
    } finally {
      if (id === latest.current) setLoading(false);
    }
  }, []);
  const onErrorRef = useRef(onError);
  onErrorRef.current = onError;

  const load = useCallback(
    (refresh = false) =>
      run(() =>
        sessionId
          ? api.getSessionOptions(sessionId, refresh)
          : api.getNewChatOptions({ agent_kind: agentKind, project_id: projectId ?? "", refresh })
      ),
    [run, sessionId, agentKind, projectId]
  );

  useEffect(() => {
    latest.current++;
    setOptions(null);
    setNextMode(null);
    setLoading(false);
  }, [target]);

  // Agents can change their own mode during a turn, so look again when it ends.
  useEffect(() => {
    if (active) void load();
  }, [active, load, isWorking]);

  const choose = async (option: string, value: string) => {
    if (!sessionId && option === "mode") {
      setNextMode(value);
      return;
    }
    const before = options;
    setOptions((prev) => prev && withCurrent(prev, option, value));
    const saved = await run(() =>
      sessionId
        ? api.setSessionOption(sessionId, option, value)
        : api.setNewChatOption({
            agent_kind: agentKind,
            provider: options?.provider?.current ?? "",
            option,
            value,
          })
    );
    if (!saved) setOptions(before);
  };

  const shown = options && !sessionId && nextMode ? withCurrent(options, "mode", nextMode) : options;
  return { options: shown, loading, choose, refresh: () => load(true), nextMode };
}

function withCurrent(options: EngineOptions, option: string, value: string): EngineOptions {
  const change = (list: OptionList | null) => list && { ...list, current: value };
  switch (option) {
    case "provider":
    case "model":
    case "effort":
    case "mode":
      return { ...options, [option]: change(options[option]) };
    default:
      return { ...options, other: options.other.map((l) => (l.id === option ? change(l)! : l)) };
  }
}

export function currentChoice(list: OptionList | null | undefined): OptionChoice | undefined {
  return list?.choices.find((c) => c.value === list.current);
}

/** "OpenCode / Big Pickle" becomes "Big Pickle". */
export function shortModelName(choice: OptionChoice): string {
  return (choice.label || choice.name).split(" / ").pop() || choice.name;
}

const MAIN_LIMIT = 7;

/** The model that `choice` stands for, when that is the engine's default. */
function namedModel(list: OptionList, choice: OptionChoice): OptionChoice | undefined {
  return list.choices.find((c) => c.value && !c.more && !choice.value && c.name === choice.label);
}

/** The row to mark as chosen among the main models. */
export function chosenMainModel(list: OptionList): OptionChoice | undefined {
  const chosen = currentChoice(list);
  return chosen && (namedModel(list, chosen) ?? chosen);
}

/** The models to show first, always including the chosen one. */
export function mainModels(list: OptionList): OptionChoice[] {
  // A default that is also listed by name would show the same model twice.
  const main = list.choices.filter((c) => !c.more && !namedModel(list, c));
  const first = main.length > MAIN_LIMIT ? main.slice(0, MAIN_LIMIT - 1) : main;
  const chosen = chosenMainModel(list);
  return chosen && !first.includes(chosen) ? [...first, chosen] : first;
}
