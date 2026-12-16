import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import * as api from "./api";
import type { Publication } from "./api";
import { isDetailActive } from "./receiptStatus";
import { publicationBatchTitle } from "./format";

export const batchLimit = 200;
export type Choice = ReturnType<typeof api.syncCandidates>[number];
export function needsHomepage(account: api.Account) {
  return account.nativeState !== "archived" && account.platform === "xhs" &&
    (account.syncIdentity === "homepage_required" || account.syncIdentity === "short_link");
}
export function hasAuthor(account?: api.Account) {
  return account?.syncIdentity === "identified" || account?.syncIdentity === "duplicate";
}
export function choice(item: Publication): Choice {
  return {
    ref: item.ref, platform: item.platform, accountName: item.account?.name ?? "账号未知", accountRef: item.accountRef ?? "",
    businessDate: item.businessDate, title: publicationBatchTitle(item),
    hasDetail: !!item.sync.lastProjectedAt || item.sync.state === "material_projected",
    hasPreview: item.cover.available,
    issue: item.sync.issue ?? null,
    lastDecisionCode: item.sync.decisionCode ?? item.sync.decision,
    queueState: isDetailActive(item.sync.state)
      ? "queued" : null,
  };
}
export function choiceTitle(item: Choice) {
  return item.title?.trim() || `暂无标题 · ${item.ref.slice(0, 8)}`;
}
export function unsubmitted(item: Choice) {
  return !item.lastDecisionCode && !item.hasDetail && !item.queueState && !item.hasPreview;
}
const previousProblems: Record<string, string> = {
  [api.missingSyncAuthorCode]: "上次缺少作者身份",
  ops_sync_content_identity_unresolved: "上次未识别笔记",
  ops_sync_content_identity_conflict: "上次笔记链接不一致",
  ops_sync_execution_locator_unavailable: "上次缺少有效链接",
  ops_sync_account_unassigned: "上次账号未分配",
  ops_sync_domain_unassigned: "上次未分配业务",
};
export function repairLabel(issue?: string | null) {
  if (issue === "ops_sync_execution_locator_unavailable") return "待补完整链接";
  if (issue === "ops_sync_link_rejected") return "链接已失效";
  if (issue === "ops_sync_duplicate_note") return "重复登记";
  return null;
}

export function choiceStatus(item: Choice, account?: api.Account) {
  const issue = repairLabel(item.issue);
  if (issue) return issue + " · 需核对发布链接";
  const running = item.queueState === "queued" || item.queueState === "leased";
  const facts = item.hasDetail ? item.hasPreview ? "已有详情和预览" : "已有详情，暂无预览"
    : item.hasPreview ? "已有预览" : "";
  const latest = running ? (facts ? "再次同步中" : "同步中")
    : item.lastDecisionCode === api.missingSyncAuthorCode && hasAuthor(account) ? "主页已补，可重试"
    : account && needsHomepage(account) ? "待补账号主页"
    : previousProblems[item.lastDecisionCode ?? ""] ?? (item.queueState === "cancelled" ? "上次已停止" : "");
  return [latest, facts].filter(Boolean).join(" · ") || (unsubmitted(item) ? "未提交" : "已提交，暂无详情");
}

export function useCheckedNotes(scope: string) {
  const [saved, save] = useState({ scope, notes: new Map<string, Choice>() });
  if (saved.scope !== scope) save({ scope, notes: new Map() });
  const notes = saved.notes;
  function toggle(items: Choice[], checked: boolean) {
    const next = new Map(notes);
    for (const item of items) {
      if (checked) next.set(item.ref, item);
      else next.delete(item.ref);
    }
    save({ scope, notes: next });
  }
  return { notes, toggle, clear: () => save({ scope, notes: new Map() }) };
}

// The business day is the Shanghai calendar date, including at UTC day boundaries.
export function shanghaiDate(offset: number) {
  return new Intl.DateTimeFormat("sv-SE", {
    timeZone: "Asia/Shanghai", year: "numeric", month: "2-digit", day: "2-digit",
  }).format(Date.now() + offset * 86_400_000);
}

const ranges = ["本页", "全部结果", "今天", "昨天", "近 7 天", "自定义"] as const;
type Range = typeof ranges[number] | "已勾选";
export interface PickerScope {
  params: Record<string, string>;
  checked: Choice[];
  clear: () => void;
}

export function useSyncPicker(page: readonly Choice[], scope: PickerScope | undefined, preselect: boolean, selecting: boolean) {
  const initial = scope?.checked.length ? scope.checked : preselect ? page : [];
  const [selected, setSelected] = useState(() => new Set(initial.filter(item => !item.issue).map(item => item.ref)));
  const [range, setRange] = useState<Range>(scope?.checked.length ? "已勾选" : "本页");
  const [start, setStart] = useState(scope?.params.from ?? shanghaiDate(-1));
  const [end, setEnd] = useState(scope?.params.to ?? shanghaiDate(-1));
  const online = range !== "本页" && range !== "已勾选";
  const params: Record<string, string> = { ...scope?.params, sync_candidates: "true" };
  delete params.page;
  if (range === "自定义") {
    params.from = start;
    params.to = end;
  } else if (range === "今天" || range === "昨天" || range === "近 7 天") {
    params.from = shanghaiDate(range === "昨天" ? -1 : range === "今天" ? 0 : -6);
    params.to = shanghaiDate(range === "昨天" ? -1 : 0);
  }
  const invalid = range === "自定义" && (!start || !end || start > end);
  const url = api.url("publications", params);
  const query = useQuery({
    queryKey: ["ops", "publications", "sync-picker", url],
    queryFn: ({ signal }) => api.get(url, api.syncCandidates, signal),
    enabled: !!scope && online && !invalid && selecting,
    refetchOnWindowFocus: false,
    retry: false,
  });
  const waiting = online && query.isFetching;
  const failed = online && query.isError;
  const items = range === "已勾选" ? scope?.checked ?? [] : range === "本页" ? page :
    invalid || waiting || failed ? [] : query.data ?? [];
  const eligible = items.filter(item => !item.issue);
  const chosen = eligible.filter(item => selected.has(item.ref));
  const clear = () => setSelected(new Set());
  const select = (rows: readonly Choice[]) => setSelected(new Set(rows.filter(item => !item.issue).map(item => item.ref)));
  function toggle(id: string, checked: boolean) {
    const next = new Set(selected);
    if (checked) next.add(id); else next.delete(id);
    setSelected(next);
  }
  return {
    items, eligible, chosen, selected, toggle, select, clear, range, online,
    options: scope ? scope.checked.length ? ["已勾选" as const, ...ranges] : ranges : [],
    switchTo: (value: Range) => { if (value !== range) { setRange(value); clear(); } },
    start: params.from, end: params.to,
    changeStart: (value: string) => { setStart(value); clear(); },
    changeEnd: (value: string) => { setEnd(value); clear(); },
    invalid, waiting, failed, retry: query.refetch,
    ready: chosen.length > 0 && chosen.length <= batchLimit && chosen.length === selected.size,
  };
}
