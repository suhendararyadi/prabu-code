import { AgentKind, agentLabel, Session } from "../api/client";
import { defaultConfigForKind } from "../api/engines";

export function dedupeSessions(list: Session[]): Session[] {
  const seen = new Map<string, Session>();
  const order: string[] = [];
  for (const s of list) {
    const prev = seen.get(s.id);
    if (!prev) {
      order.push(s.id);
      seen.set(s.id, s);
    } else {
      const winner = s.updated_at >= prev.updated_at ? s : prev;
      seen.set(s.id, {
        ...winner,
        pty_id: winner.pty_id ?? prev.pty_id ?? s.pty_id ?? null,
      });
    }
  }
  return order.map((id) => seen.get(id)!);
}

export function upsertSession(prev: Session[], incoming: Session): Session[] {
  const list = dedupeSessions(prev);
  const idx = list.findIndex((s) => s.id === incoming.id);
  if (idx >= 0) {
    const cur = list[idx];
    const winner = incoming.updated_at >= cur.updated_at ? incoming : cur;
    const merged: Session = {
      ...winner,
      pty_id: winner.pty_id ?? cur.pty_id ?? incoming.pty_id ?? null,
    };
    const next = [...list];
    next[idx] = merged;
    return next;
  }
  return [incoming, ...list];
}

export function deriveQuickTitle(prompt: string, kind: AgentKind): string {
  const firstLine = prompt.split("\n").map((l) => l.trim()).find(Boolean) || "";
  if (!firstLine) return agentLabel(kind);
  return firstLine.length > 40 ? `${firstLine.slice(0, 39)}…` : firstLine;
}

export function quickConfigFor(kind: AgentKind): { provider: string; command?: string } {
  const cfg = defaultConfigForKind(kind);
  return { provider: cfg.provider, command: cfg.command || undefined };
}
