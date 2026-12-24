import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { TopicLibrary } from "./TopicLibrary";
import * as api from "./workbenchApi";
import { newDocument, parseWorkList, type IdeaBoxSummary, type WorkSummary } from "./workbenchModel";
import { ApiError } from "../../shared/api";
vi.mock("./workbenchApi");
const id = "00000000-0000-4000-8000-000000000001";
const works = [
  {
    workId: id,
    domainRef: id,
    title: "真实标题",
    revisionId: id,
    savedAt: "2026-10-15T12:00:00Z",
  },
];
function library() {
  return render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <TopicLibrary section="works" works={works} onOpen={vi.fn()} />
    </QueryClientProvider>,
  );
}
beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(api.isLegacyReferenceUnavailable).mockReturnValue(false);
});
describe("unknown values remain unknown on topic surfaces", () => {
  it('does not read or open a member draft as the idea when the idea list fails', () => {
    const retry = vi.fn();
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    client.setQueryData(['creation-proposal', id, id], { revision: { document: { ...newDocument(), angle: '不应显示的成员稿角度' } } });
    render(<QueryClientProvider client={client}>
      <TopicLibrary section="today" works={[{ ...works[0]!, ideaRef: id }]} ideasStatus="error" onRetryIdeas={retry} onOpen={vi.fn()} />
    </QueryClientProvider>);
    expect(screen.getByRole('button', { name: /选题信息暂不可用/ })).toBeDisabled();
    expect(screen.queryByText('不应显示的成员稿角度')).not.toBeInTheDocument();
    expect(screen.queryByText(/0 份本篇材料/)).not.toBeInTheDocument();
    expect(api.readWork).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: '重新读取选题框' }));
    expect(retry).toHaveBeenCalledOnce();
  });
  it("does not turn an unread draft into zero words or an unwritten match", async () => {
    vi.mocked(api.readWork).mockImplementation(
      () => new Promise(() => undefined),
    );
    library();
    expect(await screen.findByText("正在读取稿件详情…")).toBeInTheDocument();
    expect(screen.queryByText(/0 字/)).not.toBeInTheDocument();
    expect(screen.queryByText("尚未开始正文")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "待创作" }));
    expect(screen.queryByText("真实标题")).not.toBeInTheDocument();
    expect(screen.getByText(/筛选结果尚不完整/)).toBeInTheDocument();
    expect(screen.queryByText(/没有匹配的方案/)).not.toBeInTheDocument();
  });
  it("offers a retry for failed draft details without inventing progress", async () => {
    vi.mocked(api.readWork).mockRejectedValue(new Error("failed"));
    library();
    const retry = await screen.findByRole("button", { name: "重试读取方案" });
    expect(screen.getByText(/读取失败，进度未知/)).toBeInTheDocument();
    expect(screen.queryByText(/0 字/)).not.toBeInTheDocument();
    fireEvent.click(retry);
    await waitFor(() => expect(api.readWork).toHaveBeenCalledTimes(2));
  });
  it("preserves an unparseable historical draft without offering a retry that cannot succeed", async () => {
    vi.mocked(api.isLegacyReferenceUnavailable).mockReturnValue(true);
    vi.mocked(api.readWork).mockRejectedValue(new ApiError({
      kind: "http",
      status: 409,
      code: "creation_legacy_reference_unavailable",
    }));
    library();
    expect(await screen.findByText(/历史引用缺少当前所需的来源定位/)).toBeInTheDocument();
    expect(screen.getAllByText(/原稿已保留/).length).toBeGreaterThan(0);
    expect(screen.queryByRole("button", { name: "重试读取方案" })).not.toBeInTheDocument();
    expect(screen.queryByText(/读取失败，进度未知/)).not.toBeInTheDocument();
  });
  it("renders listSummary directly for 36 works with zero per-work readWork calls", () => {
    const many: WorkSummary[] = Array.from({ length: 36 }, (_, idx) => ({
      workId: `00000000-0000-4000-8000-${String(idx + 1).padStart(12, "0")}`,
      domainRef: id,
      title: `选题 ${idx + 1}`,
      revisionId: id,
      savedAt: "2026-10-15T12:00:00Z",
      listSummary: {
        state: "available",
        angle: `切入角度 ${idx + 1}`,
        outlinePreview: ["第一段提纲", "第二段提纲"],
        materialCount: idx % 3,
        materialPreparationState: idx % 2 === 0 ? "ready" : "insufficient",
        hasMaterialPreparation: true,
        hasBody: idx % 2 === 0,
        firstParagraphPreview: idx % 2 === 0 ? `正文首段 ${idx + 1}` : null,
        wordCount: idx % 2 === 0 ? 120 : 0,
        innerPageCount: 2,
      },
    }));
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <TopicLibrary section="today" works={many} onOpen={vi.fn()} />
      </QueryClientProvider>,
    );
    expect(api.readWork).not.toHaveBeenCalled();
    expect(screen.getByText("切入角度 1")).toBeInTheDocument();
    expect(screen.getAllByText("第一段提纲 / 第二段提纲")).toHaveLength(36);
    expect(screen.getByText("选题 36")).toBeInTheDocument();
  });
  it("distinguishes legacy unreadable from real empty drafts without fabricating zeros or calling readWork", () => {
    const legacyId = "00000000-0000-4000-8000-000000000010";
    const emptyId = "00000000-0000-4000-8000-000000000011";
    const writtenId = "00000000-0000-4000-8000-000000000012";
    const mixed: WorkSummary[] = [
      {
        workId: legacyId,
        domainRef: id,
        title: "历史不可读稿件",
        revisionId: legacyId,
        savedAt: "2026-10-15T12:00:00Z",
        listSummary: { state: "legacy_reference_unavailable" },
      },
      {
        workId: emptyId,
        domainRef: id,
        title: "真正空草稿",
        revisionId: emptyId,
        savedAt: "2026-10-15T12:00:00Z",
        listSummary: {
          state: "available",
          angle: "",
          outlinePreview: [],
          materialCount: 0,
          materialPreparationState: null,
          hasMaterialPreparation: false,
          hasBody: false,
          firstParagraphPreview: null,
          wordCount: 0,
          innerPageCount: 0,
        },
      },
      {
        workId: writtenId,
        domainRef: id,
        title: "已写稿件",
        revisionId: writtenId,
        savedAt: "2026-10-15T12:00:00Z",
        listSummary: {
          state: "available",
          angle: "正文角度",
          outlinePreview: ["提纲一"],
          materialCount: 2,
          materialPreparationState: "ready",
          hasMaterialPreparation: true,
          hasBody: true,
          firstParagraphPreview: "已有正文首段",
          wordCount: 42,
          innerPageCount: 1,
        },
      },
    ];
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <TopicLibrary section="works" works={mixed} onOpen={vi.fn()} />
      </QueryClientProvider>,
    );
    expect(api.readWork).not.toHaveBeenCalled();
    expect(screen.getByText(/历史引用缺少当前所需的来源定位/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "重试读取方案" })).not.toBeInTheDocument();
    expect(screen.getByText(/0 字 · 0 张内页/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "待创作" }));
    expect(screen.getByText("真正空草稿")).toBeInTheDocument();
    expect(screen.queryByText("历史不可读稿件")).not.toBeInTheDocument();
    expect(screen.queryByText("已写稿件")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "已有材料" }));
    expect(screen.getByText("已写稿件")).toBeInTheDocument();
    expect(screen.queryByText("历史不可读稿件")).not.toBeInTheDocument();
    expect(screen.queryByText("真正空草稿")).not.toBeInTheDocument();

    expect(() => parseWorkList({
      items: [{
        workId: legacyId,
        domainRef: id,
        title: "历史",
        revisionId: legacyId,
        savedAt: "2026-10-15T12:00:00Z",
        listSummary: { state: "legacy_reference_unavailable", wordCount: 0 },
      }],
    })).toThrow();
  });
  it("never inherits a child work listSummary when an idea anchor falls outside the 200-work page", async () => {
    const ideaRef = "00000000-0000-4000-8000-000000000100";
    const anchorWorkId = "00000000-0000-4000-8000-000000000101";
    const anchorRevisionId = "00000000-0000-4000-8000-000000000102";
    const childWorkId = "00000000-0000-4000-8000-000000000103";
    const childWork: WorkSummary = {
      workId: childWorkId,
      domainRef: id,
      title: "子账号草稿标题",
      revisionId: childWorkId,
      savedAt: "2026-10-16T12:00:00Z",
      ideaRef,
      listSummary: {
        state: "available",
        angle: "子稿切入角度（绝不能冒充母选题）",
        outlinePreview: ["子稿提纲"],
        materialCount: 7,
        materialPreparationState: "ready",
        hasMaterialPreparation: true,
        hasBody: true,
        firstParagraphPreview: "子稿正文",
        wordCount: 300,
        innerPageCount: 3,
      },
    };
    const ideaWithAnchorSummary: IdeaBoxSummary = {
      ideaRef,
      anchorWorkId,
      anchorRevisionId,
      savedAt: "2026-10-10T12:00:00Z",
      name: "母选题标题",
      intent: "母选题角度",
      sourceWithdrawn: true,
      anchorListSummary: {
        state: "available",
        angle: "母选题真实切入角度",
        outlinePreview: ["母选题提纲一", "母选题提纲二"],
        materialCount: 2,
        materialPreparationState: "insufficient",
        hasMaterialPreparation: true,
        hasBody: false,
        firstParagraphPreview: null,
        wordCount: 0,
        innerPageCount: 0,
      },
    };
    const onOpen = vi.fn();
    const first = render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <TopicLibrary section="today" works={[childWork]} ideas={[ideaWithAnchorSummary]} onOpen={onOpen} />
      </QueryClientProvider>,
    );
    expect(api.readWork).not.toHaveBeenCalled();
    expect(screen.getByText("母选题标题")).toBeInTheDocument();
    expect(screen.getByText("母选题真实切入角度")).toBeInTheDocument();
    expect(screen.getByText("母选题提纲一 / 母选题提纲二")).toBeInTheDocument();
    expect(screen.getByText("2 份本篇材料 · 待补")).toBeInTheDocument();
    expect(screen.getByText("已撤回")).toBeInTheDocument();
    expect(screen.queryByText(/子稿切入角度/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /母选题标题/ }));
    expect(onOpen).toHaveBeenCalledWith(anchorWorkId);
    first.unmount();

    // When anchorListSummary is absent, fall back to readWork(anchorWorkId) rather than showing childWork.listSummary.
    vi.mocked(api.readWork).mockResolvedValue({
      workId: anchorWorkId,
      domainRef: id,
      savedBy: "admin",
      revision: {
        id: anchorRevisionId,
        number: 1,
        savedAt: "2026-10-10T12:00:00Z",
        document: { ...newDocument("母选题标题"), angle: "回退读取到的母选题角度", outline: ["回退提纲"] },
      },
      experienceResetRequired: false,
      sourceStatuses: [],
      exports: [],
    });
    const ideaWithoutAnchorSummary: IdeaBoxSummary = {
      ideaRef,
      anchorWorkId,
      anchorRevisionId,
      savedAt: "2026-10-10T12:00:00Z",
      name: "母选题标题",
      intent: "母选题角度",
    };
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <TopicLibrary section="today" works={[childWork]} ideas={[ideaWithoutAnchorSummary]} onOpen={vi.fn()} />
      </QueryClientProvider>,
    );
    expect(screen.queryByText(/子稿切入角度/)).not.toBeInTheDocument();
    expect(await screen.findByText("回退读取到的母选题角度")).toBeInTheDocument();
    expect(api.readWork).toHaveBeenCalledWith(anchorWorkId, expect.anything());
  });
});
