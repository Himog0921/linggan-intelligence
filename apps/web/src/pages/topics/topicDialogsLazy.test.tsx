import { businessSettingsFixture } from "../settings/aiSettingsFixture.test-support";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { TopicsPage } from "./TopicsPage";
import type { TopicDialogsLoader } from "./engine";
import {
  jsonResponse,
  topicContext,
  topicDomain,
  topicProgress,
  topicSnapshot,
} from "./topicTestFixture";

function defaultRead(path: string) {
  if (path.includes("/comment-assignments?")) return { domainRef: topicDomain, items: [] };
  if (path === "/api/local/ai-settings") return businessSettingsFixture();
  if (path.includes("/context")) return topicContext;
  if (path.includes("topic-research")) return topicProgress();
  if (path.includes("/comments")) return { items: [], total: 0, nextCursor: null };
  return topicSnapshot();
}

function renderTopics(loadTopicDialogs: TopicDialogsLoader) {
  return render(
    <MemoryRouter>
      <QueryClientProvider
        client={new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } })}
      >
        <TopicsPage loadTopicDialogs={loadTopicDialogs} />
      </QueryClientProvider>
    </MemoryRouter>,
  );
}

beforeEach(() => {
  sessionStorage.clear();
  window.history.replaceState(null, "", `/topics?tm=1&domainRef=${topicDomain}`);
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
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) => jsonResponse(defaultRead(path))),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("TopicsPage lazy dialog loading and error recovery", () => {
  it("首屏和同步说明弹窗不下载 topicDialogs；打开按需弹窗后才加载并在关闭时恢复焦点", async () => {
    let resolveDialogs!: (mod: typeof import("./topicDialogs")) => void;
    const loader = vi.fn<TopicDialogsLoader>(
      () =>
        new Promise((resolve) => {
          resolveDialogs = resolve;
        }),
    );

    renderTopics(loader);
    await screen.findByRole("button", { name: "合成材料 0" });
    expect(loader).not.toHaveBeenCalled();

    // Opening the inline "method" dialog must stay synchronous and never fetch topicDialogs.
    const methodBtn = document.querySelector<HTMLButtonElement>('[data-action="method"]');
    expect(methodBtn).toBeTruthy();
    await userEvent.click(methodBtn!);
    const methodDialog = within(await screen.findByRole("dialog"));
    expect(await methodDialog.findByText("当前方法与范围")).toBeVisible();
    expect(loader).not.toHaveBeenCalled();
    await userEvent.click(methodDialog.getByRole("button", { name: "关闭对话框，保留研究任务" }));

    // Opening a lazy dialog triggers exactly one load and shows a Chinese loading state first.
    const savedBtn = document.querySelector<HTMLButtonElement>('[data-action="saved"]');
    expect(savedBtn).toBeTruthy();
    savedBtn!.focus();
    await userEvent.click(savedBtn!);
    expect(loader).toHaveBeenCalledTimes(1);

    const dialog = within(await screen.findByRole("dialog"));
    expect(dialog.getByText("正在加载弹窗内容…")).toHaveAttribute("role", "status");

    resolveDialogs(await import("./topicDialogs"));
    expect(await dialog.findByLabelText("查找备选")).toBeVisible();

    await userEvent.click(dialog.getByRole("button", { name: "关闭对话框，保留研究任务" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(savedBtn));
  });

  it("弹窗模块加载失败时隔离在弹窗内并提供中文重试恢复，不破坏主页面", async () => {
    let attempt = 0;
    const loader = vi.fn<TopicDialogsLoader>(async () => {
      attempt += 1;
      if (attempt === 1) throw new Error("chunk download failed");
      return import("./topicDialogs");
    });

    renderTopics(loader);
    await screen.findByRole("button", { name: "合成材料 0" });

    const savedBtn = document.querySelector<HTMLButtonElement>('[data-action="saved"]');
    expect(savedBtn).toBeTruthy();
    await userEvent.click(savedBtn!);

    const dialog = within(await screen.findByRole("dialog"));
    expect(await dialog.findByText("弹窗界面未能载入")).toBeVisible();
    expect(dialog.queryByText(/chunk download failed/)).toBeNull();
    // Main page stays intact behind the dialog.
    expect(screen.getByRole("button", { name: "合成材料 0" })).toBeInTheDocument();

    await userEvent.click(dialog.getByRole("button", { name: "重试" }));
    expect(loader).toHaveBeenCalledTimes(2);
    expect(await dialog.findByLabelText("查找备选")).toBeVisible();
  });

  it("弹窗渲染失败时保留标题、关闭入口和主页面，并能原地重试", async () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    const mod = await import("./topicDialogs");
    let broken = true;
    renderTopics(async () => ({
      ...mod,
      createTopicDialogs(context) {
        const dialogs = mod.createTopicDialogs(context);
        return {
          ...dialogs,
          savedDialog() {
            if (broken) throw new Error("synthetic render failure");
            return dialogs.savedDialog();
          },
        };
      },
    }));
    await screen.findByRole("button", { name: "合成材料 0" });
    const trigger = screen.getByRole("button", { name: "我的备选" });
    await userEvent.click(trigger);
    const dialog = within(await screen.findByRole("dialog"));
    expect(await dialog.findByText(/「主题弹窗」暂时未能显示/)).toBeVisible();
    expect(dialog.getByRole("heading", { name: "我的备选" })).toBeVisible();
    expect(trigger).toBeInTheDocument();
    broken = false;
    await userEvent.click(dialog.getByRole("button", { name: "重试显示" }));
    expect(await dialog.findByLabelText("查找备选")).toBeVisible();
    await userEvent.click(dialog.getByRole("button", { name: "关闭对话框，保留研究任务" }));
    await waitFor(() => expect(trigger).toHaveFocus());
  });

  it("主题快照未返回时，研究进度弹窗仍可重试加载", async () => {
    vi.stubGlobal("fetch", vi.fn(async (path: string) =>
      path.includes("/topic-map/summary") ? new Promise<Response>(() => {}) : jsonResponse(defaultRead(path)),
    ));
    const loader = vi.fn<TopicDialogsLoader>()
      .mockRejectedValueOnce(new Error("offline"))
      .mockImplementation(() => import("./topicDialogs"));
    renderTopics(loader);
    await userEvent.click(await screen.findByRole("button", { name: "研究进度" }));
    const dialog = within(await screen.findByRole("dialog"));
    await userEvent.click(await dialog.findByRole("button", { name: "重试" }));
    expect(loader).toHaveBeenCalledTimes(2);
    await waitFor(() => expect(dialog.queryByText("正在加载弹窗内容…")).toBeNull());
    expect(dialog.queryByText("弹窗界面未能载入")).toBeNull();
  });
});
