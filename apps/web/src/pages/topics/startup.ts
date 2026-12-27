import { requestJson } from "../../shared/api";
import * as d from "../../shared/decode";
import { TOPICS_PATH } from "../../app/pages";

export const contextUrl = "/api/local/topic-map/context";
export function context(value: unknown) {
  return d.decode(value, (root) => ({
    defaultDomainRef:
      d.field(root, "defaultDomainRef") === null
        ? null
        : d.str(root, "defaultDomainRef"),
    domains: d.list(root, "domains", (domain) => ({
      domainRef: d.str(domain, "domainRef"),
      name: d.str(domain, "name"),
      status: d.str(domain, "status"),
      targetCount: d.num(domain, "targetCount"),
      sampleCount:
        d.field(domain, "sampleCount") === null
          ? null
          : d.num(domain, "sampleCount"),
    })),
  }));
}

export type TopicStartup = {
  take: (path: string, signal: AbortSignal) => Promise<unknown> | undefined;
  dispose: () => void;
};

// Only the first document navigation can overlap the route's JS/CSS with data.
// Restored scope, URL filters and all later visits remain owned by the engine.
function plainEntry() {
  if (location.pathname !== TOPICS_PATH || location.search || location.hash) return false;
  try {
    return sessionStorage.getItem("linggan.topic-map.view") === null;
  } catch {
    return false;
  }
}

export function beginTopics(request: Request): TopicStartup | null {
  if (request.signal.aborted || request.url !== location.href || !plainEntry()) return null;
  const pending = new Map<string, { result: Promise<unknown>; owner: AbortController }>();
  const navigation = new AbortController();
  function dispose() {
    navigation.abort();
    pending.clear();
    window.removeEventListener("pagehide", dispose);
    request.signal.removeEventListener("abort", dispose);
  }
  request.signal.addEventListener("abort", dispose, { once: true });
  window.addEventListener("pagehide", dispose, { once: true });
  function start(path: string) {
    const owner = new AbortController();
    const signal = AbortSignal.any([owner.signal, navigation.signal]);
    const result = requestJson(path, { signal });
    // A network error may precede the route chunk. Hand the original rejection
    // to the component's normal error boundary without launching a retry.
    void result.catch(() => {});
    pending.set(path, { result, owner });
    return result;
  }
  void start(contextUrl).then(value => {
    if (navigation.signal.aborted || !plainEntry()) return;
    const domain = context(value).defaultDomainRef;
    if (!domain) return;
    start("/api/local/topic-map/summary?" + new URLSearchParams({
      domainRef: domain, referenceWindowDays: "30",
    }));
    start("/api/local/topic-research/runs?domainRef=" + encodeURIComponent(domain));
  }).catch(() => {});
  return {
    dispose,
    take(path, signal) {
      if (navigation.signal.aborted || request.url !== location.href || !plainEntry()) return;
      const entry = pending.get(path);
      if (!entry) return;
      pending.delete(path);
      signal.addEventListener("abort", () => entry.owner.abort(), { once: true });
      return entry.result;
    },
  };
}

// React Router starts the lazy route's assets before its loader runs. Dispatch
// the same document's context first, then hand ownership to that loader once.
export function beginInitialTopics() {
  const url = location.href;
  let pending = beginTopics(new Request(url));
  return (request: Request) => {
    const first = pending;
    pending = null;
    if (!first) return null;
    if (request.signal.aborted || request.url !== url || location.href !== url || !plainEntry()) {
      first.dispose();
      return null;
    }
    request.signal.addEventListener("abort", first.dispose, { once: true });
    return first;
  };
}
