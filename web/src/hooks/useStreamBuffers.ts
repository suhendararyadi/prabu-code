import { useCallback, useEffect, useRef, useState } from "react";

interface StreamBuffer {
  text: string;
  thinking: string;
}

/** Text that is still being written, per session. Parts are added once per frame. */
export function useStreamBuffers() {
  const [streamBuffers, setStreamBuffers] = useState<Record<string, StreamBuffer>>({});
  const pendingRef = useRef<Record<string, StreamBuffer>>({});
  const frameRef = useRef<number | null>(null);

  useEffect(
    () => () => {
      if (frameRef.current !== null) window.cancelAnimationFrame(frameRef.current);
      frameRef.current = null;
    },
    []
  );

  const addDelta = useCallback((sessionId: string, kind: keyof StreamBuffer, delta: string) => {
    const flush = () => {
      frameRef.current = null;
      const queued = pendingRef.current;
      pendingRef.current = {};
      setStreamBuffers((prev) => {
        const next = { ...prev };
        for (const [id, add] of Object.entries(queued)) {
          const cur = next[id] || { text: "", thinking: "" };
          next[id] = { text: cur.text + add.text, thinking: cur.thinking + add.thinking };
        }
        return next;
      });
    };
    const cur = pendingRef.current[sessionId] || { text: "", thinking: "" };
    pendingRef.current[sessionId] = { ...cur, [kind]: cur[kind] + delta };
    if (frameRef.current === null) frameRef.current = window.requestAnimationFrame(flush);
  }, []);

  /** The finished message has arrived and takes the place of its parts. */
  const finishPart = useCallback((sessionId: string, kind: keyof StreamBuffer) => {
    const pending = pendingRef.current[sessionId];
    if (pending) pendingRef.current[sessionId] = { ...pending, [kind]: "" };
    setStreamBuffers((prev) => {
      const cur = prev[sessionId];
      return cur ? { ...prev, [sessionId]: { ...cur, [kind]: "" } } : prev;
    });
  }, []);

  const dropStream = useCallback((sessionId: string) => {
    delete pendingRef.current[sessionId];
    setStreamBuffers((prev) => {
      if (!prev[sessionId]) return prev;
      const next = { ...prev };
      delete next[sessionId];
      return next;
    });
  }, []);

  const startStream = useCallback((sessionId: string) => {
    setStreamBuffers((prev) => ({ ...prev, [sessionId]: { text: "", thinking: "" } }));
  }, []);

  return { streamBuffers, addDelta, finishPart, dropStream, startStream };
}
