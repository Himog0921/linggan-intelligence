import { useCallback, useEffect, useLayoutEffect, useRef, type RefObject } from 'react';
import { useBlocker } from 'react-router';

export type RouteBlocker = ReturnType<typeof useBlocker>;

/** Data-router route leave guard mounted only inside `createBrowserRouter` / `createMemoryRouter`. */
export function RouteLeaveBlocker({
  when,
  bypassRef,
  onBlocked,
}: {
  when: boolean;
  bypassRef: RefObject<boolean>;
  onBlocked: (blocker: RouteBlocker | null) => void;
}) {
  const whenRef = useRef(when);
  useLayoutEffect(() => {
    whenRef.current = when;
  }, [when]);
  const shouldBlock = useCallback(
    ({
      currentLocation,
      nextLocation,
    }: {
      currentLocation: { pathname: string; search: string };
      nextLocation: { pathname: string; search: string };
    }) =>
      whenRef.current &&
      !bypassRef.current &&
      (currentLocation.pathname !== nextLocation.pathname ||
        currentLocation.search !== nextLocation.search),
    [bypassRef],
  );
  const blocker = useBlocker(shouldBlock);
  useEffect(() => {
    onBlocked(blocker.state === 'blocked' ? blocker : null);
  }, [blocker, onBlocked]);
  useEffect(() => {
    if (!when && blocker.state === 'blocked') blocker.reset();
  }, [when, blocker]);
  useEffect(() => () => onBlocked(null), [onBlocked]);
  return null;
}
