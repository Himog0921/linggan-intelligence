import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import * as api from "./api";
import { ApiError } from "../../shared/api";
import { NativePublicationEditDialog } from "./NativePublicationEditDialog";
import { PublicationDetail } from "./PublicationDetail";

vi.mock("./api", async () => ({ ...(await vi.importActual<typeof import("./api")>("./api")), changeNativePublication: vi.fn() }));

const publication = {
  ref: "publication", source: "native" as const, businessDate: "2026-10-20", dateState: "as_recorded" as const,
  platform: "xhs" as const, title: "测试发布", body: null, url: "https://example.test/post", account: null, publisher: null, publisherMemberRef: null, historicalOwnerState: null, creation: null,
  views: { state: "pending" as const, value: null, overdue: false, hit: false }, likes: null, collects: null, comments: null,
  coverClickRate: null, coverClickRateSource: null, editVersion: 1, accountRef: null, registrationDomainRef: null, deleted: false, manualFields: [], systemCheck: "not_checked" as const, sync: { decisionCode: null, submittedAt: null, lastProjectedAt: null, requestRef: null, decision: null, state: "not_requested" as const }, media: { state: "not_requested" as const, observed: 0, available: 0, failed: 0, unavailable: 0 }, fieldAdoption: { title: "adopted" as const, body: "not_provided" as const, likes: "not_provided" as const, collects: "not_provided" as const, comments: "not_provided" as const, publishedAt: "adopted" as const }, duplicates: [], cover: { available: false },
};

it("records an explicit zero as a value rather than clearing the reading", async () => {
  const close = vi.fn();
  vi.mocked(api.changeNativePublication).mockResolvedValue({ requestRef: "request", outcome: "accepted", code: "accepted", recordRef: "publication", resultingVersion: 1, replayed: false });
  render(<QueryClientProvider client={new QueryClient()}><NativePublicationEditDialog publication={publication} close={close} accounts={[]} viewerRef="operator" saved={vi.fn()} /></QueryClientProvider>);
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
  render(<QueryClientProvider client={new QueryClient()}><NativePublicationEditDialog publication={publication} close={close} accounts={[]} viewerRef="operator" saved={vi.fn()} /></QueryClientProvider>);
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
    close={close} accounts={[]} viewerRef="operator" saved={vi.fn()} /></QueryClientProvider>);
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

it("lists only the viewer's usable accounts in the publication's business and platform", async () => {
  const saved = vi.fn();
  vi.mocked(api.changeNativePublication).mockResolvedValue({ requestRef: "request", outcome: "accepted", code: "accepted", recordRef: "publication", resultingVersion: 2, replayed: false });
  const own: api.Account = {
    ref: "own", source: "native", platform: "xhs", name: "本人账号", domainRef: "business",
    profileUrl: null, syncIdentity: "homepage_required", deviceCode: null, deviceCodeVersion: 1, followerCount: null, ipLocation: null,
    currentResponsibleMemberRef: "operator", currentResponsibleName: null, pendingFromMemberRef: null,
    responsibilityVersion: 1, nativeVersion: 1, nativeState: "active", handle: null,
    operator: null, status: null, statusVersion: null, health: "not_filled", isRetained: null, notes: null,
  };
  const candidates: api.Account[] = [
    own,
    { ...own, ref: "peer", name: "同组其他人账号", currentResponsibleMemberRef: "peer" },
    { ...own, ref: "other-business", name: "其他业务账号", domainRef: "other" },
    { ...own, ref: "other-platform", name: "其他平台账号", platform: "douyin" },
    { ...own, ref: "archived", name: "已归档账号", nativeState: "archived" },
  ];
  render(<QueryClientProvider client={new QueryClient()}>
    <NativePublicationEditDialog publication={{ ...publication, accountRef: "peer", registrationDomainRef: "business" }}
      accounts={candidates} viewerRef="operator" close={vi.fn()} saved={saved} />
  </QueryClientProvider>);
  const options = within(screen.getByRole("combobox", { name: "账号" })).getAllByRole("option");
  expect(options.map(option => option.textContent)).toEqual(["保持当前账号", "本人账号"]);
  expect(screen.getByRole("button", { name: "保存" })).toBeDisabled();
  fireEvent.change(screen.getByRole("combobox", { name: "账号" }), { target: { value: "own" } });
  expect(screen.getByText(/更换账号或链接后/)).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "保存" }));
  await waitFor(() => expect(saved).toHaveBeenCalledWith(expect.stringContaining("请重新同步"), true));
});

it("explains the author mismatch and offers the link correction action", () => {
  const correctLink = vi.fn();
  render(<PublicationDetail detail={{
    ...publication, account: { name: "登记者", ledgerState: "native_active" },
    sync: { decisionCode: null, submittedAt: null, lastProjectedAt: null, decision: "accepted", requestRef: "sync", state: "author_mismatch", observedAuthor: "实际作者" },
    media: { ...publication.media, state: "author_mismatch" },
  }} isAdmin={false} close={vi.fn()} correctLink={correctLink} />);
  expect(screen.getByText("作者不匹配", { exact: true })).toBeVisible();
  expect(screen.getByText(/登记账号为「登记者」。实际作者为「实际作者」。/)).toBeVisible();
  expect(screen.getByText("作者不匹配，图片未采用")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "修改链接" }));
  expect(correctLink).toHaveBeenCalledOnce();
});

it("compares the visible Douyin calendar date while keeping the platform instant unknown", () => {
  render(<PublicationDetail detail={{
    ...publication, platform: "douyin", fieldAdoption: { ...publication.fieldAdoption, publishedAt: "not_provided" },
    sync: { ...publication.sync, state: "material_projected", publicationTimeText: "2026-10-19 23:56:00" },
  }} isAdmin={false} close={vi.fn()} />);
  expect(screen.getByText(/抖音页面显示的发布时间.*2026-10-19 23:56:00/)).toBeVisible();
  const comparison = within(screen.getByRole("table", { name: "台账与平台差异" }));
  expect(comparison.getByText("2026-10-19")).toBeVisible();
  expect(comparison.getByText("2026-10-20")).toBeVisible();
});
