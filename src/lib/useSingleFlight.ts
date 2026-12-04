import { useCallback, useRef } from "react";

/**
 * One run at a time (2026-12-02): a second Enter or click while the first save is still running
 * does nothing, so a fast double press never saves twice. It always calls the latest `fn`.
 */
export function useSingleFlight<A extends unknown[], R>(fn: (...args: A) => Promise<R>): (...args: A) => Promise<R | undefined> {
  const latest = useRef(fn);
  latest.current = fn;
  const running = useRef(false);
  return useCallback(async (...args: A) => {
    if (running.current) return undefined;
    running.current = true;
    try {
      return await latest.current(...args);
    } finally {
      running.current = false;
    }
  }, []);
}
