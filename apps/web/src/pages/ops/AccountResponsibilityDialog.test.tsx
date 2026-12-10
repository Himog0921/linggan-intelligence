import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { ApiError } from "../../shared/api";
import * as api from "./api";
import { AccountResponsibilityDialog } from "./AccountResponsibilityDialog";

vi.mock("./api", async () => ({
  ...await vi.importActual<typeof import("./api")>("./api"),
  transferNativeAccountResponsibility: vi.fn(),
}));

it("replays the original assignment when the recipient disappears from the list after a lost response", async () => {
  const account: api.Account = {
    ref: "account", source: "imported", platform: "xhs", name: "育儿日记", domainRef: null, profileUrl: null, syncIdentity: "homepage_required",
    deviceCode: null, deviceCodeVersion: 1, followerCount: null, ipLocation: null, currentResponsibleMemberRef: null,
    currentResponsibleName: null, pendingFromMemberRef: null, responsibilityVersion: 1,
    nativeVersion: null, nativeState: null, handle: null, operator: null, status: null, statusVersion: 1,
    health: "not_filled", isRetained: null, notes: null,
  };
  const transfer = vi.mocked(api.transferNativeAccountResponsibility);
  transfer.mockRejectedValueOnce(new ApiError({ kind: "network" })).mockResolvedValueOnce({
    requestRef: "request", outcome: "accepted", code: "accepted", recordRef: "account", resultingVersion: 2, replayed: true,
  });
  const client = new QueryClient();
  const close = vi.fn();
  const onSaved = vi.fn();
  const page = (members: api.ActiveMember[]) => <QueryClientProvider client={client}>
    <AccountResponsibilityDialog account={account} members={members} suggestedRecipient="operator"
      canUnassign={false} close={close} onSaved={onSaved} />
  </QueryClientProvider>;
  const { rerender } = render(page([{ memberRef: "operator", displayName: "小周", role: "operator" }]));
  fireEvent.change(screen.getByLabelText("变更原因"), { target: { value: "分配测试" } });
  fireEvent.click(screen.getByRole("button", { name: "确认分配账号" }));
  await screen.findByRole("alert");
  rerender(page([]));
  fireEvent.click(screen.getByRole("button", { name: "核对并重试" }));
  await waitFor(() => expect(close).toHaveBeenCalledOnce());
  expect(transfer.mock.calls[1]).toEqual(transfer.mock.calls[0]);
  expect(onSaved).toHaveBeenCalledWith("育儿日记的负责人已更新为小周。");
});

const owned: api.Account = {
  ref: "owned", source: "imported", platform: "xhs", name: "专注力研究所", domainRef: null, profileUrl: null, syncIdentity: "homepage_required",
  deviceCode: null, deviceCodeVersion: 1, followerCount: null, ipLocation: null, currentResponsibleMemberRef: "zhou",
  currentResponsibleName: "周木", pendingFromMemberRef: null, responsibilityVersion: 3,
  nativeVersion: null, nativeState: null, handle: null, operator: null, status: null, statusVersion: 1,
  health: "not_filled", isRetained: null, notes: null,
};
const roster: api.ActiveMember[] = [
  { memberRef: "zhou", displayName: "周木", role: "operator" },
  { memberRef: "wu", displayName: "吴悠", role: "operator" },
];
function handover(close = vi.fn()) {
  render(<QueryClientProvider client={new QueryClient()}>
    <AccountResponsibilityDialog account={owned} members={roster} canUnassign={false} close={close} onSaved={vi.fn()} />
  </QueryClientProvider>);
  return close;
}

it("does not preselect the current owner and marks them as not selectable", () => {
  handover();
  const select = screen.getByLabelText("接任成员");
  expect(select).toHaveValue("");
  expect(screen.getByRole("option", { name: /周木.*当前负责人/ })).toBeDisabled();
  expect(screen.getByRole("button", { name: "确认交接账号" })).toBeDisabled();
});

it("keeps the dialog open while a handover result is unconfirmed so the same request can be replayed", async () => {
  vi.mocked(api.transferNativeAccountResponsibility).mockReset().mockRejectedValueOnce(new ApiError({ kind: "network" }));
  const close = handover();
  fireEvent.change(screen.getByLabelText("接任成员"), { target: { value: "wu" } });
  fireEvent.change(screen.getByLabelText("变更原因"), { target: { value: "周木休假" } });
  fireEvent.click(screen.getByRole("button", { name: "确认交接账号" }));
  await screen.findByRole("button", { name: "核对并重试" });
  fireEvent.click(screen.getByRole("button", { name: "取消" }));
  expect(close).not.toHaveBeenCalled();
  expect(screen.getByRole("alert")).toHaveTextContent("结果还没确认");
});

it("asks before discarding a filled-in handover", () => {
  const close = handover();
  fireEvent.change(screen.getByLabelText("变更原因"), { target: { value: "调整分工" } });
  fireEvent.click(screen.getByRole("button", { name: "取消" }));
  expect(close).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "放弃修改" }));
  expect(close).toHaveBeenCalledOnce();
});
