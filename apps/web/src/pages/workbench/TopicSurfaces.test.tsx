import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { TopicLibrary } from "./TopicLibrary";
import * as api from "./workbenchApi";
import { newDocument } from "./workbenchModel";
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
    const many = Array.from({ length: 36 }, (_, idx) => ({
      workId: `00000000-0000-4000-8000-${String(idx + 1).padStart(12, "0")}`,
      domainRef: id,
      title: `选题 ${idx + 1}`,
      revisionId: id,
      savedAt: "2026-10-15T12:00:00Z",
      listSummary: {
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
  it("marks legacyReferenceUnavailable from listSummary without calling readWork", () => {
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <TopicLibrary
          section="works"
          works={[{
            ...works[0]!,
            listSummary: {
              angle: "",
              outlinePreview: [],
              materialCount: 0,
              materialPreparationState: null,
              hasMaterialPreparation: false,
              hasBody: false,
              firstParagraphPreview: null,
              wordCount: 0,
              innerPageCount: 0,
              legacyReferenceUnavailable: true,
            },
          }]}
          onOpen={vi.fn()}
        />
      </QueryClientProvider>,
    );
    expect(api.readWork).not.toHaveBeenCalled();
    expect(screen.getByText(/历史引用缺少当前所需的来源定位/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "重试读取方案" })).not.toBeInTheDocument();
  });
});
