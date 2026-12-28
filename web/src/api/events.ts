import { api, CanonicalEvent } from "./client";

/** Adds events to those already loaded, in order. A newer copy of an event replaces it. */
export function mergeEvents(
  loaded: CanonicalEvent[],
  incoming: CanonicalEvent[]
): CanonicalEvent[] {
  if (incoming.length === 0) return loaded;
  const byId = new Map(loaded.map((ev) => [ev.id, ev]));
  for (const ev of incoming) byId.set(ev.id, ev);
  return [...byId.values()].sort((a, b) => a.seq - b.seq);
}

const PAGE = 500;

/** Everything after `afterSeq`, however much was missed. */
export async function loadNewEvents(
  sessionId: string,
  afterSeq: number
): Promise<CanonicalEvent[]> {
  if (afterSeq <= 0) return api.listEvents(sessionId);
  const events: CanonicalEvent[] = [];
  let last = afterSeq;
  for (;;) {
    const page = await api.listEvents(sessionId, { sinceSeq: last, limit: PAGE });
    events.push(...page);
    if (page.length < PAGE) return events;
    last = page[page.length - 1].seq;
  }
}
