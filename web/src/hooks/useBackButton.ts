import { useCallback, useEffect, useRef } from "react";

type Closer = () => boolean;

/**
 * The back button of Android closes what lies on top. Each closer returns whether it closed
 * something, and only the first that did counts.
 */
export function useBackButton(closers: Closer[]) {
  const latest = useRef(closers);
  latest.current = closers;
  useEffect(() => {
    window.__prabuHandleBack = () => latest.current.some((close) => close());
    return () => {
      delete window.__prabuHandleBack;
    };
  }, []);
}

/** For panes that know themselves what they have open. */
export function useOverlayCloser(): [Closer, (closer: Closer | null) => void] {
  const ref = useRef<Closer | null>(null);
  const close = useCallback(() => ref.current?.() ?? false, []);
  const register = useCallback((closer: Closer | null) => {
    ref.current = closer;
  }, []);
  return [close, register];
}
