import { useEffect, useRef, useState, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { formatCountBoundary } from "../../shared/formatting";
import { ApiError } from "../../shared/api";
import { ActionButton } from "../../shared/ActionButton";
import * as api from "./api";
import { syncLabels } from "./format";
import styles from "./PublicationBatchDialog.module.css";
import { PublicationBatchDialog } from "./PublicationBatchDialog";
import type { PublicationAuthorAction } from "./PublicationDetail";
import { c } from "./styles";
import { batchLimit, useSyncPicker, type PickerScope, type Choice } from "./syncSelection";
import { PickerControls, PickerRows, SyncIdentity } from "./SyncPicker";
import { Tag } from "./ui";

const decisionLabel: Record<api.PublicationSyncReceipt["items"][number]["decision"], string> = {
  accepted: "已建立采集工作",
  existing: "复用现有采集工作",
  blocked: "未建立工作",
  forbidden: "无此操作权限",
  invalid: "发布记录不可用",
  conflict: "当前记录冲突",
};
const decisionDetail: Record<string, string> = {
  within_authorization: "本条发布已通过采集授权检查。",
  authorization_missing: "缺少发布同步专用的采集授权，请联系管理员。",
  authorization_scope_mismatch: "现有采集授权未覆盖本条发布的同步范围。",
  authorization_work_unit_limit_reached: "本次授权的采集额度已用完。",
  ops_sync_douyin_execution_not_ready: "抖音发布自动回写尚未接入。",
  ops_sync_content_identity_unresolved: "无法确认作品，请核对登记的完整小红书笔记链接。",
  ops_sync_content_identity_conflict: "登记链接和规范链接指向不同作品，请先核对发布记录。",
  [api.missingSyncAuthorCode]: "缺少作者身份，请核对账号管理中的完整小红书主页链接。",
  ops_sync_execution_locator_unavailable: "需要当前作品的完整小红书分享链接。短链和裸详情地址不可用。",
  ops_sync_publication_version_unavailable: "这条历史登记暂不支持精确同步。",
};
function tone(item: api.PublicationSyncReceipt["items"][number]) {
  if (item.execution.state === "author_mismatch") return "danger";
  if (item.execution.state === "material_projected") return "success";
  if (["blocked", "forbidden", "invalid", "conflict"].includes(item.decision) || ["receipt_lost_authority", "stopped", "no_qualified_result"].includes(item.execution.state)) return "warning";
  return undefined;
}
function ref(value: string | null) { return value ? value.slice(0, 8) : null; }

type AuthorAction = (publication: Choice) => PublicationAuthorAction | undefined;

export function PublicationSyncDialog({ publications, requestRef, preselect = false, close, authorAction, scope }: {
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
  const [refreshing, setRefreshing] = useState(() => Boolean(requestRef));
  const [receipt, setReceipt] = useState<api.PublicationSyncReceipt | null>(null);
  const [message, setMessage] = useState("");
  const selecting = !receipt && !requestRef;
  const locked = submitting || unconfirmed;
  const picker = useSyncPicker(publications, scope, preselect, selecting);
  const count = picker.chosen.length;
  const repeated = picker.chosen.filter(item => item.hasDetail).length;
  const selectionHint = count > batchLimit ? `每批最多 ${batchLimit} 条，请缩小日期范围或取消部分勾选。`
    : repeated ? `已选笔记中有 ${formatCountBoundary(repeated).display} 条已有详情，提交后将重新核验。` : "";

  useEffect(() => {
    if (!requestRef) return;
    const controller = new AbortController();
    void api.publicationSync(requestRef, controller.signal).then(value => {
      if (!controller.signal.aborted) setReceipt(value);
    }).catch(error => {
      if (!controller.signal.aborted) setMessage(`状态暂时无法读取：${api.reason(error)}`);
    }).finally(() => {
      if (!controller.signal.aborted) setRefreshing(false);
    });
    return () => controller.abort();
  }, [requestRef]);

  function leave() {
    if (!locked) close();
  }
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!selecting || (!picker.ready && !unconfirmed) || submitting || (pending.current && !unconfirmed)) return;
    if (!pending.current) {
      setOrigins(picker.chosen);
      pending.current = { refs: picker.chosen.map(item => item.ref), key: crypto.randomUUID() };
    }
    const request = pending.current;
    setSubmitting(true);
    setMessage("");
    try {
      setReceipt(await api.createPublicationSync(request.refs, request.key));
      scope?.clear();
      void client.invalidateQueries({ queryKey: ["ops", "publications"] });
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
  async function refresh() {
    const currentRef = receipt?.requestRef ?? requestRef;
    if (!currentRef || refreshing) return;
    setRefreshing(true); setMessage("");
    try {
      setReceipt(await api.publicationSync(currentRef));
      void client.invalidateQueries({ queryKey: ["ops", "publications"] });
    }
    catch (error) { setMessage(`状态暂时无法读取：${api.reason(error)}`); }
    finally { setRefreshing(false); }
  }

  return <PublicationBatchDialog title="同步已登记发布"
    description={scope && selecting ? "按北京时间的发布日期选择小红书笔记。切换范围会清空勾选，保留列表的其他筛选。抖音暂未接入。" : "仅同步已登记的小红书笔记。详情和图片分别回写。"}
    onClose={leave} closeDisabled={locked} onSubmit={submit}
    controls={selecting ? <PickerControls picker={picker} locked={locked}/> : undefined}
    status={<span role="status">{message || (refreshing ? "正在读取同步状态…" : selecting ? selectionHint : "")}</span>}
    actions={<>
      <ActionButton onClick={leave} disabled={locked}>{selecting ? "取消" : "关闭"}</ActionButton>
      {selecting ? <ActionButton type="submit" variant="primary" disabled={!picker.ready && !unconfirmed} busy={submitting}>
        {unconfirmed ? "重试同一批请求" : count ? `提交同步（${formatCountBoundary(count).display}）` : "提交同步"}
      </ActionButton> : <ActionButton onClick={refresh} busy={refreshing}>刷新执行状态</ActionButton>}
    </>}>
    {selecting ? <PickerRows picker={picker} locked={locked}/> : receipt ? <SyncResult receipt={receipt} publications={origins} authorAction={authorAction} /> : null}
  </PublicationBatchDialog>;
}

function SyncResult({ receipt, publications, authorAction }: {
  receipt: api.PublicationSyncReceipt;
  publications: readonly Choice[];
  authorAction?: AuthorAction;
}) {
  const origins = new Map(publications.map(item => [item.ref, item]));
  const queued = receipt.items.filter(item => item.decision === "accepted" || item.decision === "existing").length;
  return <section className={`${styles.receipt} ${c("ops-sync-result")}`} aria-live="polite">
    <p className={c("ops-sync-receipt")}>命令回执 {ref(receipt.requestRef)} · {receipt.replayed ? "已重放原命令" : "已写入本次命令"} · 进入采集链 {formatCountBoundary(queued).display} / {formatCountBoundary(receipt.selectedCount).display} 条</p>
    <ul>
      {receipt.items.map(item => {
        const origin = origins.get(item.publicationRef);
        const correct = origin && item.code === api.missingSyncAuthorCode ? authorAction?.(origin) : undefined;
        return <li key={item.publicationRef}>
          {origin ? <SyncIdentity item={origin} /> : <span>发布编号 {ref(item.publicationRef)}</span>}
          <div><Tag tone={tone(item)}>{decisionLabel[item.decision]}</Tag><strong>{syncLabels[item.execution.state]}</strong></div>
          {item.execution.state === "author_mismatch" ? <small>
            {item.execution.observedAuthor ? `实际作者为「${item.execution.observedAuthor}」。` : "笔记作者与登记账号不一致。"}请修改发布链接。
          </small> : null}
          <small title={item.code}>{correct?.label === "重试这条发布" ? "上次缺少作者身份，账号主页已补齐。" : decisionDetail[item.code] ?? item.code}{item.workOrderRef ? ` · 工作单 ${ref(item.workOrderRef)}` : ""}{item.execution.receiptRef ? ` · 回执 ${ref(item.execution.receiptRef)}` : ""}</small>
          {correct ? <ActionButton variant="quiet" onClick={correct.run}>{correct.label}</ActionButton> : null}
        </li>;
      })}
    </ul>
  </section>;
}
