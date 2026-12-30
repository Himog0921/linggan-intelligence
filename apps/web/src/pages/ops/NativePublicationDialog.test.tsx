import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { ApiError } from "../../shared/api";
import * as api from "./api";
import { NativePublicationDialog } from "./NativePublicationDialog";
import { NativePublicationBatchDialog } from "./NativePublicationBatchDialog";

vi.mock("./api", async () => ({
  ...(await vi.importActual<typeof import("./api")>("./api")),
  createNativePublicationBatch: vi.fn(),
  createPublicationSync: vi.fn(),
  createNativePublication: vi.fn(),
  checkPublicationLinks: vi.fn().mockResolvedValue([]),
}));

const account = {
  ref: "account", source: "native" as const, platform: "xhs" as const, name: "合成账号",
  profileUrl: null, deviceCode: null, followerCount: null, ipLocation: null,
  currentResponsibleMemberRef: null, currentResponsibleName: null, pendingFromMemberRef: null, responsibilityVersion: 1,
  nativeVersion: 1, nativeState: "active" as const, handle: null,
  operator: null, status: null, health: "not_filled" as const, isRetained: null, notes: null,
};
const alternate = { ...account, ref: "alternate", name: "另一账号", platform: "douyin" as const };
const draft = { workId: "work", expectedRevision: "revision", title: "稿件标题", onRegistered: vi.fn() };
beforeEach(() => vi.clearAllMocks());

it("submits independently editable accounts, dates and titles, then retries only the corrected row", async () => {
  const submit = vi.mocked(api.createNativePublicationBatch);
  submit.mockResolvedValueOnce({ items: [
    { ordinal: 1, status: 201, requestRef: "one", outcome: "accepted" as const, code: "accepted", replayed: false },
    { ordinal: 2, status: 422, requestRef: "two", outcome: "rejected" as const, code: "ops_native_publication_date_invalid", replayed: false },
  ] }).mockResolvedValueOnce({ items: [
    { ordinal: 1, status: 201, requestRef: "three", outcome: "accepted" as const, code: "accepted", replayed: false },
  ] });
  render(<QueryClientProvider client={new QueryClient()}><NativePublicationBatchDialog accounts={[account, alternate]} close={vi.fn()} /></QueryClientProvider>);
  expect(screen.getByLabelText("第 1 行账号")).toHaveValue("");
  fireEvent.change(screen.getByLabelText("批量账号"), { target: { value: account.ref } });
  fireEvent.change(screen.getByLabelText("批量日期"), { target: { value: "2026-10-23" } });
  fireEvent.click(screen.getByRole("button", { name: "应用到待登记行" }));
  fireEvent.click(screen.getByRole("button", { name: "粘贴链接" }));
  fireEvent.change(screen.getByLabelText("发布链接，每行一条"), { target: { value: "https://example.test/one\n\nhttps://example.test/two" } });
  fireEvent.click(screen.getByRole("button", { name: "添加链接" }));
  fireEvent.change(screen.getByLabelText("第 2 行账号"), { target: { value: "alternate" } });
  fireEvent.change(screen.getByLabelText("第 2 行发布日期"), { target: { value: "2026-10-24" } });
  fireEvent.change(screen.getByLabelText("第 1 行标题"), { target: { value: "第一篇" } });
  fireEvent.change(screen.getByLabelText("第 2 行标题"), { target: { value: "第二篇" } });
  fireEvent.click(screen.getByRole("button", { name: "登记 2 条" }));
  await screen.findByText("请检查发布日期。");
  expect(submit.mock.calls[0]?.[0]).toMatchObject([
    { publicationUrl: "https://example.test/one", accountRef: "account", publishedOn: "2026-10-23", title: "第一篇" },
    { publicationUrl: "https://example.test/two", accountRef: "alternate", publishedOn: "2026-10-24", title: "第二篇" },
  ]);
  expect(screen.getByLabelText("第 1 行发布链接")).toBeDisabled();
  expect(screen.getByLabelText("第 2 行标题")).toHaveValue("第二篇");
  fireEvent.change(screen.getByLabelText("第 2 行发布日期"), { target: { value: "2026-10-25" } });
  fireEvent.click(screen.getByRole("button", { name: "登记 1 条" }));
  await screen.findByRole("button", { name: "完成" });
  expect(submit.mock.calls[1]?.[0]).toMatchObject([{ accountRef: "alternate", publishedOn: "2026-10-25", title: "第二篇" }]);
  expect(api.createPublicationSync).not.toHaveBeenCalled();
  expect(submit.mock.calls[1]?.[0][0]?.requestId).not.toEqual(submit.mock.calls[0]?.[0][1]?.requestId);
});

const sessionFailure = { kind: "http", status: 401, code: "ops_auth_session_required" } as const;
for (const batchMode of [false, true]) for (const failure of [
  { kind: "network" } as const, { kind: "http", status: 503, code: "unavailable" } as const,
  ...(batchMode ? [sessionFailure] : []),
]) {
  it(`replays the frozen ${batchMode ? "batch" : "single"} publication after ${failure.kind === "http" ? failure.status : failure.kind} uncertainty`, async () => {
    const close = vi.fn();
    const command = vi.mocked(batchMode ? api.createNativePublicationBatch : api.createNativePublication);
    command.mockRejectedValue(new ApiError(failure));
    render(<QueryClientProvider client={new QueryClient()}>
      {batchMode ? <NativePublicationBatchDialog accounts={[account]} close={close} /> : <NativePublicationDialog accounts={[account]} close={close} draft={draft} />}
    </QueryClientProvider>);
    const date = screen.getByLabelText(batchMode ? "第 1 行发布日期" : "发布日期");
    const url = screen.getByLabelText(batchMode ? "第 1 行发布链接" : "发布链接");
    const retryLabel = batchMode ? "重试同一批请求" : "重试同一请求";
    fireEvent.change(date, { target: { value: "2026-10-23" } });
    fireEvent.change(url, { target: { value: "https://example.test/one" } });
    fireEvent.click(screen.getByRole("button", { name: batchMode ? "登记 1 条" : "登记发布" }));
    await screen.findByRole("button", { name: retryLabel });
    if (failure === sessionFailure) expect(screen.getByRole("status")).toHaveTextContent("请在新标签页用原账号重新登录");
    expect(date).toBeDisabled();
    expect(url).toBeDisabled();
    const original = command.mock.calls.at(-1)![0];
    const calls = command.mock.calls.length;
    fireEvent.click(screen.getByRole("button", { name: retryLabel }));
    await waitFor(() => expect(command).toHaveBeenCalledTimes(calls + 1));
    expect(command.mock.calls.at(-1)![0]).toBe(original);
    expect(close).not.toHaveBeenCalled();
  });
}

it("asks before closing after only the publishing account was changed", () => {
  const close = vi.fn();
  render(<QueryClientProvider client={new QueryClient()}><NativePublicationBatchDialog accounts={[account, alternate]} close={close} /></QueryClientProvider>);
  fireEvent.change(screen.getByLabelText("第 1 行账号"), { target: { value: alternate.ref } });
  fireEvent.click(screen.getByRole("button", { name: "取消" }));
  expect(screen.getByRole("dialog", { name: "放弃未应用的修改？" })).toBeInTheDocument();
  expect(close).not.toHaveBeenCalled();
});

it("shows a server link conflict on the exact row before registration", async () => {
  vi.mocked(api.checkPublicationLinks).mockResolvedValueOnce(["ops_native_note_other_account"])
    .mockResolvedValueOnce([null]);
  render(<QueryClientProvider client={new QueryClient()}><NativePublicationBatchDialog accounts={[account]} close={vi.fn()} /></QueryClientProvider>);
  const field = screen.getByLabelText("第 1 行发布链接");
  fireEvent.change(field, { target: { value: "https://www.xiaohongshu.com/explore/6650a1b2c3d4e5f60718293a" } });
  expect(await screen.findByText("此笔记已登记在其他账号名下，请核对发布链接。")).toBeInTheDocument();
  expect(field).toHaveAttribute("aria-invalid", "true");
  expect(api.createNativePublicationBatch).not.toHaveBeenCalled();
  fireEvent.change(field, { target: { value: "https://www.xiaohongshu.com/explore/6650a1b2c3d4e5f60718293b" } });
  expect(field).toHaveAttribute("aria-invalid", "false");
});

it("offers sync only for new registrations and keeps them saved if the sync reply is lost", async () => {
  const register = vi.mocked(api.createNativePublicationBatch).mockResolvedValueOnce({ items: [
    { ordinal: 1, status: 201, requestRef: "one", recordRef: "new", outcome: "accepted", code: "accepted", replayed: false },
    { ordinal: 2, status: 200, requestRef: "two", recordRef: "old", outcome: "unchanged", code: "unchanged", replayed: false },
    { ordinal: 3, status: 422, requestRef: "three", outcome: "rejected", code: "ops_native_publication_date_invalid", replayed: false },
  ] });
  const sync = vi.mocked(api.createPublicationSync).mockRejectedValueOnce(new ApiError({ kind: "network" }));
  render(<QueryClientProvider client={new QueryClient()}><NativePublicationBatchDialog accounts={[account]} close={vi.fn()} /></QueryClientProvider>);
  fireEvent.click(screen.getByRole("button", { name: "粘贴链接" }));
  fireEvent.change(screen.getByLabelText("发布链接，每行一条"), { target: { value: "https://example.test/a\nhttps://example.test/b\nhttps://example.test/c" } });
  fireEvent.click(screen.getByRole("button", { name: "添加链接" }));
  fireEvent.change(screen.getByLabelText("批量日期"), { target: { value: "2026-10-23" } });
  fireEvent.click(screen.getByRole("button", { name: "应用到待登记行" }));
  fireEvent.click(screen.getByLabelText("登记后同步新增作品"));
  fireEvent.click(screen.getByRole("button", { name: "登记并同步 3 条" }));
  expect(await screen.findByText(/同步回执未确认/)).toBeVisible();
  expect(sync).toHaveBeenCalledWith(["new"], register.mock.calls[0]?.[0][0]?.requestId);
  expect(register).toHaveBeenCalledOnce();
  expect(screen.getByLabelText("第 1 行发布链接")).toBeDisabled();
  expect(screen.getByLabelText("第 2 行发布链接")).toBeDisabled();
  expect(screen.getByRole("button", { name: "登记并同步 1 条" })).toBeEnabled();
});
