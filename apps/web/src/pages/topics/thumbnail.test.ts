import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createTopicEngine } from "./engine";
import { topicDomain, topicProgress, topicSnapshot, topicWork, jsonResponse } from "./topicTestFixture";
import { beginThumbnails } from "./thumbnail";

const preload = vi.hoisted(() => vi.fn());
vi.mock("react-dom", async original => ({ ...await original<typeof import("react-dom")>(), preload }));
const work = (name: string, index = 0) => ({
  ...topicWork(index),
  media: { cover: { localAssetUrl: "/api/local/media/original", thumbnailUrl: name } },
});
function summary() {
  const rows = [work("/api/local/derivative/first")];
  return { ...topicSnapshot(rows), materialPage: { complete: true, returned: 1, limit: 12 } };
}

beforeEach(() => {
  window.history.replaceState(null, "", "/topics");
  sessionStorage.clear();
  preload.mockClear();
});
afterEach(() => {
  vi.unstubAllGlobals();
  window.history.replaceState(null, "", "/");
  sessionStorage.clear();
});

it("only schedules the first page of allowed local thumbnails, never the fallback originals", () => {
  beginThumbnails([work("https://example.invalid/api/local/media/no"), work("/api/other"), ...Array.from({length:14}, (_,i) => work("/api/local/derivative/"+i,i))]);
  expect(preload).toHaveBeenCalledTimes(10);
  expect(preload.mock.calls.map(([path])=>path)).toEqual(Array.from({length:10},(_,i)=>location.origin+"/api/local/derivative/"+i));
});

it.each(["current", "denied", "wrong domain", "malformed", "disposed", "unselected"] as const)(
  "limits thumbnail work to an accepted current summary (%s)", async state => {
    const value = summary();
    if (state === "wrong domain") value.scope.domainRef = "other";
    if (state === "unselected") history.replaceState(null, "", "/topics?tab=patterns");
    const engine = createTopicEngine();
    const read = vi.fn(async (path: string) => {
      if (path.includes("/runs?")) return jsonResponse(topicProgress());
      if (state === "denied") return jsonResponse({code:"denied"},403);
      if (state === "malformed") return jsonResponse({...value,topics:null});
      return jsonResponse(value);
    });
    vi.stubGlobal("fetch", read);
    const session = engine.activate(topicDomain);
    if (state === "disposed") engine.dispose();
    await session;
    expect(read.mock.calls.filter(([path])=>path.includes("/runs?"))).toHaveLength(1);
    if (state === "current") {
      expect(preload).toHaveBeenCalledExactlyOnceWith(location.origin+"/api/local/derivative/first",{as:"image"});
    } else expect(preload).not.toHaveBeenCalled();
    engine.dispose();
  },
);
