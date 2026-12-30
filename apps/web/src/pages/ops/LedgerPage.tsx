import { diagnoses } from '../insights/model';
import { WorkMark } from '../insights/WorkSemantics';
import { usePublicationReviews, type Review } from './usePublicationReviews';
import { PublicationReview } from './PublicationReview';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { useOpsLeave } from './useOpsLeave';
import { ActionButton } from '../../shared/ActionButton';
import { formatCountBoundary, humanMoment } from '../../shared/formatting';
import { FindField } from '../../shared/FindField';
import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import * as api from "./api";
import * as f from "./format";
import {
  Dialog,
  CoverClickRate,
  Empty,
  External,
  Missing,
  NumberCell,
  Status,
  Tag,
  Tabs,
  TextCell,
} from "./ui";
import { c, peopleTabs } from "./styles";
import { NativeAccountDialog } from "./NativeAccountDialog";
import { NativePublicationBatchDialog } from "./NativePublicationBatchDialog";
import { NativeDailyDialog } from "./NativeDailyDialog";
import { NativePublicationEditDialog, NativePublicationLifecycleDialog } from "./NativePublicationEditDialog";
import { NativeViewBatchDialog } from "./NativeViewBatchDialog";
import { AccountResponsibilityDialog } from "./AccountResponsibilityDialog";
import { readPendingResponsibility, type ResponsibilityAccount } from "./pendingResponsibility";
import { ImportedAccountEditDialog, ImportedAccountStatusDialog, NativeAccountArchiveDialog, NativeAccountEditDialog } from "./NativeAccountLifecycleDialog";
import { PersonName } from "./PersonName";
import { isDetailActive } from "./receiptStatus";
import { choice, repairLabel, choiceTitle, hasAuthor, needsHomepage, useCheckedNotes, type Choice, type PickerScope } from "./syncSelection";
import { PublicationSyncDialog } from "./PublicationSyncDialog";
import { RowActions, type RowAction, type RowMenuItem } from "./RowActions";
import { FieldAdoptionTag, HistoricalOwnerTag, MediaTag, PublicationCover, PublicationDetail, PublicationPreview, type PublicationAuthorAction } from "./PublicationDetail";
import type { LedgerKind } from "./OpsPage";
type Column = { title: string; name: string; numeric?: boolean; group?: string; pin?: "left" | "right" };
// 列按用途分组：先识别对象，再看表现，再看归属与资料；操作固定在最右。
const ledgerColumns: Record<LedgerKind, Column[]> = {
  publications: [
    { title: "日期", name: "date", group: "发布", pin: "left" },
    { title: "平台", name: "platform", group: "发布", pin: "left" },
    { title: "标题", name: "title", group: "发布", pin: "left" },
    { title: "阅读量", name: "views", numeric: true, group: "表现" },
    { title: "封面点击率", name: "rate", numeric: true, group: "表现" },
    { title: "复盘", name: "review", group: "表现" },
    { title: "点赞", name: "number", numeric: true, group: "表现" },
    { title: "收藏", name: "number", numeric: true, group: "表现" },
    { title: "评论", name: "number", numeric: true, group: "表现" },
    { title: "账号", name: "account", group: "归属" },
    { title: "运营人", name: "person", group: "归属" },
    { title: "数据状态", name: "state", group: "归属" },
    { title: "媒体", name: "media", group: "资料" },
    { title: "发布链接", name: "link", group: "资料" },
    { title: "正文", name: "body", group: "资料" },
    { title: "操作", name: "publication-actions", pin: "right" },
  ],
  accounts: [
    { title: "序号", name: "ordinal", numeric: true, group: "账号" },
    { title: "平台", name: "platform", group: "账号" },
    { title: "账号名称", name: "title", group: "账号" },
    { title: "当前负责人", name: "person", group: "账号" },
    { title: "账号状态", name: "status", group: "账号" },
    { title: "粉丝", name: "followers", numeric: true, group: "运营" },
    { title: "保留", name: "flag", group: "运营" },
    { title: "账号健康", name: "health", group: "运营" },
    { title: "设备编号", name: "code", group: "资料" },
    { title: "IP所在地", name: "code", group: "资料" },
    { title: "账号备注", name: "body", group: "资料" },
    { title: "操作", name: "row-actions", pin: "right" },
  ],
  daily: [
    { title: "运营人", name: "person" },
    { title: "执行状态", name: "execution" },
    { title: "发布", name: "number", numeric: true, group: "当天" },
    { title: "打开", name: "number", numeric: true, group: "当天" },
    { title: "加微", name: "number", numeric: true, group: "当天" },
    { title: "推卡数", name: "number", numeric: true, group: "当天" },
    { title: "添加率", name: "rate-bar", numeric: true, group: "当天" },
    { title: "爆款", name: "number", numeric: true, group: "当天" },
    { title: "月累计加微", name: "number", numeric: true, group: "本月累计" },
    { title: "月累计发布", name: "number", numeric: true, group: "本月累计" },
    { title: "操作", name: "row-actions" },
  ],
};
const taskColumns: Column[] = [
  { title: "平台", name: "platform" },
  { title: "账号名称", name: "account" },
  { title: "当前负责人", name: "operator" },
  { title: "操作", name: "actions" },
];
/** 数字列右对齐，固定列贴边。 */
function cellClass(list: Column[], i: number, kind: LedgerKind, task = false) {
  if (task) return undefined;
  const col = list[i];
  if (!col) return undefined;
  const names = [
    ...(col.numeric ? ["ops-number"] : []),
    ...(col.pin ? [`ops-pin-${col.pin}`, `ops-pin-${kind}-${i}`] : []),
  ];
  return names.length ? c(...names) : undefined;
}
/** 把连续同组的列合成一个分组表头单元。 */
function columnGroups(list: Column[]) {
  const groups: { label: string; span: number; start: number }[] = [];
  list.forEach((col, i) => {
    const last = groups.at(-1);
    if (last && col.group && last.label === col.group) last.span += 1;
    else groups.push({ label: col.group ?? "", span: 1, start: i });
  });
  return groups;
}
const titles: Record<string, string> = {
  账号健康: "改为运营手动填写，录入功能上线后开放",
  执行状态:
    "日报填写状态和发布状态分别显示。待补阅读量表示当天的小红书帖子满 7 天仍未填写阅读量。",
  发布: "该运营人当天的发布登记条数，重复登记只算一次",
  打开: "工作台原值；工作台默认填 0，0 和没填分不开",
  加微: "工作台原值；工作台默认填 0，0 和没填分不开",
  添加率: "加微 ÷ 打开",
  爆款: "当天发布的小红书帖子中，最新阅读量不少于 5000 的篇数",
};
export function LedgerPage({
  kind,
  business,
  viewerRef = '',
  pushCardsOnly = false,
  role = '',
}: {
  kind: LedgerKind;
  business: string;
  viewerRef?: string;
  pushCardsOnly?: boolean;
  role?: string;
}) {
  const [params, setParams] = useSearchParams();
  const operator = params.get("operator") || "";
  // 账号管理按当前负责人筛（成员编号，重名也能区分）；发布记录、每日数据仍按发布人/日报运营人。
  const responsible = kind === "accounts" ? params.get("responsible") || "" : "";
  const pendingFrom = kind === "accounts" ? params.get("pending_from") || "" : "";
  const assignedTo = kind === "accounts" && role === "admin" ? params.get("assign_to") || "" : "";
  const accountTask = Boolean(assignedTo || pendingFrom);
  const accountRef = kind === "publications" ? params.get("account_ref") : null;
  const publicationRef = kind === "publications" ? params.get("publication_ref") : null;
  const [dates, setDates] = useState(false);
  const [cover, setCover] = useState<api.Publication | null>(null);
  const [detailBasis, setDetailBasis] = useState(false);
  const [openedItem, setDetail] = useState<api.Publication | null>(null);
  const [newAccount, setNewAccount] = useState(false);
  const [newPublication, setNewPublication] = useState<api.Account[] | null>(null);
  const [sync, setSync] = useState<{ publications: readonly Choice[]; scope?: PickerScope; requestRef?: string; preselect?: boolean; key?: string } | null>(null);
  const [newDaily, setNewDaily] = useState(false);
  const [editDaily, setEditDaily] = useState<api.Daily | null>(null);
  const deletedPublications = kind === "publications" && params.get("deleted") === "true";
  const [editedPublication, setEditedPublication] = useState<{ item: api.Publication; focusLink?: boolean; returnToDetail?: boolean } | null>(null);
  const [publicationLifecycle, setPublicationLifecycle] = useState<api.Publication | null>(null);
  const [publicationNotice, setPublicationNotice] = useState("");
  const [correctedPublication, setCorrectedPublication] = useState<api.Publication | null>(null);
  const [batchViews, setBatchViews] = useState<readonly api.Publication[] | null>(null);
  const [recovery, setRecovery] = useState(() => kind === "accounts" ? readPendingResponsibility(viewerRef) : null);
  const [responsibilityAccount, setResponsibilityAccount] = useState<ResponsibilityAccount | null>(recovery?.account ?? null);
  const [assignmentAll, setAssignmentAll] = useState(false);
  const [responsibilityNotice, setResponsibilityNotice] = useState<{ scope: string; message: string } | null>(null);
  const responsibilityScope = `${business}:${assignedTo}:${pendingFrom}`;
  const [editingAccount, setEditingAccount] = useState<api.Account | null>(null);
  const [statusAccount, setStatusAccount] = useState<api.Account | null>(null);
  const [lifecycleAccount, setLifecycleAccount] = useState<{ account: api.Account; restore: boolean } | null>(null);
  const wrap = useRef<HTMLDivElement>(null);
  const query = Object.fromEntries(params);
  if (deletedPublications || query.platform === "douyin") delete query.diagnosis;
  const pubs = useQuery({
    queryKey: ["ops", "publications", business, params.toString()],
    queryFn: ({ signal }) =>
      api.get(
        api.url("publications", { ...query, domain: business }),
        api.publications,
        signal,
      ),
    enabled: kind === "publications",
    refetchInterval: ({ state }) => !sync && state.status === "success" && state.data?.items.some(row =>
      isDetailActive(row.sync.state) || row.media.state === "processing" ||
      (row.media.state === "waiting_for_slots" && row.sync.state === "material_projected")
    ) ? 30000 : false,
  });
  const client = useQueryClient();
  const rowDetail = openedItem && pubs.data?.items.find(row => row.ref === openedItem.ref);
  const readDetail = useQuery({
    queryKey: ["ops", "publications", business, "detail", openedItem?.ref],
    queryFn: async ({ signal }) => {
      const data = await api.get(api.url("publications", {
        domain: business, publication_ref: openedItem!.ref, deleted: openedItem!.deleted ? "true" : "",
      }), api.publications, signal);
      return data.items.find(row => row.ref === openedItem!.ref) ?? null;
    },
    enabled: !!openedItem && kind === "publications" && !rowDetail,
  });
  const detail = rowDetail ?? (openedItem && readDetail.data);
  const rows = pubs.data?.items ?? [];
  const reviews = usePublicationReviews(detail && !rowDetail ? [...rows, detail] : rows, viewerRef);
  const detailReview = detail ? reviews.get(detail.ref) : undefined;
  const diagnosisChanged = !!query.diagnosis && rows.some(row => {
    const evaluation = reviews.get(row.ref)?.summary?.evaluation;
    return evaluation && evaluation.diagnosis !== query.diagnosis;
  });
  const refetchPublications = pubs.refetch;
  useEffect(() => {
    if (diagnosisChanged) void refetchPublications();
  }, [diagnosisChanged, query.diagnosis, refetchPublications]);
  const accounts = useQuery({
    // 发布记录页的运营人页签筛的是发布人，不能拿去缩小「新增发布」可选的账号。
    queryKey: ["ops", "accounts", business, responsible, pendingFrom],
    queryFn: ({ signal }) =>
      api.get(
        api.url("accounts", { domain: business, responsible, pending_from: pendingFrom }),
        api.accounts,
        signal,
      ),
    enabled: kind === "accounts" || kind === "publications",
  });
  const daily = useQuery({
    queryKey: ["ops", "daily", business, operator],
    queryFn: ({ signal }) =>
      api.get(
        api.url("daily", { domain: business, operator }),
        api.daily,
        signal,
      ),
    enabled: kind === "daily",
  });
  const members = useQuery({
    queryKey: ["ops", "members"],
    queryFn: ({ signal }) => api.get("/api/local/ops/members", api.members, signal),
  });
  const result =
    kind === "publications" ? pubs : kind === "accounts" ? accounts : daily;
  const data = result.data;
  const filtered = [
    "operator",
    "platform",
    "account",
    "account_ref",
    "publication_ref",
    "deleted",
    "from",
    "to",
    "views",
    "diagnosis",
  ].some((k) => params.get(k));
  function update(values: Record<string, string>, page = false) {
    const next = new URLSearchParams(params);
    for (const [k, v] of Object.entries(values)) {
      if (v) next.set(k, v);
      else next.delete(k);
    }
    if (!page) next.delete("page");
    setParams(next, { replace: true });
    if (wrap.current) {
      wrap.current.scrollTop = 0;
    }
  }
  useEffect(() => {
    if (
      pubs.data &&
      pubs.data.items.length === 0 &&
      pubs.data.total > 0 &&
      pubs.data.page > 1
    ) {
      const next = new URLSearchParams(params);
      next.delete("page");
      setParams(next, { replace: true });
    }
  }, [pubs.data, params, setParams]);
  const failures = [
    result.isError
      ? `${kind === "publications" ? "发布记录" : kind === "accounts" ? "账号" : "每日数据"}（${api.reason(result.error)}）`
      : "",
  ].filter(Boolean);
  const operators = kind === "accounts" ? [] : (pubs.data ?? daily.data)?.operators || (operator ? [operator] : []);
  const responsibleTabs = [["", "全部"] as const, ...(accounts.data?.responsibles ?? []).map((tab, _, all) =>
    [tab.memberRef, <PersonName memberRef={tab.memberRef} name={all.some(other =>
      other.memberRef !== tab.memberRef && other.displayName === tab.displayName)
      ? `${tab.displayName}（${tab.memberRef.slice(0, 4)}）` : tab.displayName} />] as const)];
  const people = peopleTabs(operators).map(([value, name]) => [value, value ? <PersonName
    name={name} memberRef={members.data?.find(member => member.displayName === name)?.memberRef} /> : name] as const);
  useEffect(() => {
    if (accountTask || !responsible || !accounts.isSuccess || accounts.isFetching ||
        accounts.data.responsibles.some(tab => tab.memberRef === responsible)) return;
    setParams(previous => {
      const next = new URLSearchParams(previous);
      next.delete("responsible");
      return next;
    }, { replace: true });
  }, [accountTask, accounts.data, accounts.isFetching, accounts.isSuccess, responsible, setParams]);
  const assignedMember = members.data?.find(member => member.memberRef === assignedTo);
  const visibleAccounts = accounts.data?.items.filter(item =>
    !assignedTo || item.nativeState !== "archived" && (assignmentAll || !item.currentResponsibleMemberRef),
  ) ?? [];
  const [onlyMissing, setOnlyMissing] = useState(false);
  const missingAccounts = visibleAccounts.filter(needsHomepage);
  const filterMissing = kind === "accounts" && !accountTask && onlyMissing;
  const accountItems = filterMissing ? missingAccounts : visibleAccounts;
  const publishable = accounts.data?.items.filter(account => account.nativeState !== "archived") ?? [];
  const canManageAccount = (account: api.Account) => role === "admin" || Boolean(account.currentResponsibleMemberRef &&
    (account.currentResponsibleMemberRef === viewerRef || role === "lead" &&
      members.data?.some(member => member.memberRef === account.currentResponsibleMemberRef)));
  const syncAccounts = new Map(publishable.filter(canManageAccount).map(item => [item.ref, item]));
  function recoverAuthor(publication: Choice): PublicationAuthorAction | undefined {
    const account = syncAccounts.get(publication.accountRef);
    if (!account) return undefined;
    if (hasAuthor(account)) {
      return { label: "重试这条发布", run: () => {
        setDetail(null);
        setSync({ publications: [publication], preselect: true, key: crypto.randomUUID() });
      } };
    }
    return { label: "补全账号主页", run: () => {
      setDetail(null);
      setEditingAccount(account);
    } };
  }
  const syncPublications = pubs.data?.items.filter(item =>
    !item.deleted && item.source === "native" && item.accountRef &&
      (role === "admin" || syncAccounts.has(item.accountRef)),
  ).map(choice) ?? [];
  const selectable = syncPublications.filter(item => !item.issue);
  async function currentPublication(ref: string) {
    const data = await api.get(api.url("publications", { domain: business, publication_ref: ref }), api.publications);
    return data.items.find(row => row.ref === ref && row.source === "native" && !row.deleted);
  }
  async function repairLink(note: Choice) {
    setSync(null);
    setCorrectedPublication(null);
    try {
      const item = await currentPublication(note.ref);
      if (item?.accountRef && syncAccounts.has(item.accountRef)) {
        setPublicationNotice("");
        setEditedPublication({ item, focusLink: true });
      } else setPublicationNotice("当前账号无法修改这条发布，请联系负责人。");
    } catch {
      setPublicationNotice("暂时无法读取这条发布，请重新打开后核对链接。");
    }
  }
  const syncFilters = new URLSearchParams(params);
  syncFilters.delete("page");
  const checked = useCheckedNotes(syncFilters.toString());
  const checkedCount = formatCountBoundary(checked.notes.size).display;
  const here = selectable.filter(item => checked.notes.has(item.ref)).length;
  const syncAvailable = role === "admin" || syncAccounts.size > 0;
  const followerTop = Math.max(0, ...accountItems.map(item => item.followerCount ?? 0));
  const followerScale = followerTop > 0 ? Math.log10(followerTop + 1) : 0;
  const scopedAccount = accountRef ? accounts.data?.items.find(item => item.ref === accountRef) : null;
  const awaitingAssignment = role === "operator" && business === "all" && !operator && !responsible && accounts.isSuccess && accounts.data.items.length === 0;
  const columnList = accountTask ? taskColumns : kind === "daily" && pushCardsOnly
    ? ledgerColumns.daily.filter(column => !["打开", "加微", "添加率", "月累计加微"].includes(column.title))
    : ledgerColumns[kind];
  const columnTitles = columnList.map(col => col.title);
  const noAccountGuidance = "新增运营账号或由管理员分配后，即可登记发布。";
  const addAccountButton = <ActionButton type="button" onClick={() => setNewAccount(true)}>
    <IntelligenceIcon name="add" size={16}/>新增账号
  </ActionButton>;
  const accountDialog = newAccount
    ? <NativeAccountDialog domainRef={business} close={() => setNewAccount(false)} />
    : null;
  if (awaitingAssignment && !responsibilityAccount && (kind === "accounts" || kind === "publications" && !filtered && pubs.isSuccess && pubs.data.total === 0)) {
    return <>
      <section className={c("ops-task-context")} aria-labelledby="ops-assignment-wait">
        <div><h2 id="ops-assignment-wait">暂无负责的运营账号</h2><p>{noAccountGuidance}</p></div>
        {kind === "accounts" && !accountTask ? addAccountButton : null}
      </section>
      {accountDialog}
    </>;
  }

  return (
    <>
      {accountTask ? <section className={c("ops-task-context")} aria-label="账号任务">
        <div>
          <strong>{pendingFrom ? "接管离职成员的账号" : assignedMember ? `为${assignedMember.displayName}分配账号` : "分配账号"}</strong>
          <p>{pendingFrom ? "选择一个待接管账号，指定新的负责人。" : assignedMember ? "选择待分配账号，也可以查看已有负责人的账号。" : members.isSuccess ? "该成员当前不可分配账号，请返回团队名册核对。" : "正在核对接任成员…"}</p>
        </div>
        <div className={c("ops-task-actions")}>
          {assignedMember ? <ActionButton aria-pressed={assignmentAll} onClick={() => setAssignmentAll(value => !value)}>{assignmentAll ? "只看待分配" : "显示全部可分配账号"}</ActionButton> : null}
          <a href="/settings/team">返回团队名册</a>
          <a href="/ops/accounts">查看全部账号</a>
        </div>
      </section> : null}
      {kind === "accounts" && responsibilityNotice?.scope === responsibilityScope ? <p className={c("ops-task-result")} role="status">{responsibilityNotice.message}</p> : null}
      {kind === "publications" && publicationNotice ? <div className={c("ops-task-result", "ops-link-correction")}>
        <span role="status">{publicationNotice}</span>
        {correctedPublication ? <ActionButton onClick={() => setSync({
          publications: [choice(correctedPublication)], preselect: true,
        })}>同步此条</ActionButton> : null}
      </div> : null}
      {scopedAccount ? <section className={c("ops-task-context")} aria-label="当前账号">
        <div><strong>{scopedAccount.name}</strong><p>当前负责 · {scopedAccount.currentResponsibleName ? <PersonName name={scopedAccount.currentResponsibleName} memberRef={scopedAccount.currentResponsibleMemberRef} /> : "待分配"}</p></div>
        <a href="/ops/accounts">返回账号管理</a>
      </section> : null}
      <div
        className={c(
          "ops-toolbar",
          "ops-ledger-toolbar",
          ...(kind === "publications" ? ["ops-toolbar-stacked"] : []),
        )}
      >
        <div className={c("ops-tools")}>
          {kind === "publications" ? (
            <>
              <FindField formId="ops-account-search" inputId="ops-account" name="account" className={c('ops-find')}
                label="搜索账号" value={params.get('account') || ''} placeholder="账号名称" maxLength={200}
                contextKey={business} trigger="submit" onCommit={account => update({ account })} shortcut submitLabel="搜索" />
              <nav className={c("ops-tabs", "ops-platforms")} aria-label="平台">
                {[
                  ["", "总数据"],
                  ["douyin", "抖音"],
                  ["xhs", "小红书"],
                ].map(([value = "", text]) => (
                  <button
                    type="button"
                    key={value}
                    aria-pressed={(params.get("platform") || "") === value}
                    onClick={() => update({ platform: value, diagnosis: value === "douyin" ? "" : params.get("diagnosis") || "" })}
                  >
                    {text}
                  </button>
                ))}
              </nav>


              <ActionButton
                type="button"
                id="ops-date-open"
                onClick={() => setDates(true)}
              >
                <IntelligenceIcon name="filter" size={16}/>{params.get("from") || params.get("to")
                  ? `${params.get("from") || "开始"} ~ ${params.get("to") || "结束"}`
                  : "日期范围"}
              </ActionButton>
              {!deletedPublications && params.get("platform") !== "douyin" && <select aria-label="复盘建议"
                value={params.get("diagnosis") || ""} onChange={event => update({ diagnosis: event.target.value })}>
                <option value="">全部复盘建议</option>
                {Object.entries(diagnoses).map(([key, label]) => <option key={key} value={key}>{label}</option>)}
              </select>}
              <ActionButton
                type="button"
                id="ops-pending"
                aria-pressed={params.get("views") === "pending"}
                onClick={() =>
                  update({
                    views: params.get("views") === "pending" ? "" : "pending",
                  })
                }
              >
                待补阅读量
              </ActionButton>
            </>
          ) : kind === "accounts" ? (
            <span
              id="ops-account-counts"
              className={c("ops-counts")}
              aria-live="polite"
            >
              {accounts.data
                ? pendingFrom ? `待接管 ${accountItems.length} 个账号` : assignedTo ? `可选账号 ${accountItems.length} 个` : `总账号 ${accounts.data.total} · 运营中 ${accounts.data.active}`
                : ""}
            </span>
          ) : (
            <span className={c("ops-counts")}>
              迁入自内容工作台 · 发布数按发布记录自动统计
            </span>
          )}
          {kind === "accounts" && !accountTask && visibleAccounts.length ? <StatusMix items={visibleAccounts} /> : null}
          {kind === "accounts" && !accountTask && (onlyMissing || missingAccounts.length > 0) ? (
            <ActionButton type="button" aria-pressed={onlyMissing} onClick={() => setOnlyMissing(!onlyMissing)}>
              待补主页（{formatCountBoundary(missingAccounts.length).display}）
            </ActionButton>
          ) : null}
          {accountRef && !scopedAccount ? <span>当前账号的发布</span> : null}
          {publicationRef ? <ActionButton type="button" onClick={() => update({ publication_ref: "" })}>查看全部发布记录</ActionButton> : null}
          {kind === "publications" ? (
            <>
              <ActionButton type="button" aria-pressed={deletedPublications}
                onClick={() => { setPublicationNotice(""); update({ deleted: deletedPublications ? "" : "true", views: "", diagnosis: "" }); }}>
                {deletedPublications ? "返回发布记录" : "已删除"}
              </ActionButton>
              {!deletedPublications ? <>
              <ActionButton type="button" disabled={!publishable.length} title={!publishable.length ? accounts.data?.items.length ? "当前业务的账号都已归档" : "当前业务没有可用账号" : undefined} onClick={() => setNewPublication(publishable)}>
                <IntelligenceIcon name="add" size={16}/>新增发布
              </ActionButton>
              <ActionButton type="button" disabled={!syncAvailable}
                title="选择要同步的发布记录"
                onClick={() => setSync({ publications: syncPublications, scope: {
                  params: { ...Object.fromEntries(syncFilters), domain: business },
                  checked: [...checked.notes.values()], clear: checked.clear,
                } })}>
                <IntelligenceIcon name="refresh" size={16}/>{checked.notes.size ? `同步数据（${checkedCount}）` : "同步数据"}
              </ActionButton>
              <ActionButton type="button" disabled={!pubs.data?.items.length} title={!pubs.data?.items.length ? "当前筛选下没有可选择的发布记录" : undefined} onClick={() => { if (pubs.data) setBatchViews(pubs.data.items); }}>
                批量补阅读量
              </ActionButton>
              </> : null}
            </>
          ) : kind === "accounts" && !accountTask ? (
            addAccountButton
          ) : kind === "daily" ? (
            <ActionButton type="button" onClick={() => setNewDaily(true)}>
              <IntelligenceIcon name="add" size={16}/>填写日报
            </ActionButton>
          ) : null}
        </div>
        {!accountTask ? <Tabs
          id="ops-operators"
          label={kind === "accounts" ? "当前负责人" : "运营人"}
          values={kind === "accounts" ? responsibleTabs : people}
          current={kind === "accounts" ? responsible : operator}
          onSelect={(value) => update(kind === "accounts" ? { responsible: value } : { operator: value })}
        /> : null}
      </div>
      <Status
        error={failures.length > 0}
        retry={
          failures.length
            ? () => {
                void result.refetch();
              }
            : undefined
        }
      >
        {failures.length
          ? `${failures.join("、")}读取失败，可以重试；筛选条件保持不变。`
          : result.isPending && kind === "publications" ? "正在读取发布记录…" : null}
      </Status>
      <div
        ref={wrap}
        data-ops-table
        className={c("ops-table-wrap")}
        tabIndex={0}
        aria-label={`${kind === "publications" ? "发布记录" : kind === "accounts" ? "账号" : "每日数据"}表格，可横向滚动`}
        aria-busy={result.isFetching}
      >
        <table className={c("ops-table", "ops-ledger-table", accountTask ? "ops-accounts-task" : `ops-${kind}`)} data-grouped={!accountTask && columnList.some(col => col.group) || undefined}>
          <colgroup>
            {columnList.map((col, i) => (
              <col key={i} className={c(`ops-col-${col.name}`)} />
            ))}
          </colgroup>
          <thead>
            {!accountTask && columnList.some(col => col.group) ? <tr className={c("ops-group-row")}>
              {columnGroups(columnList).map(group => (
                <th key={group.start} scope={group.label ? "colgroup" : undefined} colSpan={group.span}
                  className={c(...(columnList[group.start]?.pin ? [`ops-pin-${columnList[group.start]?.pin}`, `ops-pin-${kind}-${group.start}`] : []))}>
                  {group.label}
                </th>
              ))}
            </tr> : null}
            <tr>
              {columnList.map((col, i) => (
                <th
                  key={col.title}
                  scope="col"
                  className={cellClass(columnList, i, kind, accountTask)}
                  title={titles[col.title]}
                >
                  {kind === "publications" && i === 0 && !deletedPublications ? <span className={c("ops-stack")}>
                    <input type="checkbox" className={c("ops-note-check")} aria-label="全选本页可同步笔记"
                      disabled={!selectable.length} checked={here > 0 && here === selectable.length}
                      ref={el => { if (el) el.indeterminate = here > 0 && here < selectable.length; }}
                      onChange={e => checked.toggle(selectable, e.target.checked)}/>
                    {col.title}
                  </span> : col.title}
                </th>
              ))}
            </tr>
          </thead>
          <tbody id="ops-rows">
            {result.isError ? null : kind === "publications" &&
              pubs.data?.items.length ? (
              pubs.data.items.map((item, i, list) => (
                <PublicationRow
                  review={reviews.get(item.ref)}
                  key={item.ref}
                  item={item}
                  repeatDate={i > 0 && list[i - 1]?.businessDate === item.businessDate}
                  openCover={setCover}
                  openDetail={(item, basis = false) => { setDetailBasis(basis); setDetail(item); }}
                  edit={item => { setPublicationNotice(""); setCorrectedPublication(null); setEditedPublication({ item }); }}
                  lifecycle={item => { setPublicationNotice(""); setCorrectedPublication(null); setPublicationLifecycle(item); }}
                  authorKnown={hasAuthor(syncAccounts.get(item.accountRef ?? ""))}
                  showHistoricalOwner={role === "admin"}
                  openSync={requestRef => setSync({ publications: list.filter(item => item.source === "native" && !item.deleted).map(choice), requestRef })}
                  selectable={selectable.some(note => note.ref === item.ref)}
                  checked={checked.notes.has(item.ref)} toggle={value => checked.toggle([choice(item)], value)}
                />
              ))
            ) : kind === "accounts" && accountItems.length ? (
              accountItems.map((item, i) => (
                <AccountRow key={item.ref} item={item} index={i} followerScale={followerScale} transfer={setResponsibilityAccount} edit={setEditingAccount} editStatus={setStatusAccount} lifecycle={(account, restore) => setLifecycleAccount({ account, restore })} task={accountTask} ready={members.isSuccess && (!assignedTo || !!assignedMember)}
                  canEdit={canManageAccount(item)}
                  canTransfer={role === 'admin' || role === 'lead' && (members.data ?? []).some(member => member.memberRef !== item.currentResponsibleMemberRef)} />
              ))
            ) : kind === "daily" && daily.data && (daily.data.items.length > 0 || daily.data.progress.length > 0) ? (
              dailyGroups(daily.data).map((group, gi, groups) => [
                <DailyHeader key={`day-${group.date}`} group={group} columns={columnList.length} first={gi === 0}
                  truncated={gi === groups.length - 1 && daily.data.items.length >= daily.data.limit} />,
                ...group.items.map(item => (
                  <DailyRow key={item.ref} item={item} edit={setEditDaily} viewerPushCardsOnly={pushCardsOnly} canEdit={!!viewerRef && item.memberRef === viewerRef} />
                )),
              ])
            ) : data && !result.isFetching ? (
              <Empty
                columns={columnTitles.length}
                text={
                  filterMissing ? "当前筛选下没有待补主页的小红书账号。" : awaitingAssignment
                    ? noAccountGuidance
                    : !data.asOf && !assignedTo && !pendingFrom
                    ? "还没有迁入数据。"
                    : kind === "publications"
                      ? accountRef && params.get("views") === "pending"
                        ? "当前没有可补录的发布。"
                        : filtered
                        ? "没有符合条件的发布记录。"
                        : "没有发布记录。"
                      : kind === "accounts"
                        ? pendingFrom ? business === "all" ? "待接管清单已清空。" : "当前业务没有待接管账号。" : assignedTo && !assignmentAll ? "当前没有待分配账号，可查看已有负责人的账号。" : "当前筛选下没有账号。"
                        : "当前筛选下没有每日数据。"
                }
                action={
                  kind === "publications" && filtered ? (
                    <ActionButton
                      type="button"
                      onClick={() => {
                        update({
                          operator: "",
                          platform: "",
                          account: "",
                          account_ref: "",
                          publication_ref: "",
                          from: "",
                          to: "",
                          diagnosis: "",
                          views: "",
                        });
                      }}
                    >
                      清除筛选
                    </ActionButton>
                  ) : null
                }
              />
            ) : null}
          </tbody>
        </table>
      </div>
      {kind === "publications" ? (
        <nav className={c("ops-pagination")} aria-label="发布记录分页">
          <span id="ops-page-summary" aria-live="polite">
            {pubs.data && !pubs.isError
              ? `第 ${pubs.data.page} / ${Math.max(pubs.data.totalPages, 1)} 页 · 共 ${pubs.data.total.toLocaleString("zh-CN")} 条 · 每页最多 ${pubs.data.pageSize} 条`
              : ""}
          </span>
          {checked.notes.size > 0 ? <ActionButton size="compact" variant="quiet" onClick={checked.clear}>清空已选（{checkedCount}）</ActionButton> : null}
          <ActionButton
            type="button"
            id="ops-prev"
            disabled={pubs.isFetching || !pubs.data || pubs.data.page <= 1}
            onClick={() =>
              update({ page: String((pubs.data?.page || 1) - 1) }, true)
            }
          >
            <IntelligenceIcon name="prev" size={16}/>上一页
          </ActionButton>
          <ActionButton
            type="button"
            id="ops-next"
            disabled={
              pubs.isFetching ||
              !pubs.data ||
              pubs.data.page >= Math.max(pubs.data.totalPages, 1)
            }
            onClick={() =>
              update({ page: String((pubs.data?.page || 1) + 1) }, true)
            }
          >
            <IntelligenceIcon name="next" size={16}/>下一页
          </ActionButton>
        </nav>
      ) : (
        <p className={c("ops-footnote")}>
          {kind === "accounts"
            ? "只列在台账的账号；已在工作台删除的账号只出现在发布记录里，标「已停用」。账号健康改为运营手动填写，录入功能上线后开放。"
            : pushCardsOnly ? "显示最近 200 行。推卡数填 0 表示当天没有推卡。" : "显示最近 200 行。迁入记录中的打开、加微保留工作台原值。"}
        </p>
      )}
      {dates ? (
        <DateDialog
          from={params.get("from") || ""}
          to={params.get("to") || ""}
          close={() => setDates(false)}
          save={(from, to) => {
            update({ from, to });
            setDates(false);
          }}
        />
      ) : null}
      {openedItem && !detail && <Dialog label="发布记录详情" className="ops-publication-detail" onClose={() => setDetail(null)}>
        <div className={c("ops-dialog-body")}>
          <p role="status">{readDetail.isError ? "暂时无法读取这条发布。" : readDetail.isSuccess ? "这条发布已不可用。" : "正在读取发布记录…"}</p>
          {readDetail.isError && <ActionButton onClick={() => void readDetail.refetch()}>重试</ActionButton>}
          <ActionButton onClick={() => setDetail(null)}>关闭详情</ActionButton>
        </div>
      </Dialog>}
      {detail ? <PublicationDetail detail={detail} datePending={detailReview?.summary?.evaluation?.maturity === "date_pending"}
        review={<PublicationReview review={detailReview} member={viewerRef} item={detail} showBasis={detailBasis}/>}
        editData={detailReview && detail.account ? () => { setDetail(null); setEditedPublication({ item: detail, returnToDetail: true }); } : undefined}
        isAdmin={role === "admin"} close={() => setDetail(null)}
        authorAction={detail.source === "native" && !detail.deleted && detail.sync.decisionCode === api.missingSyncAuthorCode ? recoverAuthor(choice(detail)) : undefined}
        correctLink={detail.source === "native" && !detail.deleted && detail.account &&
          (role === "admin" || publishable.some(account => account.ref === detail.accountRef)) ? () => {
            setDetail(null);
            setPublicationNotice("");
            setCorrectedPublication(null);
            setEditedPublication({ item: detail, focusLink: true });
          } : undefined} /> : null}
      {accountDialog}
      {newPublication ? <NativePublicationBatchDialog accounts={newPublication} close={() => setNewPublication(null)} /> : null}
      {sync ? <PublicationSyncDialog key={sync.key ?? sync.requestRef} publications={sync.publications} requestRef={sync.requestRef} preselect={sync.preselect} scope={sync.scope}
        close={() => setSync(null)} repairLink={repairLink} authorAction={recoverAuthor} accounts={syncAccounts} viewerRef={viewerRef} /> : null}
      {newDaily ? <NativeDailyDialog pushCardsOnly={pushCardsOnly} close={() => setNewDaily(false)} /> : null}
      {editDaily ? <NativeDailyDialog item={editDaily} pushCardsOnly={pushCardsOnly} close={() => setEditDaily(null)} /> : null}
      {editedPublication ? <NativePublicationEditDialog publication={editedPublication.item} focusLink={editedPublication.focusLink} accounts={publishable} viewerRef={viewerRef}
        close={() => setEditedPublication(null)} saved={async (message, identityChanged) => {
          const original = editedPublication.item;
          if (original.platform === "xhs") {
            for (const scope of ["work-summaries", "feed", "detail"]) {
              void client.invalidateQueries({ queryKey: ["insights", scope] });
            }
          }
          if (editedPublication.returnToDetail && !identityChanged) setDetail(original);
          checked.toggle([choice(original)], false);
          setCorrectedPublication(null);
          setPublicationNotice(message);
          if (!identityChanged) return;
          try {
            const latest = await currentPublication(original.ref);
            if (!latest || !latest.accountRef || !syncAccounts.has(latest.accountRef)) return;
            const problem = repairLabel(latest.sync.issue);
            if (problem) setPublicationNotice(message + problem + "，请修改原笔记链接后再同步。");
            else setCorrectedPublication(latest);
          } catch {
            setPublicationNotice(message + "暂时无法核对新账号或链接，请刷新后再同步。");
          }
        }} /> : null}
      {publicationLifecycle ? <NativePublicationLifecycleDialog publication={publicationLifecycle}
        close={() => setPublicationLifecycle(null)} saved={message => {
          checked.toggle([choice(publicationLifecycle)], false);
          setPublicationNotice(message);
          requestAnimationFrame(() => wrap.current?.focus());
        }} /> : null}
      {batchViews ? <NativeViewBatchDialog publications={batchViews} close={() => setBatchViews(null)} /> : null}
      {responsibilityAccount && (members.data || recovery) ? <AccountResponsibilityDialog account={responsibilityAccount} members={members.data ?? []} suggestedRecipient={assignedTo} canUnassign={role === "admin"}
        viewerRef={viewerRef} recovered={recovery?.request}
        onSaved={message => setResponsibilityNotice({ scope: responsibilityScope, message })}
        close={() => { setResponsibilityAccount(null); setRecovery(null); }} /> : null}
      {editingAccount?.source === "imported"
        ? <ImportedAccountEditDialog account={editingAccount} close={() => setEditingAccount(null)} />
        : editingAccount ? <NativeAccountEditDialog account={editingAccount} close={() => setEditingAccount(null)} /> : null}
      {statusAccount?.statusVersion != null ? <ImportedAccountStatusDialog account={statusAccount} version={statusAccount.statusVersion} close={() => setStatusAccount(null)} /> : null}
      {lifecycleAccount ? <NativeAccountArchiveDialog account={lifecycleAccount.account} restore={lifecycleAccount.restore} close={() => setLifecycleAccount(null)} /> : null}
      {cover ? <PublicationCover publication={cover} close={() => setCover(null)} /> : null}
    </>
  );
}
function DataBar({ value, scale }: { value: number; scale: number }) {
  const width = scale > 0 ? Math.min(100, (Math.log10(Math.max(value, 0) + 1) / scale) * 100) : 0;
  return <span className={c("ops-bar")} aria-hidden="true"><i style={{ width: `${width}%` }} /></span>;
}
function PublicationRow({
  review,
  item,
  repeatDate, selectable, checked, toggle, authorKnown,
  openCover, openDetail,
  edit,
  lifecycle,
  openSync,
  showHistoricalOwner,
}: {
  item: api.Publication;
  review?: Review;
  repeatDate: boolean;
  authorKnown: boolean;
  selectable: boolean;
  checked: boolean;
  toggle: (value: boolean) => void;
  showHistoricalOwner: boolean;
  openCover: (publication: api.Publication) => void;
  openDetail: (item: api.Publication, basis?: boolean) => void;
  edit: (item: api.Publication) => void;
  lifecycle: (item: api.Publication) => void;
  openSync?: (requestRef: string) => void;
}) {
  const pin = (i: number) => c("ops-pin-left", `ops-pin-publications-${i}`);
  const date = (!item.businessDate || review?.summary?.evaluation?.maturity === "date_pending") ? "日期待核" : item.businessDate;
  const reference = `${date} · ${item.ref.slice(-6)}`;
  return (
    <tr>
      <td className={pin(0)}>
        <div className={c("ops-stack")}>
          {!item.deleted ? <span className={c("ops-check-slot")}>
            {selectable ? <input className={c("ops-note-check")} type="checkbox" aria-label={`勾选笔记：${choiceTitle(choice(item))}`}
              checked={checked} onChange={event => toggle(event.target.checked)} /> : null}
          </span> : null}
          {date === item.businessDate
            ? <time dateTime={date} className={repeatDate ? c("ops-repeat") : undefined} title={repeatDate ? `同上：${date}` : undefined}>{date}</time>
            : <span className={c("ops-secondary")}>{date}</span>}
          {item.dateState === "suspect_year" ? (
            <Tag tone="warning" title="工作台里写成了 2024 年">
              日期存疑
            </Tag>
          ) : null}
        </div>
      </td>
      <td className={pin(1)}><Platform value={item.platform} /></td>
      <td className={c("ops-pin-left", "ops-pin-publications-2")}>
        <button type="button" onClick={() => openDetail(item)} aria-label={`查看发布记录：${item.title || '无标题'}`}
          className={c('ops-object', 'ops-clamp', ...(item.title ? [] : ['ops-secondary']))}
          title={item.title || `${date} · ${item.ref}`}>
          {item.title || (item.platform === "xhs" ? reference : item.body || "标题未迁入")}
        </button>
      </td>
      <td className={c("ops-number")}>
        <div className={c("ops-stack", "ops-publication-reading")}>
          {item.views.state === "value" ? (
            <>
              {review?.summary && <WorkMark summary={review.summary} dimension="reading"/>}
              <span className={c("ops-figure")} title={f.count(item.views.value).title || undefined}>
                {f.count(item.views.value).text}
              </span>
            </>
          ) : item.views.state === "pending" ? (
            <>
              {item.views.overdue && date === item.businessDate ? (
                <Tag tone="strong" title="发布已满 7 天仍未填">
                  满 7 天
                </Tag>
              ) : null}
              <Tag tone="neutral" title="小红书阅读量未填">待补</Tag>
              {review?.summary && <WorkMark summary={review.summary} dimension="reading"/>}
            </>
          ) : (
            <Missing title="抖音播放量选填，不判爆款" />
          )}
        </div>
      </td>
      <td className={c("ops-number")}>
        <CoverClickRate value={item.coverClickRate} source={item.coverClickRateSource} />
        {review?.summary && <div><WorkMark summary={review.summary} dimension="cover"/></div>}
      </td>
      <td className={c("ops-review-cell")}>
        {review ? review.summary?.evaluation ? (
          <WorkMark summary={review.summary} dimension="diagnosis" onClick={() => openDetail(item, true)}/>
        ) : review.previous || review.failed ? (
          <ActionButton size="compact" variant="quiet" onClick={() => openDetail(item)}
            title={review.previous ? "上次判定 " + humanMoment(review.previous) : undefined}>
            {review.previous ? "更新中" : "判定暂不可读"}
          </ActionButton>
        ) : <span className={c("ops-secondary")}>{review.fetching ? "正在读取判定…" : "待判定"}</span> : <Missing/>}
      </td>
      <NumberCell value={item.likes} missingTitle={metricMissingTitle(item, "likes")} />
      <NumberCell value={item.collects} missingTitle={metricMissingTitle(item, "collects")} />
      <NumberCell value={item.comments} missingTitle={metricMissingTitle(item, "comments")} />
      <td>
        {item.account ? (
          <div className={c("ops-stack")}>
            <span className={c("ops-ellipsis")} title={item.account.name}>
              {item.account.name}
            </span>
            {item.account.ledgerState === "absent_from_export" ? (
              <Tag title="这个账号已在工作台删除，旧状态未知">已停用</Tag>
            ) : null}
          </div>
        ) : (
          <Missing title="工作台里这条记录没有关联账号">账号未知</Missing>
        )}
      </td>
      <td><div className={c("ops-stack")}>
        {item.publisher ? <PersonName name={item.publisher} memberRef={item.publisherMemberRef} /> : <Missing />}
      </div></td>
      <td>
        <div className={c("ops-publication-status")}>
          <SyncTag item={item} authorKnown={authorKnown} openSync={openSync} openDetail={() => openDetail(item)} />
          <FieldAdoptionTag adoption={item.fieldAdoption} publication={item} />
          {showHistoricalOwner ? <HistoricalOwnerTag publication={item} compact /> : null}
        </div>
      </td>
      <td>
        {item.cover.available ? <div className={c("ops-publication-status")}>
          <PublicationPreview publication={item} onOpen={() => openCover(item)} enlargeOnHover />
          {item.cover.previous ? <Tag>上次预览</Tag> : <MediaTag media={item.media} besidePreview />}
        </div> : <MediaTag media={item.media} />}
      </td>
      <td>
        <div className={c("ops-stack")}>
          <External href={item.url} title={item.url}>
            {item.url}
          </External>
          {item.duplicates.length ? (
            <Tag
              title={`已合并的重复登记日期：${item.duplicates.map((d) => d.businessDate).join("、")}`}
            >
              另有 {item.duplicates.length} 条重复登记
            </Tag>
          ) : null}
        </div>
      </td>
      <TextCell value={item.body} />
      <td className={c("ops-pin-right", "ops-pin-publications-15")}>
        <RowActions reserve={false} iconOnly label={`发布记录「${item.title || "无标题"}」`} actions={item.deleted ? [
          { key: "restore", label: "恢复", icon: "restore", onClick: () => lifecycle(item) },
        ] : [
          { key: "edit", label: "编辑", icon: "edit", disabled: !item.account, onClick: () => edit(item) },
          { key: "delete", label: "删除", icon: "trash", tone: "danger", onClick: () => lifecycle(item),
            disabled: item.source !== "native", title: item.source === "native" ? "删除发布登记" : "历史迁入登记只读" },
        ]} />
      </td>
    </tr>
  );
}
const platformMark: Record<string, string> = { xhs: "红", douyin: "抖", both: "双" };
function Platform({ value }: { value: string }) {
  return <span className={c("ops-platform")} data-platform={value}>
    <i aria-hidden="true">{platformMark[value] ?? "·"}</i>{f.platformLabel[value] ?? value}
  </span>;
}

const compactSyncLabels: Partial<typeof f.syncLabels> = {
  not_requested: "未同步",
  not_submitted: "未受理",
  waiting_execution: "等待工位",
  awaiting_collection: "等待采集",
  package_pending_receipt: "回包核验中",
  receipt_accepted_projection_pending: "等待关联",
  receipt_lost_authority: "授权失效",
  receipt_accepted: "已收回执",
  material_projected: "已关联",
  detail_page_unavailable: "核对可见性",
  no_qualified_result: "无结果",
  stopped: "已停止",
  chain_unavailable: "状态未知",
};
function metricMissingTitle(item: api.Publication, metric: "likes" | "collects" | "comments") {
  return item.sync.state === "material_projected" && item.fieldAdoption[metric] === "not_provided"
    ? "本次未获取" : undefined;
}
function SyncTag({ item, openSync, openDetail, authorKnown }: {
  authorKnown: boolean;
  item: api.Publication;
  openSync?: (requestRef: string) => void;
  openDetail: () => void;
}) {
  const { sync } = item;
  const requestRef = sync.requestRef;
  const issue = repairLabel(sync.issue);
  if (issue) return <button type="button" className={c("ops-sync-status")} onClick={openDetail}>
    <Tag tone="warning">{issue}</Tag>
  </button>;
  if (sync.decisionCode === api.missingSyncAuthorCode) {
    return <button type="button" className={c("ops-sync-status")} onClick={openDetail}>
      <Tag tone={authorKnown ? undefined : "warning"}>{authorKnown ? "主页已补，可重试" : "缺少作者身份"}</Tag>
    </button>;
  }
  if (sync.state === "author_mismatch") {
    return <button type="button" className={c("ops-sync-status")} onClick={openDetail}>
      <Tag tone="danger">作者不匹配</Tag>
    </button>;
  }
  if (sync.state === "not_requested" && item.source === "native" && !item.deleted) {
    return <Tag title="请在「同步数据」中提交当前版本，提交后才会核对作者">未提交同步</Tag>;
  }
  const expiredAuthorization = sync.decisionCode === f.expiredSyncAuthorizationCode;
  const label = expiredAuthorization ? f.expiredSyncAuthorizationLabel : f.syncLabels[sync.state];
  const compact = expiredAuthorization ? label : compactSyncLabels[sync.state] ?? label;
  const title = sync.lastProjectedAt && sync.state !== "material_projected"
    ? `最新同步 ${label} · 上次回写 ${humanMoment(sync.lastProjectedAt)}`
    : label;
  const tone = expiredAuthorization ? "warning" : sync.state === "material_projected" ? "success" : ["receipt_lost_authority", "detail_page_unavailable", "no_qualified_result", "stopped"].includes(sync.state) ? "warning" : undefined;
  const open = requestRef && openSync ? () => openSync(requestRef)
    : sync.state === "detail_page_unavailable" ? openDetail : undefined;
  if (!open) return <Tag tone={tone} title={title}>{compact}</Tag>;
  return <button type="button" className={c("ops-sync-status")} onClick={open} aria-label={title} title={title}>
    <Tag tone={tone}>{compact}</Tag>
  </button>;
}
/** 账号状态分布：按显示名称汇总当前列表；未填状态单独成段，不并入任何已知状态。 */
function StatusMix({ items }: { items: api.Account[] }) {
  const counts = new Map<string, { label: string; n: number; tone: string }>();
  for (const item of items) {
    const label = item.status ? f.accountStatus[item.status] || item.status : "未填";
    const entry = counts.get(label) ?? { label, n: 0, tone: item.status ? toneOf(item.status) : "unknown" };
    entry.n += 1;
    counts.set(label, entry);
  }
  const parts = [...counts.values()].sort((x, y) => Number(x.tone === "unknown") - Number(y.tone === "unknown") || y.n - x.n);
  return <figure className={c("ops-mix")} aria-label={`账号状态分布：${parts.map(p => `${p.label} ${p.n}`).join("，")}`}>
    <figcaption>{parts.map(p => <span key={p.label} className={c("ops-dot")} data-tone={p.tone}>{p.label} <b className={c("ops-number")}>{p.n}</b></span>)}</figcaption>
    <span className={c("ops-mix-bar")} aria-hidden="true">{parts.map(p => <i key={p.label} data-tone={p.tone} style={{ flexGrow: p.n }} />)}</span>
  </figure>;
}
const statusTone: Record<string, string> = { active: "success", warming: "info", paused: "muted", violation_disabled: "danger", archived: "muted" };
const toneOf = (status: string) => statusTone[status] ?? statusTone[Object.keys(f.accountStatus).find(key => f.accountStatus[key] === status) ?? ""] ?? (/运营|使用/.test(status) ? "success" : /养号/.test(status) ? "info" : /停用|违规/.test(status) ? "danger" : "muted");
const syncIdentityLabel = {
  homepage_required: "待补主页",
  short_link: "短链待确认",
  identified: "已识别身份",
  duplicate: "身份重复",
} as const;

function AccountRow({ item, index, transfer, edit, editStatus, lifecycle, ready, canTransfer, canEdit, task, followerScale }: { item: api.Account; index: number; transfer: (item: api.Account) => void; edit: (item: api.Account) => void; editStatus: (item: api.Account) => void; lifecycle: (item: api.Account, restore: boolean) => void; ready: boolean; canTransfer: boolean; canEdit: boolean; task: boolean; followerScale: number }) {
  const native = item.source === "native" && item.nativeVersion !== null;
  const archived = item.nativeState === "archived";
  const profileHref = f.accountProfileHref(item.profileUrl, item.platform);
  const statusLabel = item.status ? f.accountStatus[item.status] ?? item.status : "未填";
  const statusMark = item.status
    ? <span className={c("ops-dot")} data-tone={toneOf(item.status)}>{statusLabel}</span>
    : <Missing title="尚未填写账号状态">未填</Missing>;
  const transferLabel = item.currentResponsibleMemberRef ? "交接" : item.pendingFromMemberRef ? "接管" : "分配账号";
  const actions: RowAction[] = [
    ...(!task && canEdit && !archived ? [{ key: "edit", label: "编辑", icon: "edit" as const,
      title: "编辑账号资料", onClick: () => edit(item) }] : []),
    ...(!task && native && archived ? [{ key: "restore", label: "恢复", icon: "restore" as const, onClick: () => lifecycle(item, true) }] : []),
    ...(canTransfer && !archived ? [{
      key: "transfer", label: transferLabel, icon: item.currentResponsibleMemberRef ? "transfer" as const : "assign" as const,
      tone: item.currentResponsibleMemberRef ? undefined : "cta" as const,
      disabled: !ready, title: ready ? "按当前权限与同组关系校验" : "正在读取可选成员", onClick: () => transfer(item),
    }] : []),
  ];
  const menu: RowMenuItem[] = task ? [] : [
    ...(item.platform === "xhs" && item.currentResponsibleMemberRef && !archived
      ? [{ key: "views", label: "待补阅读量", description: "打开这个账号还没填阅读量的发布", icon: "publications" as const,
        href: `/ops/publications?${new URLSearchParams({ account_ref: item.ref, views: "pending" })}` }] : []),
    ...(native && !archived ? [{ key: "archive", label: "归档账号", description: "暂停使用并移出运营中统计，可随时恢复", icon: "archive" as const, tone: "danger" as const, onSelect: () => lifecycle(item, false) }] : []),
  ];
  return (
    <tr data-archived={archived || undefined}>
      {!task ? <td className={c("ops-number", "ops-ordinal")}>{String(index + 1).padStart(2, "0")}</td> : null}
      <td><Platform value={item.platform} /></td>
      <td className={c("ops-account-name")}>
        <div className={c("ops-stack")}>
          {profileHref ? (
            <External href={profileHref} title={item.name}>
              {item.name}
            </External>
          ) : (
            <span className={c("ops-ellipsis")} title={item.name + " · 缺少可打开的主页链接"}>
              {item.name}
            </span>
          )}
          {task && (item.handle || item.deviceCode) ? <small className={c("ops-account-identifier")}>{item.handle || `设备 ${item.deviceCode}`}</small> : null}
          {!task && !archived && item.syncIdentity !== "not_applicable" ? (
            canEdit && needsHomepage(item) ? <button type="button" className={c("ops-sync-status")} onClick={() => edit(item)}
              aria-label={"补全「" + item.name + "」主页"}><Tag tone="warning">{syncIdentityLabel[item.syncIdentity]}</Tag></button> :
            <Tag tone={item.syncIdentity === "identified" ? undefined : "warning"}
              title="小红书发布同步所用账号身份">{syncIdentityLabel[item.syncIdentity]}</Tag>
          ) : null}
          {item.source === "native" ? <Tag title="由运营台账原生创建">原生</Tag> : null}
          {archived ? <Tag tone="warning" title="归档账号保留以便恢复，不可继续登记发布">已归档</Tag> : null}
        </div>
      </td>
      <td>
        <div className={c("ops-stack")}>
          {item.currentResponsibleName ? <PersonName name={item.currentResponsibleName} memberRef={item.currentResponsibleMemberRef} /> : <span className={c("ops-unassigned")} title="当前没有有效负责人">{item.pendingFromMemberRef ? "原负责人已停用 · 待接管" : "未分配"}</span>}
        </div>
      </td>
      {!task ? <>
      <td>
        {canEdit && !archived && (native || item.statusVersion !== null)
          ? <button type="button" className={c("ops-status-edit")} aria-label={`编辑${item.name}的运营状态：${statusLabel}`}
              onClick={() => native ? edit(item) : editStatus(item)}>{statusMark}<IntelligenceIcon name="edit" size={12} /></button>
          : statusMark}
      </td>
      <td className={c("ops-number")}>
        {item.followerCount === null ? <Missing /> : <div className={c("ops-stack", "ops-stack-end")}>
          <DataBar value={item.followerCount} scale={followerScale} />
          <span className={c("ops-figure")} title={f.count(item.followerCount).title || undefined}>{f.count(item.followerCount).text}</span>
        </div>}
      </td>
      <td>
        {item.isRetained === null ? (
          <Missing />
        ) : (
          <span>{item.isRetained ? "是" : "否"}</span>
        )}
      </td>
      <td>
        <Missing title="改为运营手动填写，录入功能上线后开放">未填</Missing>
      </td>
      <td>{item.deviceCode ? <span className={c("ops-ellipsis", "ops-code")} title={item.deviceCode}>{item.deviceCode}</span> : <Missing />}</td>
      <TextCell value={item.ipLocation} />
      <TextCell value={item.notes} />
      </> : null}
      <td className={c(...(!task ? ["ops-pin-right", "ops-pin-accounts-11"] : []))}>
        <RowActions label={`账号「${item.name}」`} actions={actions} menu={menu} />
      </td>
    </tr>
  );
}
const execution = {
  not_published: ["无发布登记", "muted", "当天没有这个运营人的发布登记"],
  not_filled: ["待补加微", "warning", "当天加微尚未填写"],
  push_cards_pending: ["待填推卡数", "warning", "日报尚未填写推卡数"],
  praise: ["可表扬", "success", "当天有爆款或有加微"],
  pending_views: [
    "待补阅读量",
    "warning",
    "当天发的小红书帖子满 7 天还没填阅读量",
  ],
  done: ["已填报", "success-quiet", "日报已填报"],
} as const;
type DailyProgress = ReturnType<typeof api.daily>["progress"][number];
type DayGroup = { date: string; weekday: string; items: api.Daily[]; progress?: DailyProgress };
function dailyGroups(data: ReturnType<typeof api.daily>) {
  const groups = new Map<string, DayGroup>();
  for (const progress of data.progress) {
    groups.set(progress.date, { date: progress.date, weekday: progress.weekday, items: [], progress });
  }
  for (const item of data.items) {
    const group = groups.get(item.businessDate);
    if (group) group.items.push(item);
    else groups.set(item.businessDate, { date: item.businessDate, weekday: item.weekday, items: [item] });
  }
  return [...groups.values()].sort((a, b) => b.date.localeCompare(a.date));
}
function DailyHeader({ group, columns, first, truncated }: { group: DayGroup; columns: number; first: boolean; truncated: boolean }) {
  const { progress } = group;
  const unverified = group.items.filter(item => !item.memberRef).length;
  return <tr className={c("ops-day", ...(first ? ["ops-day-first"] : []))}>
    <th scope="rowgroup" colSpan={columns}>
      <div>
        <strong className={c("ops-number")}>{group.date}</strong><span>{group.weekday}</span>
        <span className={c("ops-day-summary")}>
          {progress && <>
            <span className={c("ops-number")} title="按当前运营名单与本人可见范围统计">{progress.submitted} / {progress.expected} 人已填报</span>
            {progress.missing.length > 0 && <span className={c("ops-dot")} data-tone="warning">未填报 {progress.missing.join("、")}</span>}
          </>}
          {unverified > 0 && <span>{unverified} 条日报未核对人员</span>}
          {truncated && <span>已到显示上限，这一天可能未列全</span>}
        </span>
      </div>
    </th>
  </tr>;
}
function DailyRow({ item, edit, canEdit, viewerPushCardsOnly }: {
  item: api.Daily; edit: (item: api.Daily) => void; canEdit: boolean; viewerPushCardsOnly: boolean;
}) {
  const [label, tone, reason] = execution[item.execution];
  const reported = item.pushCardsOnly
    ? item.pushCardsCount !== null
    : item.linksOpened !== null || item.followersGained !== null;
  const showExecution = item.execution !== "done" && item.execution !== "push_cards_pending";
  const editable = item.source === "native" && item.nativeVersion !== null && canEdit;
  return (
    <tr>
      <td><div className={c("ops-stack")}><PersonName name={item.operator} memberRef={item.memberRef} /></div></td>
      <td>
        <div className={c("ops-stack")}>
          <span className={c("ops-dot")} data-tone={reported ? "success-quiet" : "warning"}>
            {item.source === "imported" ? "历史日报" : reported ? "已填报" : item.pushCardsOnly ? "待填推卡数" : "未填报"}
          </span>
          {showExecution && <span className={c("ops-dot")} data-tone={tone} title={reason}>{label}</span>}
        </div>
      </td>
      <td className={c("ops-number")}>{f.count(item.published).text}</td>
      {!viewerPushCardsOnly ? <>
        <NumberCell value={item.pushCardsCount === null ? item.linksOpened : null} />
        <NumberCell value={item.pushCardsCount === null ? item.followersGained : null} />
      </> : null}
      {item.pushCardsOnly ? <NumberCell value={item.pushCardsCount} />
        : <td className={c("ops-number")}><Missing title="此日报不考核推卡数" /></td>}
      {!viewerPushCardsOnly ? <td className={c("ops-number")}>
        {item.addRate === null || item.pushCardsCount !== null ? (
          <Missing title="打开为 0 或打开/加微尚未填写时，没有添加率" />
        ) : (
          <div className={c("ops-stack", "ops-stack-end")}>
            <span className={c("ops-bar")} aria-hidden="true"><i style={{ width: `${Math.min(100, item.addRate * 500)}%` }} /></span>
            <span className={c("ops-figure")}>{f.percent(item.addRate * 100)}</span>
          </div>
        )}
      </td> : null}
      <td className={c("ops-number")}>
        {item.hits > 0 ? <Tag tone="success" title="当天爆款篇数">{item.hits}</Tag> : <span className={c("ops-secondary")}>0</span>}
      </td>
      {!viewerPushCardsOnly ? <td className={c("ops-number")}><NumberText value={item.monthFollowersGained} /></td> : null}
      <td className={c("ops-number")}>{f.count(item.monthPublished).text}</td>
      <td>
        <RowActions reserve={false} label={`${item.businessDate} ${item.operator} 的日报`} actions={[editable
          ? { key: "edit", label: "编辑", icon: "edit", onClick: () => edit(item), title: "仅当前会话具备权限时可保存修正；并发更新不会被覆盖" }
          : { key: "edit", label: item.source === "native" ? "仅本人可编辑" : "历史只读", disabled: true, title: item.source === "native" ? "仅本人可以修正日报" : "历史迁入日报保持来源只读" }]} />
      </td>
    </tr>
  );
}
function NumberText({ value }: { value: number | null }) {
  const v = f.count(value);
  return v.missing ? <Missing /> : <span title={v.title || undefined}>{v.text}</span>;
}
function DateDialog({
  from,
  to,
  close,
  save,
}: {
  from: string;
  to: string;
  close: () => void;
  save: (from: string, to: string) => void;
}) {
  const [error, setError] = useState('');
  const [draftFrom, setDraftFrom] = useState(from);
  const [draftTo, setDraftTo] = useState(to);
  const guard = useOpsLeave({ dirty: draftFrom !== from || draftTo !== to, onClose: close });
  return (
    <><Dialog title="ops-date-title" onClose={guard.requestClose}>
      <form
        onInvalid={event => { event.preventDefault(); const input = event.target; if (input instanceof HTMLInputElement) setError(input.validity.valueMissing ? "请选择开始和结束日期" : input.validity.badInput ? "请输入完整有效的日期" : "开始日期不能晚于结束日期"); }}
        onSubmit={(event) => {
          event.preventDefault();
          const form = new FormData(event.currentTarget);
          const start = String(form.get('from') || ''), end = String(form.get('to') || '');
          if (start && end && start > end) { setError('开始日期不能晚于结束日期'); return; }
          guard.allowLeave(() => save(start, end));
        }}
      >
        <header>
          <h2 id="ops-date-title">日期范围</h2>
          <small>按北京时间的发布日，含首尾两天</small>
        </header>
        <div className={c("ops-dialog-body")}>
          <label>
            开始日期
            <input type="date" name="from" value={draftFrom} onChange={event => { setDraftFrom(event.target.value); setError(''); }} max={draftTo || undefined} />
          </label>
          <label>
            结束日期
            <input type="date" name="to" value={draftTo} onChange={event => { setDraftTo(event.target.value); setError(''); }} min={draftFrom || undefined} />
          </label>
        </div>
        {error ? <p role="alert">{error}</p> : null}
        <footer>
          <ActionButton type="button" onClick={() => guard.allowLeave(() => save("", ""))}>
            清空日期
          </ActionButton>
          <ActionButton type="button" onClick={guard.requestClose}>
            取消
          </ActionButton>
          <ActionButton type="submit" variant="primary">
            确认
          </ActionButton>
        </footer>
      </form>
    </Dialog>{guard.confirmation}</>
  );
}
