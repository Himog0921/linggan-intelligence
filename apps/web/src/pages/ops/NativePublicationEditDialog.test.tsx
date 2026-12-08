import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import * as api from "./api";
import { ApiError } from "../../shared/api";
import { NativePublicationEditDialog } from "./NativePublicationEditDialog";

vi.mock("./api", async () => ({ ...(await vi.importActual<typeof import("./api")>("./api")), changeNativePublication: vi.fn() }));

const publication = {
  ref: "publication", source: "native" as const, businessDate: "2026-10-20", dateState: "as_recorded" as const,
  platform: "xhs" as const, title: "测试发布", body: null, url: "https://example.test/post", account: null, publisher: null, publisherMemberRef: null, historicalOwnerState: null, creation: null,
  views: { state: "pending" as const, value: null, overdue: false, hit: false }, likes: null, collects: null, comments: null,
  coverClickRate: null, coverClickRateSource: null, editVersion: 1, accountRef: null, registrationDomainRef: null, deleted: false, manualFields: [], systemCheck: "not_checked" as const, sync: { requestRef: null, decision: null, state: "not_requested" as const }, media: { state: "not_requested" as const, observed: 0, available: 0, failed: 0, unavailable: 0 }, fieldAdoption: { title: "adopted" as const, body: "not_provided" as const, likes: "not_provided" as const, collects: "not_provided" as const, comments: "not_provided" as const, publishedAt: "adopted" as const }, duplicates: [], cover: { available: false },
};

it("records an explicit zero as a value rather than clearing the reading", async () => {
  const close = vi.fn();
  vi.mocked(api.changeNativePublication).mockResolvedValue({ requestRef: "request", outcome: "accepted", code: "accepted", recordRef: "publication", resultingVersion: 1, replayed: false });
  render(<QueryClientProvider client={new QueryClient()}><NativePublicationEditDialog publication={publication} close={close} accounts={[]} saved={vi.fn()} /></QueryClientProvider>);
  fireEvent.change(screen.getByLabelText("阅读量"), { target: { value: "0" } });
  fireEvent.click(screen.getByRole("button", { name: "保存" }));
  await waitFor(() => expect(api.changeNativePublication).toHaveBeenCalledOnce());
  expect(api.changeNativePublication).toHaveBeenCalledWith("publication", expect.objectContaining({
    action: "edit", expectedVersion: 1, changes: { views: { value: 0, asOf: expect.stringMatching(/Z$/) } },
  }));
  await waitFor(() => expect(close).toHaveBeenCalledOnce());
});

it("asks before closing after only the sample time was changed", () => {
  const close = vi.fn();
  render(<QueryClientProvider client={new QueryClient()}><NativePublicationEditDialog publication={publication} close={close} accounts={[]} saved={vi.fn()} /></QueryClientProvider>);
  fireEvent.change(screen.getByLabelText("阅读量采样时间"), { target: { value: "2026-10-20T12:00" } });
  fireEvent.click(screen.getByRole("button", { name: "取消" }));
  expect(screen.getByRole("dialog", { name: "放弃未应用的修改？" })).toBeInTheDocument();
  expect(close).not.toHaveBeenCalled();
});

it("retries the same edit after a lost response and an expired session", async () => {
  const close = vi.fn();
  const submit = vi.mocked(api.changeNativePublication);
  submit.mockReset().mockRejectedValueOnce(new ApiError({ kind: "network" }))
    .mockRejectedValueOnce(new ApiError({ kind: "http", status: 401, code: "ops_auth_session_required" }))
    .mockResolvedValueOnce({ requestRef: "request", outcome: "accepted", code: "accepted", recordRef: "publication", resultingVersion: 2, replayed: true });
  render(<QueryClientProvider client={new QueryClient()}><NativePublicationEditDialog publication={publication}
    close={close} accounts={[]} saved={vi.fn()} /></QueryClientProvider>);
  fireEvent.change(screen.getByRole("textbox", { name: "封面点击率" }), { target: { value: "12.34" } });
  fireEvent.click(screen.getByRole("button", { name: "保存" }));
  fireEvent.click(await screen.findByRole("button", { name: "重试同一请求" }));
  expect(await screen.findByRole("link", { name: "重新登录" })).toHaveAttribute("target", "_blank");
  fireEvent.click(screen.getByRole("button", { name: "重试同一请求" }));
  await waitFor(() => expect(close).toHaveBeenCalledOnce());
  expect(submit.mock.calls).toHaveLength(3);
  expect(submit.mock.calls[1]).toEqual(submit.mock.calls[0]);
  expect(submit.mock.calls[2]).toEqual(submit.mock.calls[0]);
});
