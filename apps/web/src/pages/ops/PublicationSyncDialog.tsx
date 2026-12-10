import { useEffect, useRef, useState, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ApiError } from "../../shared/api";
import { ActionButton } from "../../shared/ActionButton";
import * as api from "./api";
import { publicationBatchTitle } from "./format";
import styles from "./PublicationBatchDialog.module.css";
import { PublicationBatchDialog, PublicationIdentity } from "./PublicationBatchDialog";
import { c } from "./styles";
import { Tag } from "./ui";

const decisionLabel: Record<api.PublicationSyncReceipt["items"][number]["decision"], string> = {
  accepted: "已建立采集工作",
  existing: "复用现有采集工作",
  blocked: "未建立工作",
  forbidden: "无此操作权限",
  invalid: "发布记录不可用",
  conflict: "当前记录冲突",
};
const executionLabel: Record<api.PublicationSyncReceipt["items"][number]["execution"]["state"], string> = {
  not_requested: "尚未提交同步",
  not_submitted: "未进入采集链",
  queued: "等待分派",
  waiting_execution: "等待执行工位",
  awaiting_collection: "已分派，等待采集",
  collecting: "正在采集",
  package_pending_receipt: "回包等待核验",
  receipt_accepted_projection_pending: "回执合格，等待材料关联",
  receipt_lost_authority: "回执失去授权",
  receipt_accepted: "回执已接受",
  material_projected: "已关联材料",
  author_mismatch: "作者不匹配",
  no_qualified_result: "未得到合格结果",
  stopped: "执行已停止",
  chain_unavailable: "执行链状态暂不可读",
};
const decisionDetail: Record<string, string> = {
  within_authorization: "本条发布已通过采集授权检查。",
  authorization_missing: "缺少发布同步专用的采集授权，请联系管理员。",
  authorization_scope_mismatch: "现有采集授权未覆盖本条发布的同步范围。",
  authorization_work_unit_limit_reached: "本次授权的采集额度已用完。",
  ops_sync_douyin_execution_not_ready: "抖音发布自动回写尚未接入。",
  ops_sync_content_identity_unresolved: "无法确认作品，请核对登记的完整小红书笔记链接。",
  ops_sync_content_identity_conflict: "登记链接和规范链接指向不同作品，请先核对发布记录。",
  ops_sync_author_identity_unresolved: "缺少作者身份，请核对账号管理中的完整小红书主页链接。",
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

export function PublicationSyncDialog({ publications, requestRef, preselect, close }: { publications: readonly api.Publication[]; requestRef?: string; preselect?: boolean; close: () => void }) {
  const client = useQueryClient();
  const [selected, setSelected] = useState<ReadonlySet<string>>(() => new Set(preselect ? publications.map(item => item.ref) : []));
  const pending = useRef<{ refs: string[]; key: ReturnType<typeof crypto.randomUUID> } | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [unconfirmed, setUnconfirmed] = useState(false);
  const [refreshing, setRefreshing] = useState(() => Boolean(requestRef));
  const [receipt, setReceipt] = useState<api.PublicationSyncReceipt | null>(null);
  const [message, setMessage] = useState("");
  const selecting = !receipt && !requestRef;
  const locked = submitting || unconfirmed;
  const allSelected = selected.size > 0 && selected.size === publications.length;
  const partlySelected = selected.size > 0 && !allSelected;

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

  function toggle(publicationRef: string, checked: boolean) {
    setSelected(current => {
      const next = new Set(current);
      if (checked) next.add(publicationRef);
      else next.delete(publicationRef);
      return next;
    });
  }
  function leave() {
    if (!locked) close();
  }
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!selecting || !selected.size || submitting || (pending.current && !unconfirmed)) return;
    pending.current ??= { refs: publications.filter(item => selected.has(item.ref)).map(item => item.ref), key: crypto.randomUUID() };
    const request = pending.current;
    setSubmitting(true);
    setMessage("");
    try {
      setReceipt(await api.createPublicationSync(request.refs, request.key));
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
    description="选择本页需要同步的小红书发布。提交后可查看逐条执行状态。抖音暂未接入自动回写。"
    onClose={leave} closeDisabled={locked} onSubmit={submit}
    controls={selecting ? <div className={styles.controls}>
      <label><input className={styles.checkbox} type="checkbox" checked={allSelected}
        ref={element => { if (element) element.indeterminate = partlySelected; }}
        disabled={locked || !publications.length}
        onChange={event => setSelected(new Set(event.target.checked ? publications.map(item => item.ref) : []))} />全选本页</label>
      <ActionButton variant="quiet" onClick={() => setSelected(new Set())} disabled={locked || !selected.size}>取消全选</ActionButton>
      <span className={`${styles.push} ${styles.meta}`} aria-live="polite">本页 {publications.length} 条 · 已选 {selected.size} 条</span>
    </div> : undefined}
    status={<span role="status">{message || (refreshing ? "正在读取同步状态…" : "")}</span>}
    actions={<>
      <ActionButton onClick={leave} disabled={locked}>{selecting ? "取消" : "关闭"}</ActionButton>
      {selecting ? <ActionButton type="submit" variant="primary" disabled={!selected.size} busy={submitting}>
        {unconfirmed ? "重试同一批请求" : selected.size ? `提交同步（${selected.size}）` : "提交同步"}
      </ActionButton> : <ActionButton onClick={refresh} busy={refreshing}>刷新执行状态</ActionButton>}
    </>}>
    {selecting ? <table className={styles.table} aria-label="本页发布记录">
      <colgroup><col className={styles.index} /><col /><col className={styles.date} /></colgroup>
      <thead><tr><th scope="col" className={styles.index}>选择</th><th scope="col">发布记录</th><th scope="col">发布日期</th></tr></thead>
      <tbody>{publications.map(item => <tr key={item.ref} className={selected.has(item.ref) ? styles.editing : undefined}>
        <td className={styles.index}><input className={styles.checkbox} type="checkbox" checked={selected.has(item.ref)}
          aria-label={`选择：${publicationBatchTitle(item)}`} disabled={locked}
          onChange={event => toggle(item.ref, event.target.checked)} /></td>
        <th scope="row"><PublicationIdentity item={item} /></th>
        <td className={styles.meta}>{item.businessDate}</td>
      </tr>)}</tbody>
    </table> : receipt ? <SyncResult receipt={receipt} publications={publications} /> : null}
  </PublicationBatchDialog>;
}

function SyncResult({ receipt, publications }: { receipt: api.PublicationSyncReceipt; publications: readonly api.Publication[] }) {
  const origins = new Map(publications.map(item => [item.ref, item]));
  const queued = receipt.items.filter(item => item.decision === "accepted" || item.decision === "existing").length;
  return <section className={`${styles.receipt} ${c("ops-sync-result")}`} aria-live="polite">
    <p className={c("ops-sync-receipt")}>命令回执 {ref(receipt.requestRef)} · {receipt.replayed ? "已重放原命令" : "已写入本次命令"} · 进入采集链 {queued} / {receipt.selectedCount} 条</p>
    <ul>
      {receipt.items.map(item => {
        const origin = origins.get(item.publicationRef);
        return <li key={item.publicationRef}>
          {origin ? <PublicationIdentity item={origin} /> : null}
          <div><Tag tone={tone(item)}>{decisionLabel[item.decision]}</Tag><strong>{executionLabel[item.execution.state]}</strong></div>
          {item.execution.state === "author_mismatch" ? <small>
            {item.execution.observedAuthor ? `实际作者为「${item.execution.observedAuthor}」。` : "笔记作者与登记账号不一致。"}请修改发布链接。
          </small> : null}
          <small title={item.code}>{decisionDetail[item.code] ?? item.code}{item.workOrderRef ? ` · 工作单 ${ref(item.workOrderRef)}` : ""}{item.execution.receiptRef ? ` · 回执 ${ref(item.execution.receiptRef)}` : ""}</small>
        </li>;
      })}
    </ul>
  </section>;
}
