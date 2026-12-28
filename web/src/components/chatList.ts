import { AgentKind, Session } from "../api/client";
import { shortAgentName } from "../api/engines";

export type ChatFilter = "all" | "active" | "unread" | AgentKind;

export interface ChatRow {
  session: Session;
  depth: number;
}

const MAX_DEPTH = 3;

/**
 * The chats to list, last used first. Workers are below the chat that started them,
 * unless a search or filter picks chats out of that order.
 */
export function chatRows(
  sessions: Session[],
  filter: ChatFilter,
  search: string,
  branchOf: (session: Session) => string
): ChatRow[] {
  const byId = new Map(sessions.map((s) => [s.id, s]));
  const newest = [...byId.values()].sort((a, b) => time(b.updated_at) - time(a.updated_at));
  const words = search.toLowerCase().split(/\s+/).filter(Boolean);
  if (filter !== "all" || words.length > 0) {
    return newest
      .filter((s) => matches(s, filter))
      .filter((s) => {
        const text = `${s.title} ${shortAgentName(s.agent_kind)} ${branchOf(s)}`.toLowerCase();
        return words.every((word) => text.includes(word));
      })
      .map((session) => ({ session, depth: 0 }));
  }

  const workers = new Map<string, Session[]>();
  const roots: Session[] = [];
  for (const s of newest) {
    const parent = s.parent_session_id;
    if (parent && byId.has(parent)) workers.set(parent, [...(workers.get(parent) ?? []), s]);
    else roots.push(s);
  }
  // A chat moves up with its workers.
  const lastUsed = (s: Session): number =>
    Math.max(time(s.updated_at), ...(workers.get(s.id) ?? []).map(lastUsed));
  const rows: ChatRow[] = [];
  const add = (session: Session, depth: number) => {
    rows.push({ session, depth });
    for (const worker of workers.get(session.id) ?? []) add(worker, Math.min(depth + 1, MAX_DEPTH));
  };
  roots.sort((a, b) => lastUsed(b) - lastUsed(a)).forEach((s) => add(s, 0));
  return rows;
}

function matches(session: Session, filter: ChatFilter): boolean {
  switch (filter) {
    case "all":
      return true;
    case "active":
      return session.status === "working" || session.status === "blocked";
    case "unread":
      return session.unread;
    default:
      return session.agent_kind === filter;
  }
}

function time(iso: string): number {
  return Date.parse(iso) || 0;
}

/** "now", "5m", "3h", "2d", and the date after a week. */
export function shortTime(iso: string, now: number): string {
  const minutes = Math.floor((now - time(iso)) / 60_000);
  if (minutes < 1) return "now";
  if (minutes < 60) return `${minutes}m`;
  if (minutes < 24 * 60) return `${Math.floor(minutes / 60)}h`;
  if (minutes < 7 * 24 * 60) return `${Math.floor(minutes / (24 * 60))}d`;
  return new Date(iso).toLocaleDateString(undefined, { day: "numeric", month: "short" });
}
