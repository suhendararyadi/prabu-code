import { useEffect, useRef } from "react";
import { WsMessage, wsUrl } from "../api/client";

/** One connection for as long as the app is open. It is made again, with growing waits, when it ends. */
export function useEventSocket(onMessage: (message: WsMessage) => void, onReconnect: () => void) {
  const handlers = useRef({ onMessage, onReconnect });
  handlers.current = { onMessage, onReconnect };

  useEffect(() => {
    let ws: WebSocket | null = null;
    let timer: number | undefined;
    let alive = true;
    let backoffMs = 500;
    let hasConnectedOnce = false;

    const connect = () => {
      if (!alive) return;
      ws = new WebSocket(wsUrl("/ws/events"));
      ws.onopen = () => {
        backoffMs = 500;
        if (hasConnectedOnce) handlers.current.onReconnect();
        hasConnectedOnce = true;
      };
      ws.onmessage = (e) => {
        try {
          handlers.current.onMessage(JSON.parse(e.data) as WsMessage);
        } catch {
          // ignore malformed frame
        }
      };
      ws.onclose = () => {
        if (!alive) return;
        timer = window.setTimeout(connect, backoffMs);
        backoffMs = Math.min(backoffMs * 2, 5000);
      };
    };

    connect();
    return () => {
      alive = false;
      window.clearTimeout(timer);
      ws?.close();
    };
  }, []);
}
