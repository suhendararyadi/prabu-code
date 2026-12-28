import { CanonicalEvent } from "../api/client";

export interface ToolStep {
  kind: "tool";
  id: string;
  callId: string;
  toolName: string;
  args: Record<string, unknown>;
  output: string;
  isError: boolean;
  hasResult: boolean;
}

export interface ThinkingStep {
  kind: "thinking";
  id: string;
  text: string;
}

export type ActivityStep = ToolStep | ThinkingStep;

type EventEntry = { kind: "event"; event: CanonicalEvent };
type AssistantEntry = { kind: "assistant"; id: string; text: string };
type Entry = EventEntry | AssistantEntry | ActivityStep;

/** What the chat shows: messages, notices, and everything the agent did between them. */
export type ChatEntry =
  | EventEntry
  | AssistantEntry
  | { kind: "activity"; id: string; steps: ActivityStep[] };

export function chatEntries(events: CanonicalEvent[]): ChatEntry[] {
  const out: ChatEntry[] = [];
  for (const entry of coalesceEvents(events)) {
    if (entry.kind === "event" || entry.kind === "assistant") {
      out.push(entry);
      continue;
    }
    const prev = out[out.length - 1];
    if (prev?.kind === "activity") prev.steps.push(entry);
    else out.push({ kind: "activity", id: `activity_${entry.id}`, steps: [entry] });
  }
  return out;
}

function coalesceEvents(events: CanonicalEvent[]): Entry[] {
  const out: Entry[] = [];
  const toolByCallId = new Map<string, ToolStep>();

  for (const ev of events) {
    if (ev.payload.type === "assistant_message") {
      const prev = out[out.length - 1];
      if (prev && prev.kind === "assistant") {
        prev.text += ev.payload.text;
      } else {
        out.push({ kind: "assistant", id: ev.id, text: ev.payload.text });
      }
      continue;
    }

    if (ev.payload.type === "thinking") {
      const prev = out[out.length - 1];
      if (prev && prev.kind === "thinking") {
        prev.text += (prev.text.endsWith("\n") ? "" : "\n") + ev.payload.text;
      } else {
        out.push({ kind: "thinking", id: ev.id, text: ev.payload.text });
      }
      continue;
    }

    if (ev.payload.type === "tool_call") {
      const callId = ev.payload.call_id || ev.id;
      const incomingArgs = (ev.payload.args || {}) as Record<string, unknown>;
      const existing = toolByCallId.get(callId);
      if (existing) {
        if (isGenericToolLabel(existing.toolName) || !isGenericToolLabel(ev.payload.tool_name)) {
          existing.toolName = ev.payload.tool_name || existing.toolName;
        }
        if (Object.keys(incomingArgs).length > 0) {
          existing.args = { ...existing.args, ...incomingArgs };
        }
      } else {
        const item: ToolStep = {
          kind: "tool",
          id: ev.id,
          callId,
          toolName: ev.payload.tool_name || "tool",
          args: incomingArgs,
          output: "",
          isError: false,
          hasResult: false,
        };
        toolByCallId.set(callId, item);
        out.push(item);
      }
      continue;
    }

    if (ev.payload.type === "tool_result") {
      const callId = ev.payload.call_id || ev.id;
      const existing = toolByCallId.get(callId);
      if (existing) {
        if (
          ev.payload.tool_name &&
          (isGenericToolLabel(existing.toolName) || !isGenericToolLabel(ev.payload.tool_name))
        ) {
          existing.toolName = ev.payload.tool_name;
        }
        existing.output = ev.payload.output || "";
        existing.isError = !!ev.payload.is_error;
        existing.hasResult = true;
      } else {
        const item: ToolStep = {
          kind: "tool",
          id: ev.id,
          callId,
          toolName: ev.payload.tool_name || "tool",
          args: {},
          output: ev.payload.output || "",
          isError: !!ev.payload.is_error,
          hasResult: true,
        };
        toolByCallId.set(callId, item);
        out.push(item);
      }
      continue;
    }

    out.push({ kind: "event", event: ev });
  }

  return out;
}

function isGenericToolLabel(label: string): boolean {
  const low = (label || "").trim().toLowerCase();
  return (
    !low ||
    low === "tool" ||
    low === "execute" ||
    low === "read" ||
    low === "edit" ||
    low === "other" ||
    low === "search" ||
    low === "think" ||
    low === "fetch" ||
    low === "acp_tool"
  );
}

function text(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

function firstText(args: Record<string, unknown>, ...names: string[]): string {
  return names.map((name) => text(args[name])).find(Boolean) ?? "";
}

// Engines name the same input differently: Claude, OpenCode and AGY, in that order.
const commandOf = (args: Record<string, unknown>) => firstText(args, "command", "CommandLine");

function pathOf(args: Record<string, unknown>): string {
  const path = firstText(args, "file_path", "path", "filePath", "Path");
  if (path || !Array.isArray(args.locations)) return path;
  return text((args.locations[0] as { path?: unknown } | undefined)?.path);
}

export function formatToolInputPreview(args: Record<string, unknown>): string {
  if (Object.keys(args).length === 0) return "";
  return commandOf(args) || JSON.stringify(args, null, 2);
}

function fileName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

type ToolCategory = "read" | "edit" | "cmd" | "search" | "web" | "other";

interface ToolWords {
  verb: string;
  activeVerb: string;
  target: string;
  category: ToolCategory;
}

export function humanizeTool({ toolName, args }: ToolStep): ToolWords {
  const words = (category: ToolCategory, verb: string, activeVerb: string, target: string) => ({
    category,
    verb,
    activeVerb,
    target: target.replace(/\s+/g, " "),
  });
  const low = toolName.trim().toLowerCase();
  const has = (...parts: string[]) => parts.some((part) => low.includes(part));
  const command = commandOf(args);
  const path = pathOf(args);
  const about = firstText(args, "description", "toolSummary", "title", "goal");

  const mcpTool = low.startsWith("mcp__") ? toolName.split("__").pop() : text(args.ToolName);
  if (mcpTool) return words("other", "Used", "Using", mcpTool.replace(/[_-]+/g, " "));

  if (command || has("bash", "shell", "run_command") || ["exec", "execute", "command"].includes(low)) {
    return words("cmd", "Ran command", "Running command", about || command);
  }
  if (has("websearch", "web_search")) {
    return words("search", "Searched the web", "Searching the web", firstText(args, "query"));
  }
  if (has("webfetch", "web_fetch") || low === "fetch") {
    return words("web", "Opened web page", "Opening web page", firstText(args, "url") || about);
  }
  if (low === "toolsearch") return words("other", "Loaded tools", "Loading tools", "");
  if (low === "skill") return words("other", "Used skill", "Using skill", firstText(args, "skill", "name"));
  if (low === "agent" || low === "task") return words("other", "Ran agent", "Running agent", about);
  if (has("todo")) return words("other", "Updated tasks", "Updating tasks", "");
  if (has("edit", "write", "patch", "str_replace", "create_file", "replace_file")) {
    return words("edit", "Edited file", "Editing file", fileName(path) || about);
  }
  // AGY calls a tool that reads by the file it opens, such as "File main.go".
  if (low === "read" || has("read_file", "view_file", "cat_file") || (path && low.startsWith("file "))) {
    return words("read", "Read file", "Reading file", fileName(path) || about);
  }
  if (has("grep", "glob", "search", "find", "list_files") || low === "rg" || low === "ls") {
    return words("search", "Searched files", "Searching files", firstText(args, "pattern", "query") || path || about);
  }
  if (low.startsWith("prabu_")) return words("other", "Used", "Using", toolName.replace(/[_-]+/g, " "));

  const name = toolName.replace(/[_-]+/g, " ").trim() || "Action";
  const verb = name.charAt(0).toUpperCase() + name.slice(1);
  return words("other", verb, verb, about || path || firstText(args, "query", "url", "pattern"));
}

const SUMMARY: Record<ToolCategory, (count: number) => string> = {
  read: (n) => `read ${n} file${n > 1 ? "s" : ""}`,
  edit: (n) => `edited ${n} file${n > 1 ? "s" : ""}`,
  cmd: (n) => `ran ${n} command${n > 1 ? "s" : ""}`,
  search: (n) => `searched ${n} time${n > 1 ? "s" : ""}`,
  web: (n) => `opened ${n} web page${n > 1 ? "s" : ""}`,
  other: (n) => `used ${n} tool${n > 1 ? "s" : ""}`,
};

/** One line for a group of steps. Only the group that is `live` can still be running. */
export function summarizeActivity(steps: ActivityStep[], live: boolean) {
  const tools = steps.filter((s): s is ToolStep => s.kind === "tool");
  const failed = tools.filter((s) => s.isError).length;
  const running = live ? [...tools].reverse().find((s) => !s.hasResult) : undefined;
  if (tools.length === 0) return { title: "Thought process", target: "", running: false, failed };
  if (running || tools.length === 1) {
    const { verb, activeVerb, target } = humanizeTool(running ?? tools[0]);
    return { title: running ? `${activeVerb}…` : verb, target, running: !!running, failed };
  }

  const found = new Map<ToolCategory, Set<string>>();
  for (const step of tools) {
    const { category } = humanizeTool(step);
    // The same file read or edited twice is still one file.
    const path = category === "read" || category === "edit" ? pathOf(step.args) : "";
    const item = path || step.id;
    found.set(category, (found.get(category) ?? new Set()).add(item));
  }
  const title = [...found].map(([category, { size }]) => SUMMARY[category](size)).join(", ");
  return { title: title.charAt(0).toUpperCase() + title.slice(1), target: "", running: false, failed };
}

const IMAGE_LINE = /^\[Attached image: ([^\]\n]+)\](?:\n|$)/;

/** Splits a sent message into its attached images and what was typed. */
export function splitMessage(message: string): { images: string[]; text: string } {
  const images: string[] = [];
  let text = message;
  for (let m = text.match(IMAGE_LINE); m; m = text.match(IMAGE_LINE)) {
    images.push(m[1]);
    text = text.slice(m[0].length);
  }
  return { images, text };
}

export function joinMessage(images: string[], text: string): string {
  return [...images.map((path) => `[Attached image: ${path}]`), text].filter(Boolean).join("\n");
}
