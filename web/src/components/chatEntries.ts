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

function summarizeToolArgs(args: Record<string, unknown>): string {
  const raw =
    args.file_path ??
    args.path ??
    args.command ??
    args.query ??
    args.pattern ??
    args.url ??
    args.title ??
    args.goal ??
    "";
  if (typeof raw === "string" && raw.trim()) {
    const s = raw.trim().replace(/\s+/g, " ");
    return s.length > 56 ? `${s.slice(0, 54)}…` : s;
  }
  if (Array.isArray(args.locations) && args.locations.length > 0) {
    const first = args.locations[0];
    if (first && typeof first === "object" && "path" in first && typeof first.path === "string") {
      const p = first.path.trim();
      return p.length > 56 ? `${p.slice(0, 54)}…` : p;
    }
  }
  return "";
}

export function formatToolInputPreview(args: Record<string, unknown>): string {
  const keys = Object.keys(args || {});
  if (keys.length === 0) return "";
  if (keys.length === 1 && keys[0] === "command" && typeof args.command === "string") {
    return args.command;
  }
  return JSON.stringify(args, null, 2);
}

function basenameLike(raw: string): string {
  const clean = raw.replace(/\\/g, "/").replace(/\/+$/, "");
  if (!clean.includes("/")) return clean;
  const parts = clean.split("/").filter(Boolean);
  return parts[parts.length - 1] || clean;
}

type ToolCategory = "read" | "edit" | "cmd" | "search" | "other";

export function humanizeTool(step: ToolStep): {
  verb: string;
  activeVerb: string;
  target: string;
  category: ToolCategory;
} {
  const name = (step.toolName || "").trim();
  const low = name.toLowerCase();
  const rawHint = summarizeToolArgs(step.args || {});

  let verb = name.replace(/[_-]+/g, " ").trim() || "Action";
  let activeVerb = verb;
  let category: ToolCategory = "other";

  if (
    low.includes("read_file") ||
    low === "read" ||
    low.includes("view_file") ||
    low.includes("cat_file")
  ) {
    verb = "Read file";
    activeVerb = "Reading file";
    category = "read";
  } else if (
    low.includes("edit") ||
    low.includes("write") ||
    low.includes("patch") ||
    low.includes("str_replace") ||
    low.includes("create_file") ||
    low.includes("replace_file")
  ) {
    verb = "Edited file";
    activeVerb = "Editing file";
    category = "edit";
  } else if (
    low.includes("bash") ||
    low.includes("shell") ||
    low.includes("execute") ||
    low.includes("run_command") ||
    low === "exec" ||
    low === "command"
  ) {
    verb = "Ran command";
    activeVerb = "Running command";
    category = "cmd";
  } else if (
    low.includes("grep") ||
    low.includes("glob") ||
    low.includes("search") ||
    low.includes("find") ||
    low.includes("list_files") ||
    low === "rg" ||
    low === "ls"
  ) {
    verb = "Searched files";
    activeVerb = "Searching files";
    category = "search";
  } else if (
    low.startsWith("prabu_") ||
    low.includes("handoff") ||
    low.includes("spawn") ||
    low.includes("board")
  ) {
    verb = "Workspace action";
    activeVerb = "Updating workspace";
    category = "other";
  } else if (verb.length > 0) {
    verb = verb.charAt(0).toUpperCase() + verb.slice(1);
    activeVerb = verb;
  }

  let target = rawHint;
  if ((category === "read" || category === "edit") && rawHint) {
    target = basenameLike(rawHint);
  } else if (category === "cmd" && rawHint.length > 44) {
    target = `${rawHint.slice(0, 42)}…`;
  }

  return { verb, activeVerb, target, category };
}

const SUMMARY: Record<ToolCategory, (count: number) => string> = {
  read: (n) => `read ${n} file${n > 1 ? "s" : ""}`,
  edit: (n) => `edited ${n} file${n > 1 ? "s" : ""}`,
  cmd: (n) => `ran ${n} command${n > 1 ? "s" : ""}`,
  search: (n) => `searched ${n} time${n > 1 ? "s" : ""}`,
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
    const path = step.args.file_path ?? step.args.path;
    const countsFiles = category === "read" || category === "edit";
    const item = countsFiles && typeof path === "string" ? path : step.id;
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
