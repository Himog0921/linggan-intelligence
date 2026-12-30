import { useEffect, useRef, useState, type FormEvent } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { formatCountBoundary } from "../../shared/formatting";
import { ApiError } from "../../shared/api";
import { ActionButton } from "../../shared/ActionButton";
import * as api from "./api";
import { expiredSyncAuthorizationCode, expiredSyncAuthorizationDetail, syncLabels, visibilityGuidance } from "./format";
import styles from "./PublicationBatchDialog.module.css";
import { PublicationBatchDialog } from "./PublicationBatchDialog";
import type { PublicationAuthorAction } from "./PublicationDetail";
import { c } from "./styles";
import { batchLimit, needsHomepage, useSyncPicker, type PickerScope, type Choice } from "./syncSelection";
import { PickerControls, PickerRows, SyncIdentity } from "./SyncPicker";
import { Tag } from "./ui";
import { imageProgress, syncProgress } from "./receiptStatus";
import { SyncProgress } from "./SyncProgress";

const decisionLabel: Record<api.PublicationSyncReceipt["items"][number]["decision"], string> = {
  accepted: "已受理",
  existing: "复用已有任务",
  blocked: "未受理",
  forbidden: "无此操作权限",
  invalid: "发布记录不可用",
  conflict: "当前记录冲突",
};
const decisionDetail: Record<string, string> = {
  station_unavailable: "指定的抖音工位没有匹配的在岗插件，请核对配对及授权范围。",
  authorization_missing: "缺少发布同步专用的采集授权，请联系管理员。",
  [expiredSyncAuthorizationCode]: expiredSyncAuthorizationDetail,
  authorization_scope_mismatch: "现有采集授权未覆盖本条发布的同步范围。",
  authorization_work_unit_limit_reached: "本次授权的采集额度已用完。",
  ops_sync_douyin_execution_not_ready: "这次提交时抖音尚未接入，请重新提交。",
  ops_sync_content_identity_unresolved: "无法确认作品，请核对登记的完整作品链接。",
  ops_sync_content_identity_conflict: "登记链接和规范链接指向不同作品，请先核对发布记录。",
  [api.missingSyncAuthorCode]: "缺少作者身份，请核对账号管理中的完整平台主页链接。",
  ops_sync_link_rejected: "旧链接已失效，请从原笔记重新分享并更新发布链接。",
  ops_sync_duplicate_note: "这篇笔记已有有效登记，请核对本条发布链接。",
  ops_sync_execution_locator_unavailable: "需要当前作品的完整小红书分享链接。短链和裸详情地址不可用。",
  ops_sync_publication_version_unavailable: "这条历史登记暂不支持精确同步。",
};
function tone(item: api.PublicationSyncReceipt["items"][number], complete?: boolean) {
  if (item.execution.state === "author_mismatch") return "danger";
  if (item.execution.images?.failed) return "warning";
  if (complete) return "success";
  if (["blocked", "forbidden", "invalid", "conflict"].includes(item.decision) || ["receipt_lost_authority", "stopped", "detail_page_unavailable", "no_qualified_result"].includes(item.execution.state)) return "warning";
  return undefined;
}
function ref(value: string | null) { return value ? value.slice(0, 8) : null; }

type AuthorAction = (publication: Choice) => PublicationAuthorAction | undefined;

export function PublicationSyncDialog({ publications, requestRef, preselect = false, close, authorAction, scope, accounts, viewerRef, repairLink }: {
  repairLink?: (item: Choice) => void;
  accounts: ReadonlyMap<string, api.Account>;
  viewerRef: string;
  publications: readonly Choice[];
  requestRef?: string;
  preselect?: boolean;
  scope?: PickerScope;
  close: () => void;
  authorAction?: AuthorAction;
}) {
  const client = useQueryClient();
  const [origins, setOrigins] = useState(publications);
  const pending = useRef<{ refs: string[]; key: ReturnType<typeof crypto.randomUUID> } | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [unconfirmed, setUnconfirmed] = useState(false);
  const [submitted, setSubmitted] = useState<api.PublicationSyncReceipt>();
  const [message, setMessage] = useState("");
  const current = submitted?.requestRef ?? requestRef;
  const selecting = !current;
  // Refresh the existing receipt only. Never resubmit the command or reload the entire ledger on a timer.
  const result = useQuery({
    queryKey: ["ops", "publication-receipt", viewerRef, current],
    enabled: Boolean(current),
    queryFn: ({ signal }) => api.publicationSync(current!, signal),
    initialData: submitted,
    staleTime: 10000,
    refetchOnMount: submitted ? false : "always",
    refetchOnWindowFocus: false,
    gcTime: 0,
    retry: false,
    refetchInterval: ({ state }) => state.status === "success" && state.data && syncProgress(state.data).processing ? 10000 : false,
  });
  const receipt = result.data;
  // A receipt revision changes only its participating publications. Keep pagination,
  // row selection and all unrelated cached pages intact.
  useEffect(() => {
    if (!receipt) return;
    const refs = new Set(receipt.items.map(item => item.publicationRef));
    void client.invalidateQueries({
      queryKey: ["ops", "publications"],
      predicate: query => {
        if (query.queryKey[2] === "sync-picker") return false;
        const page = query.state.data as ReturnType<typeof api.publications> | undefined;
        return !!page?.items?.some(item => refs.has(item.ref));
      },
    });
  }, [client, receipt]);
  const progress = receipt && syncProgress(receipt);
  const locked = submitting || unconfirmed;
  const picker = useSyncPicker(publications, scope, preselect, selecting);
  const count = picker.chosen.length;
  const repeated = picker.chosen.filter(item => item.hasDetail).length;
  const selectionHint = count > batchLimit ? `每批最多 ${batchLimit} 条，请缩小日期范围或取消部分勾选。`
    : repeated ? `已选笔记中有 ${formatCountBoundary(repeated).display} 条已有详情，提交后将重新核验。` : "";

  const missing = new Map<string, Choice>();
  for (const item of picker.chosen) {
    const account = accounts.get(item.accountRef);
    if (account && needsHomepage(account)) missing.set(item.accountRef, item);
  }
  const ready = picker.ready && !missing.size;
  const nextMissing = missing.values().next().value;
  const repair = nextMissing && authorAction?.(nextMissing);
  const remaining = picker.chosen.filter(item => !missing.has(item.accountRef));
  function leave() {
    if (locked) return;
    close();
  }
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!selecting || (!ready && !unconfirmed) || submitting || (pending.current && !unconfirmed)) return;
    if (!pending.current) {
      setOrigins(picker.chosen);
      pending.current = { refs: picker.chosen.map(item => item.ref), key: crypto.randomUUID() };
    }
    const request = pending.current;
    setSubmitting(true);
    setMessage("");
    try {
      setSubmitted(await api.createPublicationSync(request.refs, request.key));
      scope?.clear();
      pending.current = null;
      setUnconfirmed(false);
    } catch (error) {
      if (error instanceof ApiError && error.failure.kind === "http" && error.failure.status < 500) {
        pending.current = null;
        setUnconfirmed(false);
        setMessage(`同步请求未受理：${api.reason(error)}`);
      } else {
        setUnconfirmed(true);
        setMessage("提交结果待核实。请重试原请求，系统会核对同一批记录。");
      }
    } finally { setSubmitting(false); }
  }
  const error = result.isError ? "状态读取失败，" + (receipt ? "保留上次结果，请手动刷新。" : api.reason(result.error)) : "";
  return <PublicationBatchDialog title="同步已登记发布"
    description={scope && selecting ? "按北京时间的发布日期选择小红书或抖音作品。切换范围会清空勾选，保留列表的其他筛选。" : "按篇显示本次详情和首图。历史预览不计入进度。"}
    onClose={leave} closeDisabled={locked} onSubmit={submit}
    controls={selecting ? <>
      <PickerControls picker={picker} locked={locked}/>
      {nextMissing && !unconfirmed ? <div className={styles.repair} role="group" aria-label="待补账号主页">
        <span>{formatCountBoundary(missing.size).display} 个账号需补主页，涉及 {formatCountBoundary(count - remaining.length).display} 篇</span>
        {repair && <ActionButton size="compact" disabled={locked} onClick={repair.run}>补全「{nextMissing.accountName}」主页</ActionButton>}
        {remaining.length > 0 && <ActionButton size="compact" variant="quiet" disabled={locked}
          onClick={() => picker.select(remaining)}>仅保留其余 {formatCountBoundary(remaining.length).display} 篇</ActionButton>}
      </div> : null}
    </> : progress ? <SyncProgress progress={progress} paused={result.isError}/> : undefined}
    status={<span role="status">{message || error || (result.isFetching && !receipt ? "正在读取同步状态…" : selecting ? selectionHint : "")}</span>}
    actions={<>
      <ActionButton onClick={leave} disabled={locked}>{selecting ? "取消" : "关闭"}</ActionButton>
      {selecting ? <ActionButton type="submit" variant="primary" disabled={!ready && !unconfirmed} busy={submitting}>
        {unconfirmed ? "重试同一批请求" : count ? `提交同步（${formatCountBoundary(count).display}）` : "提交同步"}
      </ActionButton> : <ActionButton onClick={() => void result.refetch()} busy={result.isFetching}>刷新执行状态</ActionButton>}
    </>}>
    {selecting ? <PickerRows repair={repairLink} picker={picker} locked={locked} accounts={accounts}/> : receipt && progress ? <SyncResult repairLink={repairLink} receipt={receipt} admitted={progress.admitted} publications={origins} authorAction={authorAction} /> : null}
  </PublicationBatchDialog>;
}

function SyncResult({ receipt, publications, authorAction, admitted, repairLink }: {
  repairLink?: (item: Choice) => void;
  admitted: number;
  receipt: api.PublicationSyncReceipt;
  publications: readonly Choice[];
  authorAction?: AuthorAction;
}) {
  const origins = new Map(publications.map(item => [item.ref, item]));
  return <section className={`${styles.receipt} ${c("ops-sync-result")}`}>
    <p className={c("ops-sync-receipt")}>回执 {ref(receipt.requestRef)} · {receipt.replayed ? "已复用原请求 · " : ""}已受理 {formatCountBoundary(admitted).display} / {formatCountBoundary(receipt.selectedCount).display} 条</p>
    <ul>
      {receipt.items.map(item => {
        const label = item.publication;
        const origin: Choice | undefined = label
          ? { ...label, hasDetail: item.execution.state === "material_projected", hasPreview: !!item.execution.images?.available,
              issue: null, lastDecisionCode: item.code, queueState: null }
          : label === undefined && item.decision !== "forbidden" ? origins.get(item.publicationRef) : undefined;
        const fixLink = ["ops_sync_link_rejected", "ops_sync_duplicate_note", "ops_sync_execution_locator_unavailable"].includes(item.code)
          || item.execution.state === "author_mismatch" || item.execution.state === "stopped";
        const images = imageProgress(item);
        const tasks = item.execution.noteImages;
        const correct = origin && item.code === api.missingSyncAuthorCode ? authorAction?.(origin) : undefined;
        const ids = [item.workOrderRef && "工作单 " + ref(item.workOrderRef),
          item.execution.receiptRef && "回执 " + ref(item.execution.receiptRef)].filter(Boolean).join(" · ");
        const problem = item.decision !== "accepted" && item.decision !== "existing";
        return <li key={item.publicationRef}>
          {origin ? <div><SyncIdentity item={origin}/><span className={styles.meta}>{origin.businessDate}</span></div>
            : <span>发布编号 {ref(item.publicationRef)}</span>}
          <div>
            <Tag tone={tone(item, images?.complete)} title={ids || undefined}>{decisionLabel[item.decision]}</Tag>
            {!problem && <strong>{syncLabels[item.execution.state]}</strong>}
            {images && <span>{images.label}</span>}
            {tasks && tasks.total > 1 && <span title="本次笔记的封面和正文图任务，排除头像">
              图片任务 {formatCountBoundary(tasks.completed).display}/{formatCountBoundary(tasks.total).display}
              {tasks.failed > 0 && " · 失败 " + formatCountBoundary(tasks.failed).display}
            </span>}
            {item.needsReview && <Tag tone="warning">数据待核对</Tag>}
          </div>
          {item.execution.state === "detail_page_unavailable" ? <small>
            {visibilityGuidance}
          </small> : null}
          {item.execution.state === "author_mismatch" ? <small>
            {item.execution.observedAuthor ? `实际作者为「${item.execution.observedAuthor}」。` : "笔记作者与登记账号不一致。"}请修改发布链接。
          </small> : null}
          {problem && <small title={item.code}>{correct?.label === "重试这条发布" ? "上次缺少作者身份，账号主页已补齐。" : decisionDetail[item.code] ?? decisionLabel[item.decision]}</small>}
          {origin && fixLink && repairLink && <ActionButton variant="quiet" onClick={() => repairLink(origin)}>核对发布链接</ActionButton>}
          {correct ? <ActionButton variant="quiet" onClick={correct.run}>{correct.label}</ActionButton> : null}
        </li>;
      })}
    </ul>
  </section>;
}
