import { createElement, lazy, Suspense, useState, type ComponentType, type ReactNode } from 'react';

// A rejected React.lazy type stays rejected. Keep it for the lifetime of this
// panel only. Retrying the enclosing error boundary mounts a fresh loader.
export function lazyPanel<P extends object>(
  load: () => Promise<{ default: ComponentType<P> }>,
  fallback: ReactNode,
) {
  return function LazyPanel(props: P) {
    const [View] = useState(() => lazy(load));
    return createElement(Suspense, { fallback }, createElement(View, props));
  };
}
