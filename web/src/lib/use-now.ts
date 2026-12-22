import { useEffect, useReducer } from "react";

const MINUTE = 60_000;

/** The time, for texts such as "3 minutes ago". A poll that brings nothing new renders nothing, so
 * whoever shows such a text renders again on its own every minute. */
export function useNow(): Date {
  const [, tick] = useReducer((n: number) => n + 1, 0);
  useEffect(() => {
    const timer = setInterval(tick, MINUTE);
    return () => clearInterval(timer);
  }, []);
  return new Date();
}
