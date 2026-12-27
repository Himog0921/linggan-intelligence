import { businessSettingsFixture } from '../settings/aiSettingsFixture.test-support';
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, useLocation } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { TopicsPage } from "./TopicsPage";
import {
  jsonResponse,
  topicContext,
  topicDomain,
  topicProgress,
  topicRef,
  topicSnapshot,
  topicWork,
} from "./topicTestFixture";
function RouteLocation() { const location = useLocation(); return <output aria-label="测试当前路径">{location.pathname + location.search}</output>; }
function page() {
  return render(
    <MemoryRouter>
      <QueryClientProvider
        client={
          new QueryClient({
            defaultOptions: { queries: { retry: false, gcTime: 0 } },
          })
        }
      >
        <TopicsPage /><RouteLocation />
      </QueryClientProvider>
    </MemoryRouter>,
  );
}
function defaultRead(path: string) {
  if (path.includes("/comment-assignments?")) return { domainRef: topicDomain, items: [] };
  if (path === "/api/local/ai-settings") return businessSettingsFixture();
  if (path.includes("/context")) return topicContext;
  if (path.includes("topic-research")) return topicProgress();
  if (path.includes("/comments"))
    return { items: [], total: 0, nextCursor: null };
  return topicSnapshot();
}
function pendingResponse() {
  let resolve!: (value: Response) => void;
  const pending = new Promise<Response>((done) => {
    resolve = done;
  });
  return { pending, resolve };
}
beforeEach(() => {
  sessionStorage.clear();
  window.history.replaceState(
    null,
    "",
    `/topics?tm=1&domainRef=${topicDomain}`,
  );
  Object.defineProperty(HTMLDialogElement.prototype, "showModal", {
    configurable: true,
    value: function (this: HTMLDialogElement) {
      this.setAttribute("open", "");
    },
  });
  Object.defineProperty(HTMLElement.prototype, "scrollTo", {
    configurable: true,
    value: vi.fn(),
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});
describe("Topic React interaction and lifetime", () => {
  it.each(["compare", "identity", "matrix", "saved"])("弹窗读取失败后按原范围重试并展示结果 %s", async kind => {
    window.history.replaceState(null, "", `/topics?tm=1&domainRef=${topicDomain}&platform=xhs&windowDays=30`);
    const reads: string[] = [];
    vi.stubGlobal("fetch", vi.fn(async (path: string) => {
      if (path.startsWith("/api/local/topic-map?")) {
        reads.push(path);
        if (reads.length === 1) return jsonResponse({ error: "unavailable" }, 503);
      }
      return jsonResponse(defaultRead(path));
    }));
    page();
    await screen.findByRole("button", { name: "合成材料 0" });
    if (kind === "compare") {
      await userEvent.click(screen.getByRole("button", { name: "结构与表现" }));
      await userEvent.click(screen.getByText("分布与比较", { exact: true }));
      await userEvent.click(await screen.findByRole("checkbox", { name: "比较合成主题" }));
    }
    await userEvent.click(document.querySelector<HTMLButtonElement>(`[data-action="${kind}"]:not([disabled])`)!);
    const dialog = within(await screen.findByRole("dialog"));
    const retry = await dialog.findByRole("button", { name: "重试" });
    expect(reads).toHaveLength(1);
    await userEvent.click(retry);
    expect(reads).toHaveLength(2);
    expect(reads[1]).toBe(reads[0]);
    const params = new URL(reads[1]!, window.location.origin).searchParams;
    expect(params.get("domainRef")).toBe(topicDomain);
    expect(params.get("topicRef")).toBeNull();
    const scoped = kind === "compare" || kind === "matrix";
    expect(params.get("platform")).toBe(scoped ? "xhs" : null);
    expect(params.get("windowDays")).toBe(scoped ? "30" : null);
    if (kind === "matrix") expect(await dialog.findByText("全部细分主题")).toBeInTheDocument();
    else if (kind === "saved") expect(await dialog.findByLabelText("查找备选")).toBeVisible();
    else expect(await dialog.findByRole("heading", { name: kind === "compare" ? "合成主题" : "指定我方账号" })).toBeVisible();
    expect(dialog.queryByRole("button", { name: "重试" })).toBeNull();
  });

  it("保留原作分项失败提示和单篇讨论的刷新范围", async () => {
    const reads: string[] = [];
    vi.stubGlobal("fetch", vi.fn(async (path: string) => {
      reads.push(path);
      if (path.includes("/work-resources/") && !path.includes("/comments"))
        return jsonResponse({ error: "unavailable" }, 503);
      if (path.includes("/topic-map/collection?") || path.includes("/topic-map/search?"))
        return jsonResponse({ error: "unavailable" }, 503);
      return jsonResponse(defaultRead(path));
    }));
    page();
    await screen.findByRole("button", { name: "合成材料 0" });
    const reader = document.querySelector<HTMLButtonElement>(`[data-action="reader"][data-id="${topicWork().workRef}"]`);
    expect(reader).toBeTruthy();
    fireEvent.click(reader!);
    const dialog = within(await screen.findByRole("dialog"));
    expect(await dialog.findByText(/原文读取未成功/)).toBeVisible();
    expect(reads.some(path => path.includes(`/work-resources/${topicWork().workRef}/comments?`))).toBe(true);
    await userEvent.click(dialog.getByRole("button", { name: "深入看这篇的讨论" }));
    expect(await dialog.findByText(/部分进度读取未成功/)).toBeVisible();
    const progressReads = () => reads.filter(path => /topic-map\/(collection|search)\?/.test(path));
    const first = progressReads();
    expect(first).toHaveLength(2);
    expect(dialog.getByText("现有受控采集目标")).toBeVisible();
    await userEvent.click(dialog.getByRole("button", { name: "刷新真实进度" }));
    await waitFor(() => expect(progressReads()).toEqual([...first, ...first]));
    expect(dialog.getByText("现有受控采集目标")).toBeVisible();
  });

  it("opens an unmatched candidate with its supporting unit, source excerpt and work", async () => {
    const snapshot = topicSnapshot();
    const work = snapshot.works[0]!;
    const evidence = [{ fragmentId: "source-fragment", start: 0, end: 4 }];
    const payload = {
      ...snapshot,
      works: [{ ...work, research: {
        readable: true, state: "available", authorSourceState: "available", commentSourceState: "source_unavailable",
        resultRef: null, output: { discussions: [], scenes: [], responseMatches: [], angles: [], productOpportunities: [], limitations: [] },
        fragments: [{
          fragmentId: "source-fragment", text: "合成引文", field: "body", start: 0, end: 4
        }],
      } }, ...snapshot.works.slice(1)],
      candidates: [{ domainRef: topicDomain, label: "课间休息如何安排", workRefs: [work.workRef],
        authorCount: 1, unitCount: 1, supports: [{ workRef: work.workRef, unitId: "u1",
          statement: "作者讨论课间安排", reason: "现有议题未涵盖课间", evidence }] }],
    };
    vi.stubGlobal("fetch", vi.fn(async (path: string) => {
      const body = defaultRead(path);
      return jsonResponse("candidates" in body ? payload : body);
    }));
    page();
    await userEvent.click(await screen.findByRole("button", {name: "候选议题"}));
    expect(await screen.findByText("课间休息如何安排")).toBeInTheDocument();
    await userEvent.click(screen.getByText("查看作品依据"));
    expect(screen.getByText("合成引文")).toBeVisible();
    expect(screen.getByText("作者讨论课间安排")).toBeVisible();
    expect(screen.getByText("现有议题未涵盖课间")).toBeVisible();
    expect(screen.getByRole("button", {name: work.title!})).toHaveAttribute("data-id", work.workRef);
  });
  it("keeps overview/journey switching in the content header and the evidence histogram above material", async () => {
    vi.stubGlobal("fetch", vi.fn(async (path: string) => jsonResponse(defaultRead(path))));
    page();
    await screen.findByRole("button", { name: "合成材料 0" });
    const views = screen.getByRole("group", { name: "主题图谱视图" });
    expect(views.closest("#topic-map-root")).not.toBeNull();
    expect(within(views).getByRole("button", { name: "主题概览" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.queryByText("领域结构")).not.toBeInTheDocument();
    const band = screen.getByLabelText("主题概览与样本表现");
    expect(within(band).getByLabelText("基础概览指标")).toBeInTheDocument();
    expect(within(band).getByLabelText("已观察内容点赞分布")).toBeInTheDocument();
    expect(screen.queryByLabelText("主题处理与运营状态")).not.toBeInTheDocument();
    expect(screen.queryByText("材料准备", { exact: true })).not.toBeInTheDocument();
    expect(screen.queryByText("内容理解", { exact: true })).not.toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "当前范围处理进度" })).not.toBeInTheDocument();
    const region = document.querySelector("#topic-map-root");
    expect(region?.querySelector(".lgi-tm-material-insights")).toBeNull();
    await userEvent.click(within(views).getByRole("button", { name: "用户生命旅程" }));
    await waitFor(() => expect(document.querySelector("#topic-map-root")).toHaveAttribute("data-view", "journey"));
    // 视图切换会重挂内容树，旧节点已分离，按当前树重新取一次。
    const journeyViews = screen.getByRole("group", { name: "主题图谱视图" });
    expect(within(journeyViews).getByRole("button", { name: "用户生命旅程" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByLabelText("主题概览与样本表现")).toBeInTheDocument();
    expect(screen.getByRole("searchbox", { name: "查找材料与方向" })).toBeInTheDocument();
    await userEvent.click(within(journeyViews).getByRole("button", { name: "主题概览" }));
    await waitFor(() => expect(document.querySelector("#topic-map-root")).toHaveAttribute("data-view", "overview"));
  });
  it("uses the lightweight domain counts and complete summary on a selected-topic link", async () => {
    window.history.replaceState(null, "", `/topics?tm=1&domainRef=${topicDomain}&topicRef=${topicRef}`);
    const selectedSnapshot = topicSnapshot();
    selectedSnapshot.scope.topicRef = topicRef;
    selectedSnapshot.materialPage = { limit: 12, returned: 2, complete: true };
    const fetcher = vi.fn(async (path: string) => jsonResponse(
      path.includes("/scope-counts?")
        ? { domainRef: topicDomain, totalWorkCount: 80, unclassifiedWorkCount: 45 }
        : path.includes("/summary?")
          ? selectedSnapshot
        : defaultRead(path),
    ));
    vi.stubGlobal("fetch", fetcher);
    page();
    await screen.findByRole("heading", { name: "合成主题" });
    const tree = within(screen.getByLabelText("稳定主题结构"));
    expect(await tree.findByText("80")).toBeInTheDocument();
    expect(tree.getByText("45")).toBeInTheDocument();
    expect(screen.getByLabelText("基础概览指标")).toHaveTextContent("占全部方向 2.5%");
    expect(await screen.findByRole("button", { name: "合成材料 1" })).toBeInTheDocument();
    const topicReads = fetcher.mock.calls.map(([path]) => path).filter(
      (path) => /\/(scope-counts|summary|overview)\?/.test(path),
    );
    expect(topicReads).toEqual([
      `/api/local/topic-map/scope-counts?domainRef=${topicDomain}&referenceWindowDays=30`,
      `/api/local/topic-map/summary?domainRef=${topicDomain}&topicRef=${topicRef}&referenceWindowDays=30`,
    ]);
  });
  it("keeps keyboard focus on a topic when its children collapse and expand", async () => {
    const snapshot = topicSnapshot();
    const [parent] = snapshot.topics;
    if (!parent) throw Error("synthetic parent topic is missing");
    snapshot.topics.push({
      ...parent,
      topicRef: "20000000-0000-4000-8000-000000000002",
      canonicalKey: "synthetic-child-topic",
      displayName: "合成子主题",
      parentTopicRef: topicRef,
    });
    vi.stubGlobal("fetch", vi.fn(async (path: string) => jsonResponse(
      path.includes("/summary?") || path.includes("/overview?") ? snapshot : defaultRead(path),
    )));
    page();
    await screen.findByRole("button", { name: "合成子主题" });
    const tree = screen.getByLabelText("稳定主题结构");
    within(tree).getByRole("button", { name: "合成主题" }).focus();
    await userEvent.keyboard("{ArrowLeft}");
    const collapsed = screen.getByLabelText("稳定主题结构");
    expect(within(collapsed).queryByRole("button", { name: "合成子主题" })).not.toBeInTheDocument();
    expect(within(collapsed).getByRole("button", { name: "合成主题" })).toHaveFocus();
    await userEvent.keyboard("{ArrowRight}");
    const expanded = screen.getByLabelText("稳定主题结构");
    expect(within(expanded).getByRole("button", { name: "合成子主题" })).toBeInTheDocument();
    expect(within(expanded).getByRole("button", { name: "合成主题" })).toHaveFocus();
  });
  it("keeps complete statistics during staged material loading and edits search text", async () => {
    const full = pendingResponse();
    const summary = topicSnapshot();
    summary.works = summary.works.slice(0, 1);
    summary.scope.loadedWorkCount = 1;
    summary.materialPage = { limit: 12, returned: 1, complete: false };
    vi.stubGlobal(
      "fetch",
      vi.fn((path: string) =>
        path.includes("/overview?")
          ? full.pending
          : Promise.resolve(
              jsonResponse(
                path.includes("/directions?") ? {revision:0,publishedRevision:null,totalWorks:2,topics:[],authors:[],draft:{directions:[],benchmarkAuthors:[]},published:null} : path.includes("/directions/runs?") ? {runs:[]} : path.includes("/summary?") ? summary : defaultRead(path),
              ),
            ),
      ),
    );
    page();
    expect(
      await screen.findByText(/正在载入其余材料与讨论/),
    ).toBeInTheDocument();
    expect(screen.getByLabelText("基础概览指标")).toHaveTextContent("2");
    await userEvent.click(screen.getByRole("button",{name:"查看运营方向"}));
    await screen.findByText(/方向清单待确认/);
    full.resolve(jsonResponse(topicSnapshot()));
    await waitFor(() =>
      expect(
        screen.queryByText(/正在载入其余材料与讨论/),
      ).not.toBeInTheDocument(),
    );
    expect(screen.getByRole("region",{name:"运营方向"})).toBeInTheDocument();
    const input = screen.getByRole("searchbox", { name: "查找材料与方向" });
    await userEvent.type(input, "材料 1");
    expect(input).toHaveValue("材料 1");
    await userEvent.type(input, "{Enter}");
    expect(new URL(window.location.href).searchParams.get("query")).toBe(
      "材料 1",
    );
    expect(
      screen.queryByRole("button", { name: "合成材料 0" }),
    ).not.toBeInTheDocument();
  });
  it("loads one material batch at a time until a full-scope search needs the overview", async () => {
    const all = topicSnapshot(Array.from({ length: 13 }, (_, index) => topicWork(index)));
    const first = { ...all, works: all.works.slice(0, 12),
      scope: { ...all.scope, loadedWorkCount: 12, materialsVersion: "synthetic-material-version" },
      materialPage: { limit: 12, returned: 12, complete: false } };
    const fetcher = vi.fn(async (path: string) => jsonResponse(
      path.endsWith("/commands") ? { action: "saveAlternative", revision: 1, persistedAt: all.scope.asOf,
        receiptRef: "50000000-0000-4000-8000-000000000001", subjectRef: "60000000-0000-4000-8000-000000000001" } :
        path.includes("/summary?") ? first :
        path.includes("/materials/") ? { domainRef: topicDomain, works: all.works.slice(12), nextCursor: null } :
          path.includes("/overview?") ? all : defaultRead(path),
    ));
    vi.stubGlobal("fetch", fetcher);
    page();
    const next = await screen.findByRole("button", { name: "读取下一批材料" });
    expect(screen.getByLabelText("基础概览指标")).toHaveTextContent("13");
    expect(fetcher.mock.calls.some(([path]) => path.includes("/overview?"))).toBe(false);
    await userEvent.click(next);
    await screen.findByRole("button", { name: "合成材料 12" });
    expect(fetcher.mock.calls.filter(([path]) => path.includes("/materials/"))).toHaveLength(1);
    expect(fetcher.mock.calls.some(([path]) => path.includes("/overview?"))).toBe(false);
    const save = document.querySelector<HTMLButtonElement>(`[data-action="manual-save"][data-id="${topicWork(12).workRef}"]`);
    if (!save) throw new Error("second batch save action is missing");
    await userEvent.click(save);
    await userEvent.type(screen.getByRole("textbox", { name: "切入角度" }), "合成角度");
    await userEvent.type(screen.getByRole("textbox", { name: "这篇要回答的问题" }), "合成问题");
    await userEvent.click(screen.getByRole("button", { name: "保存到我的备选" }));
    await screen.findByText(/已保存 · 回执/);
    expect(fetcher.mock.calls.filter(([path]) => path.includes("/summary?"))).toHaveLength(1);
    const close = document.querySelector<HTMLButtonElement>('dialog [data-action="dialog-close"]');
    if (!close) throw new Error("saved alternative dialog could not close");
    await userEvent.click(close);
    expect(screen.getByRole("button", { name: "合成材料 12" })).toBeVisible();
    const input = screen.getByRole("searchbox", { name: "查找材料与方向" });
    await userEvent.type(input, "材料 12{Enter}");
    await waitFor(() => expect(fetcher.mock.calls.filter(([path]) => path.includes("/overview?"))).toHaveLength(1));
    expect(await screen.findByRole("button", { name: "合成材料 12" })).toBeVisible();
  });
  it("charts known likes beyond the first batch and reads their material only on drill-down", async () => {
    const works = [...Array.from({ length: 12 }, (_, index) => topicWork(index + 1)), { ...topicWork(0), likes: 48, own: true }];
    const all = topicSnapshot(works);
    all.scope.materialsVersion = "synthetic-same-scope";
    const first = {
      ...all,
      scope: { ...all.scope, loadedWorkCount: 12 },
      works: works.slice(0, 12),
      materialPage: { limit: 12, returned: 12, complete: false },
      performanceSamples: { xhs: works.map(({ workRef, likes }) => [workRef, likes]) },
    };
    const fetcher = vi.fn(async (path: string) => jsonResponse(
      path.endsWith("/commands") ? {
        action: "breakout", receiptRef: "50000000-0000-4000-8000-000000000001", subjectRef: works.at(-1)!.workRef,
        revision: 1, persistedAt: all.scope.asOf,
      } : path.includes("/summary?") ? first : path.includes("/overview?") ? all :
        path.includes("/topic-map/evidence?") ? { works: [works.at(-1)!] } :
        path.startsWith("/api/local/work-resources/") && !path.includes("/comments?")
          ? { item: { evidenceFragment: { text: "合成来源文字" } } }
          : defaultRead(path),
    ));
    vi.stubGlobal("fetch", fetcher);
    page();
    const chart = await screen.findByLabelText("已观察内容点赞分布");
    const bar = within(chart).getByRole("button", { name: "21–99赞，1篇，查看作品" });
    expect(fetcher.mock.calls.some(([path]) => path.includes("/overview?"))).toBe(false);
    await userEvent.click(bar);
    const dialog = await screen.findByRole("dialog");
    await userEvent.click(within(dialog).getByRole("button", { name: "合成材料 0" }));
    await userEvent.click(await screen.findByRole("button", { name: "标记我方爆款" }));
    await screen.findByRole("button", { name: "取消我方爆款标记" });
    await userEvent.click(screen.getByRole("button", { name: "人工保留备选" }));
    expect(await screen.findByRole("textbox", { name: "切入角度" })).toBeVisible();
    expect(document.querySelector('[data-action="load-next-materials"]')).toBeInTheDocument();
  });
  it("falls back to the original cover after a thumbnail load error", async () => {
    const work = { ...topicWork(0), media: { cover: {
      localAssetUrl: "/api/local/media/proof-original",
      thumbnailUrl: "/api/local/derivative/proof-thumbnail",
    } } };
    const summary = { ...topicSnapshot([work]), materialPage: { limit: 12, returned: 1, complete: true } };
    vi.stubGlobal("fetch", vi.fn(async (path: string) => jsonResponse(
      path.includes("/summary?") ? summary : defaultRead(path),
    )));
    page();
    const cover = await screen.findByRole("img", { name: "合成材料 0的已取得封面" });
    expect(cover).toHaveAttribute("src", expect.stringContaining("/api/local/derivative/proof-thumbnail"));
    expect(cover).toHaveAttribute("loading", "eager");
    fireEvent.error(cover);
    expect(cover).toHaveAttribute("src", expect.stringContaining("/api/local/media/proof-original"));
    expect(cover).toHaveAttribute("loading", "lazy");
    fireEvent.error(cover);
    expect(cover).not.toBeInTheDocument();
    expect(screen.getByText("封面读取失败", { exact: true })).toBeInTheDocument();
  });
  it("submits the editable manual form once with the exact selected source", async () => {
    const posts: Record<string, unknown>[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (path: string, init?: RequestInit) => {
        if (init?.method === "POST") {
          const body: unknown = JSON.parse(String(init.body));
          if (typeof body !== "object" || body === null) throw Error("body");
          posts.push(body as Record<string, unknown>);
          return jsonResponse({
            receiptRef: "50000000-0000-4000-8000-000000000001",
            action: "saveAlternative",
            subjectRef: "60000000-0000-4000-8000-000000000001",
            revision: 1,
            persistedAt: "2026-10-16T00:00:00Z",
          });
        }
        return jsonResponse(defaultRead(path));
      }),
    );
    page();
    await screen.findByRole("button", { name: "合成材料 0" });
    const trigger = document.querySelector<HTMLButtonElement>(
      `[data-action="manual-save"][data-id="${topicWork().workRef}"]`,
    );
    if (!trigger) throw Error("manual entry");
    await userEvent.click(trigger);
    await userEvent.clear(
      screen.getByRole("textbox", { name: "备选标题 · 可继续打磨" }),
    );
    await userEvent.type(
      screen.getByRole("textbox", { name: "备选标题 · 可继续打磨" }),
      "合成新的备选",
    );
    await userEvent.type(
      screen.getByRole("textbox", { name: "切入角度" }),
      "保留明确来源",
    );
    await userEvent.type(
      screen.getByRole("textbox", { name: "这篇要回答的问题" }),
      "检验边界",
    );
    await userEvent.click(
      screen.getByRole("button", { name: "保存到我的备选" }),
    );
    await screen.findByText(/已保存 · 回执/);
    expect(posts).toHaveLength(1);
    expect(posts[0]).toMatchObject({
      title: "合成新的备选",
      evidenceWorkRefs: [topicWork().workRef],
      domainRef: topicDomain,
    });
  });
  it("closing a judge dialog prevents a late expanded read from reopening it", async () => {
    const expanded = pendingResponse();
    vi.stubGlobal(
      "fetch",
      vi.fn((path: string) =>
        path.startsWith("/api/local/topic-map?")
          ? expanded.pending
          : Promise.resolve(jsonResponse(defaultRead(path))),
      ),
    );
    page();
    await screen.findByRole("button", { name: "合成材料 0" });
    const trigger = document.querySelector<HTMLButtonElement>(
      `[data-action="judge"][data-id="${topicRef}"]`,
    );
    // The content view exposes judgment by selecting its topic first.
    const topic = document.querySelector<HTMLButtonElement>(
      `[data-action="topic"][data-id="${topicRef}"]`,
    );
    if (!topic) throw Error("topic entry");
    if (!trigger) {
      await userEvent.click(topic);
      await waitFor(() =>
        expect(document.querySelector('[data-action="judge"]')).not.toBeNull(),
      );
    }
    const judge = document.querySelector<HTMLButtonElement>(
      '[data-action="judge"]',
    );
    if (!judge) throw Error("judge");
    await userEvent.click(judge);
    await screen.findByRole("heading", { name: "选题判断" });
    await userEvent.click(
      screen.getByRole("button", { name: "关闭对话框，保留研究任务" }),
    );
    expanded.resolve(jsonResponse(topicSnapshot()));
    await waitFor(() => expect(document.querySelector("dialog")).toBeNull());
  });
  it("unmount aborts pending reads", async () => {
    const pending = pendingResponse();
    let signal: AbortSignal | null | undefined;
    vi.stubGlobal(
      "fetch",
      vi.fn((path: string, init?: RequestInit) => {
        if (path.includes("/summary?")) {
          signal = init?.signal;
          return pending.pending;
        }
        return Promise.resolve(jsonResponse(defaultRead(path)));
      }),
    );
    const view = page();
    await waitFor(() => expect(signal).toBeDefined());
    view.unmount();
    expect(signal?.aborted).toBe(true);
    pending.resolve(jsonResponse(topicSnapshot()));
  });
  it("keeps material reading available when research status fails", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (path: string) =>
        path.includes("topic-research")
          ? jsonResponse({ code: "research_unavailable" }, 503)
          : jsonResponse(defaultRead(path)),
      ),
    );
    page();
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "合成材料 0" }),
      ).toBeInTheDocument(),
    );
    expect(await screen.findByRole("button", { name: /归属进度读取失败/ })).toBeInTheDocument();
    expect(screen.queryByText("研究未设置")).not.toBeInTheDocument();
  });
  it("discards an old domain read after popstate even if the transport ignores abort", async () => {
    const old = pendingResponse();
    const otherDomain = "10000000-0000-4000-8000-000000000002";
    let oldSignal: AbortSignal | null | undefined;
    const other = topicSnapshot([topicWork(1)]);
    other.scope.domainRef = otherDomain;
    const domainRow = other.domains[0],
      topicRow = other.topics[0];
    if (!domainRow || !topicRow)
      throw new Error("Synthetic fixture has no scope");
    domainRow.domainRef = otherDomain;
    domainRow.name = "另一个合成领域";
    topicRow.domainRef = otherDomain;
    vi.stubGlobal(
      "fetch",
      vi.fn((path: string, init?: RequestInit) => {
        if (path.includes("/context"))
          return Promise.resolve(
            jsonResponse({
              ...topicContext,
              domains: [
                ...topicContext.domains,
                {
                  ...topicContext.domains[0],
                  domainRef: otherDomain,
                  name: "另一个合成领域",
                },
              ],
            }),
          );
        if (path.includes("topic-research"))
          return Promise.resolve(
            jsonResponse({
              ...topicProgress(),
              domainRef: path.includes(otherDomain) ? otherDomain : topicDomain,
            }),
          );
        if (path.includes(topicDomain)) {
          oldSignal = init?.signal;
          return old.pending;
        }
        return Promise.resolve(jsonResponse(other));
      }),
    );
    page();
    await waitFor(() => expect(oldSignal).toBeDefined());
    await act(async () => {
      window.history.pushState(
        null,
        "",
        `/topics?tm=1&domainRef=${otherDomain}`,
      );
      window.dispatchEvent(new PopStateEvent("popstate"));
    });
    expect(
      await screen.findByRole("button", { name: "合成材料 1" }),
    ).toBeInTheDocument();
    expect(oldSignal?.aborted).toBe(true);
    await act(async () => old.resolve(jsonResponse(topicSnapshot())));
    expect(
      screen.queryByRole("button", { name: "合成材料 0" }),
    ).not.toBeInTheDocument();
    expect(new URL(window.location.href).searchParams.get("domainRef")).toBe(
      otherDomain,
    );
  });
  it("keeps quoted topic names as text and attributes without changing delegated actions", async () => {
    const malicious = '" data-action="research-domain-resume" data-id="other';
    const snapshot = topicSnapshot();
    const row = snapshot.topics[0];
    if (!row) throw new Error("No synthetic topic");
    row.displayName = malicious;
    row.definitionText = malicious;
    vi.stubGlobal(
      "fetch",
      vi.fn(async (path: string) =>
        jsonResponse(
          path.includes("/context")
            ? topicContext
            : path.includes("topic-research")
              ? topicProgress()
              : snapshot,
        ),
      ),
    );
    page();
    await waitFor(() => {
      const buttons = screen.getAllByTitle(malicious).filter(node => node.tagName === "BUTTON");
      expect(buttons.length).toBeGreaterThan(0);
      for (const button of buttons) {
        expect(button).toHaveAttribute("data-action", "topic");
        expect(button).toHaveAttribute("data-id", topicRef);
      }
    });
    expect(document.querySelector('[data-id="other"]')).toBeNull();
  });
  it("disables the explicit save action while its receipt is pending", async () => {
    const submitted = pendingResponse();
    let posts = 0;
    vi.stubGlobal(
      "fetch",
      vi.fn((path: string, init?: RequestInit) => {
        if (init?.method === "POST") {
          posts++;
          return submitted.pending;
        }
        return Promise.resolve(jsonResponse(defaultRead(path)));
      }),
    );
    page();
    await waitFor(() =>
      expect(
        document.querySelector('[data-action="manual-save"]'),
      ).not.toBeNull(),
    );
    const trigger = document.querySelector<HTMLButtonElement>(
      '[data-action="manual-save"]',
    );
    if (!trigger) throw new Error("No manual entry");
    await userEvent.click(trigger);
    await userEvent.type(
      screen.getByRole("textbox", { name: "切入角度" }),
      "明确合成来源",
    );
    await userEvent.type(
      screen.getByRole("textbox", { name: "这篇要回答的问题" }),
      "界定合成范围",
    );
    const submit = screen.getByRole("button", { name: "保存到我的备选" });
    await userEvent.click(submit);
    await waitFor(() => expect(submit).toBeDisabled());
    await userEvent.click(submit);
    expect(posts).toBe(1);
    await act(async () =>
      submitted.resolve(
        jsonResponse({
          receiptRef: "50000000-0000-4000-8000-000000000001",
          action: "saveAlternative",
          subjectRef: "60000000-0000-4000-8000-000000000001",
          revision: 1,
          persistedAt: "2026-10-16T00:00:00Z",
        }),
      ),
    );
    await screen.findByText(/已保存 · 回执/);
  });
  it.each(["pending", "failed"])(
    "keeps historical research reads and centralized settings independent of a %s first map",
    async (mode) => {
      const summary = pendingResponse();
      const progress = topicProgress();
      const writes: unknown[] = [];
      const fetcher = vi.fn((path: string, init?: RequestInit) => {
        if (init?.method === "POST") {
          const body: unknown = JSON.parse(String(init.body));
          writes.push(body);
          return Promise.resolve(jsonResponse({
            ...(typeof body === "object" && body !== null ? body : {}),
            state: "configured",
          }));
        }
        if (path.includes("/summary?"))
          return mode === "pending" ? summary.pending : Promise.resolve(
            jsonResponse({ code: "topic_map_read_unavailable" }, 503),
          );
        return Promise.resolve(jsonResponse(
          path === "/api/local/ai-settings" ? businessSettingsFixture() : path.includes("/context") ? topicContext
            : path.includes("topic-research") ? progress : topicSnapshot(),
        ));
      });
      vi.stubGlobal("fetch", fetcher);
      page();
      if (mode === "failed") await screen.findByText("当前读取未成功");
      const trigger = await screen.findByRole("button", {
        name: /主题归属|归属进度读取中/,
      });
      await userEvent.click(trigger);
      expect(await screen.findByRole("dialog", {
        name: "主题归属",
      })).toBeInTheDocument();
      await screen.findByRole("button", { name: "刷新进度" });
      expect(writes).toEqual([]);
      const researchReads = () => fetcher.mock.calls.filter(
        ([path]) => path.includes("/topic-research/runs?"),
      ).length;
      const readsBefore = researchReads();
      await userEvent.click(screen.getByRole("button", { name: "刷新进度" }));
      await waitFor(() => expect(researchReads()).toBeGreaterThan(readsBefore));
      expect(screen.getByRole("link", { name: "去 AI 设置" })).toHaveAttribute("href", "/settings/models?view=advanced&area=work&task=topic_research");
      expect(screen.queryByLabelText("已有模型配置")).not.toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "保存明确设置" })).not.toBeInTheDocument();
      expect(writes).toEqual([]);
      await userEvent.click(screen.getByRole("button", {
        name: "关闭对话框，保留研究任务",
      }));
      await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
      if (mode === "pending")
        await act(async () => summary.resolve(jsonResponse(topicSnapshot())));
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    },
  );
  it("changes the presentation plot platform without changing the material scope or refetching", async () => {
    const snapshot = topicSnapshot();
    const platform = snapshot.statistics.platforms[0];
    if (!platform) throw new Error("No synthetic platform");
    snapshot.statistics.platforms.push({
      ...platform,
      platform: "douyin",
      medianLikes: 77,
    });
    const get = vi.fn(async (path: string) =>
      jsonResponse(
        path.includes("/context")
          ? topicContext
          : path.includes("topic-research")
            ? topicProgress()
            : snapshot,
      ),
    );
    vi.stubGlobal("fetch", get);
    page();
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "合成材料 0" }),
      ).toBeInTheDocument(),
    );
    await userEvent.click(
      screen.getByRole("button", { name: "结构与表现" }),
    );
    await userEvent.click(screen.getByText("分布与比较", { exact: true }));
    await screen.findByRole("button", { name: "分布图" });
    const before = get.mock.calls.length;
    const selector = screen.getAllByLabelText("表现图平台")[0];
    if (!selector) throw new Error("No plot platform selector");
    await userEvent.selectOptions(selector, "douyin");
    // Rebuild the chart so a merely changed native select cannot make this pass.
    const plotTabs = screen.getAllByRole("button", { name: "分布图" });
    const structurePlotTab = plotTabs[plotTabs.length - 1];
    if (!structurePlotTab) throw new Error("No structure plot tab");
    await userEvent.click(structurePlotTab);
    await waitFor(() => {
      for (const control of screen.getAllByLabelText("表现图平台"))
        expect(control).toHaveValue("douyin");
    });
    expect(get).toHaveBeenCalledTimes(before);
    expect(
      new URL(window.location.href).searchParams.get("platform"),
    ).toBeNull();
  });
  it("keeps materials readable and hides restricted alternative text and export", async () => {
    const alternative = {
      alternativeRef: "60000000-0000-4000-8000-000000000001",
      domainRef: topicDomain,
      topicRef: null,
      definitionRef: null,
      sourceState: "source_unavailable",
      title: null,
      angle: null,
      rationale: null,
      fragments: [],
      originalDefinition: null,
      methodVersion: "topic-map.manual.v1",
    };
    const body = { ...topicSnapshot(), alternatives: [alternative] };
    const reads: string[] = [];
    vi.stubGlobal("fetch", vi.fn(async (path: string) => {
      if (path.includes("/alternative?")) {
        reads.push(path);
        if (reads.length === 1) return jsonResponse({ error: "unavailable" }, 503);
        return jsonResponse(alternative);
      }
      return jsonResponse(path.includes("/context") ? topicContext : path.includes("topic-research") ? topicProgress() : body);
    }));
    page();
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "合成材料 0" }),
      ).toBeInTheDocument(),
    );
    await userEvent.click(
      screen.getByRole("button", { name: "我的备选" }),
    );
    await screen.findByText("保存记录的来源资格已变化");
    await userEvent.click(
      screen.getByRole("button", { name: "取回保存的原版本" }),
    );
    await userEvent.click(await screen.findByRole("button", { name: "重试" }));
    expect(reads).toHaveLength(2);
    expect(reads[1]).toBe(reads[0]);
    expect(new URL(reads[1]!, window.location.origin).searchParams.get("alternativeRef")).toBe(alternative.alternativeRef);
    expect(
      await screen.findByText("保存记录的来源当前不可用"),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "导出引用与说明" }),
    ).not.toBeInTheDocument();
  });
});

it.each(['angle', 'product_research'])('hands off saved %s only when it is a content angle', async kind => {
  const alternativeRef = '60000000-0000-4000-8000-000000000001';
  const workId = '70000000-0000-4000-8000-000000000001';
  const ideaRef = '80000000-0000-4000-8000-000000000001';
  const alternative = { alternativeRef, domainRef: topicDomain, topicRef: null, definitionRef: null, kind,
    sourceState: 'available', title: '合成保存角度', angle: '合成切入', rationale: '合成理由', fragments: [], originalDefinition: null, methodVersion: 'topic-map.manual.v1' };
  const posts: unknown[] = [];
  vi.stubGlobal('fetch', vi.fn(async (path: string, options?: RequestInit) => {
    if (path.endsWith('/alternatives/handoff')) { posts.push(JSON.parse(String(options?.body))); return jsonResponse({ alternativeRef, workId, ideaRef }); }
    if (path.includes('/alternative?')) return jsonResponse(alternative);
    if (path.includes('/context')) return jsonResponse(topicContext);
    if (path.includes('topic-research')) return jsonResponse(topicProgress());
    return jsonResponse({ ...topicSnapshot(), alternatives: [alternative] });
  }));
  page();
  await screen.findByRole('button', { name: '合成材料 0' });
  await userEvent.click(screen.getByRole('button', { name: '我的备选' }));
  await userEvent.click(await screen.findByRole('button', { name: '取回保存的原版本' }));
  await screen.findByRole('button', { name: '复核来源并导出Markdown' });
  if (kind === 'product_research') {
    expect(screen.queryByRole('button', { name: '打开创作正文' })).not.toBeInTheDocument();
    expect(posts).toHaveLength(0);
  } else {
    await userEvent.click(screen.getByRole('button', { name: '打开创作正文' }));
    await waitFor(() => expect(screen.getByLabelText('测试当前路径')).toHaveTextContent(`/ops/creation?domain=${topicDomain}&work=${workId}&view=body`));
    expect(posts).toEqual([expect.objectContaining({ domainRef: topicDomain, alternativeRef, commandRef: expect.any(String) })]);
  }
});
