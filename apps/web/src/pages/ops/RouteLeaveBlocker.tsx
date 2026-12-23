import { useEffect } from 'react';
import { useBlocker } from 'react-router';

export type RouteBlocker = ReturnType<typeof useBlocker>;

/** Data-router route leave guard mounted only inside `createBrowserRouter` / `createMemoryRouter`. */
export function RouteLeaveBlocker({
  when,
  onBlocked,
}: {
  when: boolean;
  onBlocked: (blocker: RouteBlocker | null) => void;
}) {
  const blocker = useBlocker(
    ({ currentLocation, nextLocation }) =>
      when &&
      (currentLocation.pathname !== nextLocation.pathname ||
        currentLocation.search !== nextLocation.search),
  );
  useEffect(() => {
    onBlocked(blocker.state === 'blocked' ? blocker : null);
  }, [blocker, onBlocked]);
  useEffect(() => {
    if (!when && blocker.state === 'blocked') blocker.reset();
  }, [when, blocker]);
  useEffect(() => () => onBlocked(null), [onBlocked]);
  return null;
}
