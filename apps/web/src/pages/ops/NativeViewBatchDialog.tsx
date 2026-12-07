import { useRef, useState, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ActionButton } from "../../shared/ActionButton";
import * as api from "./api";
import { publicationBatchTitle } from "./format";
import styles from "./PublicationBatchDialog.module.css";
import { PublicationBatchDialog, PublicationIdentity } from "./PublicationBatchDialog";
import { useOpsLeave } from "./useOpsLeave";

function localMinute(date = new Date()) {
  const offset = date.getTimezoneOffset() * 60_000;
  return new Date(date.getTime() - offset).toISOString().slice(0, 16);
}

type Values = Record<string, string>;
type RowResult = { saved: true; viewCount: number } | { saved: false; text: string };
type ViewReport = api.NativeViewBatchReport & { reportKind: "value"; viewCount: number };

/**
 * A batch represents multiple independently durable reports, not one bulk
 * fact. It is deliberately limited to the visible page so every selected
 * publication is identifiable to the operator without exposing internal refs.
 */
export function NativeViewBatchDialog({ publications, close }: { publications: readonly api.Publication[]; close: () => void }) {
  const client = useQueryClient();
  const pending = useRef<ViewReport[] | null>(null);
  const [selected, setSelected] = useState<Values>({});
  const [initialTime] = useState(localMinute);
  const [asOf, setAsOf] = useState(initialTime);
  const [submitting, setSubmitting] = useState(false);
  const [retrySameRequest, setRetrySameRequest] = useState(false);
  const [message, setMessage] = useState("");
  const [results, setResults] = useState<Record<string, RowResult>>({});
  const locked = submitting || retrySameRequest;
  const entries = publications.filter(item => Object.hasOwn(selected, item.ref));
  const guard = useOpsLeave({ dirty: entries.length > 0 || asOf !== initialTime, pending: locked, onClose: close });

  function clearError(ref: string) {
    setResults(current => {
      const next = { ...current };
      delete next[ref];
      return next;
    });
    setMessage("");
  }

  function toggle(item: api.Publication, checked: boolean) {
    if (locked) return;
    setSelected(current => {
      const next = { ...current };
      if (checked) next[item.ref] = item.views.value?.toString() || "";
      else delete next[item.ref];
      return next;
    });
    clearError(item.ref);
  }
  function changeValue(ref: string, value: string) {
    if (locked) return;
    setSelected(current => ({ ...current, [ref]: value }));
    clearError(ref);
  }
  function requestClose() {
    if (!locked) guard.requestClose();
  }
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting || (pending.current && !retrySameRequest)) return;
    if (!pending.current) {
      if (!entries.length) { setMessage("请至少选择一条当前页发布记录。"); return; }
      if (entries.length > 100) { setMessage("单次最多补充 100 条阅读量。请缩小筛选范围后继续。"); return; }
      const asOfInstant = new Date(asOf);
      if (Number.isNaN(asOfInstant.getTime())) {
        setMessage("请选择有效的采样时间。");
        const field = event.currentTarget.elements.namedItem("asOf");
        if (field instanceof HTMLElement) field.focus();
        return;
      }
      const invalid = entries.find(item => !selected[item.ref]!.trim() || !Number.isSafeInteger(Number(selected[item.ref])) || Number(selected[item.ref]) < 0);
      if (invalid) {
        const text = "阅读量必须是非负整数。";
        setResults(current => ({ ...current, [invalid.ref]: { saved: false, text } }));
        setMessage(text);
        const field = event.currentTarget.elements.namedItem(`view-${invalid.ref}`);
        if (field instanceof HTMLElement) field.focus();
        return;
      }
      pending.current = entries.map(item => ({
        publicationRef: item.ref, requestId: crypto.randomUUID(), reportKind: "value",
        viewCount: Number(selected[item.ref]), asOf: asOfInstant.toISOString(),
      }));
    }
    const reports = pending.current;
    setSubmitting(true);
    setMessage("");
    try {
      const receipt = await api.recordNativeViewBatch(reports);
      const next: Record<string, RowResult> = {};
      const failed = new Set<string>();
      for (const [index, item] of receipt.items.entries()) {
        const { publicationRef, viewCount } = reports[index]!;
        if (item.outcome === "accepted" || item.outcome === "unchanged") {
          next[publicationRef] = { saved: true, viewCount };
          continue;
        }
        const text = item.code === "ops_native_as_of_invalid" ? "采样时间无效，请检查。"
          : item.code === "ops_native_forbidden" ? "没有修改该条阅读量的权限。"
          : "未能保存，请核对阅读量后重试。";
        next[publicationRef] = { saved: false, text };
        failed.add(publicationRef);
      }
      const count = reports.length - failed.size;
      pending.current = null;
      setRetrySameRequest(false);
      setResults(current => ({ ...current, ...next }));
      setSelected(current => Object.fromEntries(Object.entries(current).filter(([ref]) => failed.has(ref))));
      if (count) await invalidateViewFacts(client);
      if (!failed.size) { close(); return; }
      setMessage(`已写入 ${count} 条，${failed.size} 条待修正。失败项已保留。`);
    } catch (error) {
      const failure = api.nativeBatchFailure(error);
      if (failure === "rejected") {
        pending.current = null;
        setRetrySameRequest(false);
        setMessage(`服务器拒绝：${api.reason(error)}`);
      } else {
        setRetrySameRequest(true);
        setMessage(failure === "session_expired"
          ? "登录已失效，提交结果未确认。请在新标签页用原账号重新登录，再回到本页重试同一批请求。"
          : "提交结果未确认。请保持选择、数值和采样时间不变并重试同一批请求，系统会按每条原请求身份返回既有结果。");
      }
    } finally { setSubmitting(false); }
  }

  return <>
    <PublicationBatchDialog title="批量补充阅读量" description="勾选本页记录后填写实际阅读量。实际值可以为 0。清除为未知请逐条操作。"
      onClose={requestClose} closeDisabled={locked} onSubmit={submit}
      controls={<div className={styles.controls}>
        <label>统一采样时间<input type="datetime-local" name="asOf" required value={asOf} disabled={locked}
          onChange={event => { setAsOf(event.target.value); setMessage(""); }} /></label>
        <span className={`${styles.push} ${styles.meta}`}>本页 {publications.length} 条</span>
      </div>}
      status={<span role="status">{message || `已选 ${entries.length} 条`}</span>}
      actions={<>
        <ActionButton onClick={requestClose} disabled={locked}>取消</ActionButton>
        <ActionButton type="submit" variant="primary" disabled={!entries.length} busy={submitting}>
          {retrySameRequest ? "重试同一批请求" : "保存批量阅读量"}
        </ActionButton>
      </>}>
      <table className={styles.table} aria-label="当前页阅读量录入">
        <colgroup><col className={styles.index} /><col /><col className={styles.date} /><col className={styles.reading} /></colgroup>
        <thead><tr><th scope="col" className={styles.index}>选择</th><th scope="col">发布记录</th><th scope="col">发布日期</th><th scope="col">实际阅读量</th></tr></thead>
        <tbody>{publications.map(item => {
          const label = publicationBatchTitle(item);
          const checked = Object.hasOwn(selected, item.ref);
          const result = results[item.ref];
          const errorId = `view-feedback-${item.ref}`;
          return <tr key={item.ref} className={checked ? styles.editing : undefined}>
            <td className={styles.index}><input type="checkbox" className={styles.checkbox} aria-label={`选择：${label}`}
              checked={checked} disabled={locked || result?.saved} onChange={event => toggle(item, event.target.checked)} /></td>
            <th scope="row"><PublicationIdentity item={item} /></th>
            <td className={styles.meta}>{item.businessDate}</td>
            <td>
              <input type="number" name={`view-${item.ref}`} className={styles.numeric} aria-label={`阅读量：${label}`}
                required={checked} min="0" step="1" inputMode="numeric" value={result?.saved ? result.viewCount : selected[item.ref] ?? ""}
                placeholder={item.views.value?.toString() ?? "待填"} aria-invalid={!!result && !result.saved}
                aria-describedby={result ? errorId : undefined} disabled={!checked || locked}
                onChange={event => changeValue(item.ref, event.target.value)} />
              {result ? <span id={errorId} className={`${styles.feedback} ${result.saved ? styles.success : styles.error}`}>{result.saved ? "已保存" : result.text}</span> : null}
            </td>
          </tr>;
        })}</tbody>
      </table>
    </PublicationBatchDialog>
    {guard.confirmation}
  </>;
}

async function invalidateViewFacts(client: ReturnType<typeof useQueryClient>) {
  await Promise.all([
    client.invalidateQueries({ queryKey: ["ops", "publications"] }),
    client.invalidateQueries({ queryKey: ["ops", "daily"] }),
    client.invalidateQueries({ queryKey: ["ops", "summary"] }),
    client.invalidateQueries({ queryKey: ["ops", "overview"] }),
    client.invalidateQueries({ queryKey: ["ops", "trend"] }),
  ]);
}
