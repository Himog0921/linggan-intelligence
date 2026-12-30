import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ActionButton } from "../../shared/ActionButton";
import * as api from "./api";
import { platformLabel, safeHref } from "./format";
import styles from "./PublicationBatchDialog.module.css";
import { PublicationBatchDialog } from "./PublicationBatchDialog";
import { useOpsLeave } from "./useOpsLeave";

type Account = Pick<api.Account, "ref" | "name" | "platform" | "deviceCode">;
type Fields = { publicationUrl: string; accountRef: string; publishedOn: string; title: string };
type Row = Fields & { id: number; saved?: boolean; feedback?: string };
type Command = api.NativePublicationCommand & { requestId: string };
const maxRows = 100;

const rejectionText: Record<string, string> = {
  ops_native_account_inactive: "账号已停用，请更换。",
  ops_native_account_not_found: "找不到这个账号，请重新选择。",
  ops_native_forbidden: "你没有该账号的发布登记权限。",
  ops_native_publication_date_invalid: "请检查发布日期。",
  ops_native_url_invalid: "请检查发布链接和账号平台。",
  ops_native_input_invalid: "请检查这条发布的填写内容。",
};

function rowName(id: number, field: keyof Fields) {
  return `publication-${id}-${field}`;
}

function initialRow(id: number, accountRef: string, publishedOn = "", publicationUrl = ""): Row {
  return { id, accountRef, publishedOn, publicationUrl, title: "" };
}

function invalidField(row: Row): { field: keyof Fields; feedback: string } | undefined {
  if (!safeHref(row.publicationUrl)) {
    return { field: "publicationUrl", feedback: "请输入完整的发布链接。" };
  }
  if (!row.accountRef) return { field: "accountRef", feedback: "请选择账号。" };
  if (!row.publishedOn) return { field: "publishedOn", feedback: "请选择发布日期。" };
}

function xhsNoteId(raw: string) {
  const url = safeHref(raw);
  if (!url) return;
  const { hostname, pathname } = new URL(url);
  if (hostname === "xiaohongshu.com" || hostname === "www.xiaohongshu.com") {
    return /^\/(?:explore|discovery\/item)\/([0-9a-f]{24})\/?$/.exec(pathname)?.[1];
  }
}

export function NativePublicationBatchDialog({ accounts, close }: {
  accounts: readonly Account[];
  close: () => void;
}) {
  const client = useQueryClient();
  const nextId = useRef(2);
  const pending = useRef<{ rows: Row[]; commands: Command[] } | null>(null);
  const initialAccount = accounts.length === 1 ? accounts[0]!.ref : "";
  const [defaultAccount, setDefaultAccount] = useState("");
  const [defaultDate, setDefaultDate] = useState("");
  const [rows, setRows] = useState(() => [initialRow(1, initialAccount)]);
  const [invalid, setInvalid] = useState<{ id: number; field: keyof Fields }>();
  const [pasteOpen, setPasteOpen] = useState(false);
  const [paste, setPaste] = useState("");
  const [syncNew, setSyncNew] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [unconfirmed, setUnconfirmed] = useState(false);
  const [message, setMessage] = useState("");
  const [linkWarnings, setLinkWarnings] = useState<{ key: string; values: Map<number, string> }>();
  const checkedLinks = useMemo(() => rows.filter(row => !row.saved && safeHref(row.publicationUrl))
    .filter(row => accounts.some(account => account.ref === row.accountRef && account.platform === "xhs"))
    .map(({ id, accountRef, publicationUrl }) => ({ id, accountRef, publicationUrl })), [accounts, rows]);
  // Use URL and account identity so an earlier check can never annotate a corrected row.
  const linksKey = JSON.stringify(checkedLinks);
  useEffect(() => {
    const links: { id: number; accountRef: string; publicationUrl: string }[] = JSON.parse(linksKey);
    if (!links.length) return;
    const controller = new AbortController();
    const check = window.setTimeout(() => {
      void api.checkPublicationLinks(links.map(({ accountRef, publicationUrl }) => ({ accountRef, publicationUrl })), controller.signal)
        .then(codes => {
          const values = new Map<number, string>();
          codes.forEach((code, index) => {
            const message = api.publicationLinkError(code);
            if (message) values.set(links[index]!.id, message);
          });
          if (!controller.signal.aborted) setLinkWarnings({ key: linksKey, values });
        }).catch(() => { /* The registration command repeats validation if this check is unavailable. */ });
    }, 300);
    return () => { window.clearTimeout(check); controller.abort(); };
  }, [linksKey]);
  const active = rows.filter(row => !row.saved);
  const noteRows = rows.flatMap(row => {
    if (accounts.find(account => account.ref === row.accountRef)?.platform !== "xhs") return [];
    const note = xhsNoteId(row.publicationUrl);
    return note ? [{ id: row.id, accountRef: row.accountRef, note }] : [];
  });
  const duplicateFeedback = new Map(noteRows.flatMap(row => {
    const original = noteRows.find(other => other.note === row.note && other.accountRef !== row.accountRef);
    const account = original && accounts.find(candidate => candidate.ref === original.accountRef);
    return account
      ? [[row.id, `「${account.name}」也填写了这篇笔记，请核对发布链接。`] as const] : [];
  }));
  const savedCount = rows.length - active.length;
  const linkWarning = (id: number) => duplicateFeedback.get(id)
    ?? (linkWarnings?.key === linksKey ? linkWarnings.values.get(id) : undefined);
  const locked = submitting || unconfirmed;
  const dirty = !!paste.trim() || !!defaultDate || !!defaultAccount ||
    active.some(row => row.publicationUrl.trim() || row.publishedOn || row.title || row.accountRef !== initialAccount);
  const guard = useOpsLeave({ dirty, pending: locked, onClose: close });
  function leave() {
    if (locked) return;
    if (!active.length) close();
    else guard.requestClose();
  }

  function edit(id: number, field: keyof Fields, value: string) {
    setRows(current => current.map(row => row.id === id ? { ...row, [field]: value, feedback: undefined } : row));
    if (invalid?.id === id) setInvalid(undefined);
    setMessage("");
  }

  function applyDefaults() {
    setRows(current => current.map(row => row.saved ? row : {
      ...row, accountRef: defaultAccount || row.accountRef, publishedOn: defaultDate || row.publishedOn, feedback: undefined,
    }));
    setInvalid(undefined);
    setMessage("");
  }

  function addRow() {
    const row = initialRow(nextId.current++, defaultAccount || initialAccount, defaultDate);
    setRows(current => [...current, row]);
    setMessage("");
  }

  function addPastedLinks() {
    const links = paste.split(/\r?\n/).map(link => link.trim()).filter(Boolean);
    const blankCount = active.filter(row => !row.publicationUrl.trim()).length;
    if (rows.length + Math.max(0, links.length - blankCount) > maxRows) {
      setMessage(`一批最多填写 ${maxRows} 条发布记录。请减少链接后再添加。`);
      return;
    }
    const next = rows.map(row => {
      if (row.saved || row.publicationUrl.trim() || !links.length) return row;
      return { ...row, accountRef: row.accountRef || defaultAccount, publicationUrl: links.shift()!, feedback: undefined };
    });
    for (const link of links) next.push(initialRow(nextId.current++, defaultAccount || initialAccount, defaultDate, link));
    setRows(next);
    setPaste("");
    setPasteOpen(false);
    setInvalid(undefined);
    setMessage("");
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting || !active.length || (pending.current && !unconfirmed)) return;
    if (!pending.current) {
      for (const row of active) {
        const duplicate = linkWarning(row.id);
        const problem = duplicate ? { field: "publicationUrl" as const, feedback: duplicate } : invalidField(row);
        if (!problem) continue;
        setInvalid({ id: row.id, field: problem.field });
        setRows(current => current.map(item => item.id === row.id ? { ...item, feedback: problem.feedback } : item));
        setMessage(`请检查第 ${rows.indexOf(row) + 1} 行。`);
        const field = event.currentTarget.elements.namedItem(rowName(row.id, problem.field));
        if (field instanceof HTMLElement) field.focus();
        return;
      }
      const commands = active.map(row => ({
        requestId: crypto.randomUUID(), accountRef: row.accountRef, publicationUrl: row.publicationUrl.trim(),
        publishedOn: row.publishedOn, title: row.title.trim() || null, canonicalUrl: null, body: null,
      }));
      pending.current = { rows: active, commands };
    }
    const request = pending.current;
    setSubmitting(true);
    setMessage("");
    try {
      const receipt = await api.createNativePublicationBatch(request.commands);
      const outcomes = new Map(receipt.items.map((item, index) => [request.rows[index]!.id, item]));
      const count = receipt.items.filter(item => item.outcome === "accepted" || item.outcome === "unchanged").length;
      setRows(current => current.map(row => {
        const item = outcomes.get(row.id);
        if (!item) return row;
        if (item.outcome === "accepted") return { ...row, saved: true, feedback: "已登记" };
        if (item.outcome === "unchanged") return { ...row, saved: true, feedback: "已有登记" };
        return { ...row, feedback: api.publicationLinkError(item.code) || rejectionText[item.code] || "未登记，请核对后重试。" };
      }));
      const registration = count === request.rows.length ? `本批 ${count} 条已登记。` : `已登记 ${count} 条，${request.rows.length - count} 条待修正。`;
      setMessage(registration);
      pending.current = null;
      setUnconfirmed(false);
      if (syncNew) {
        const fresh = receipt.items.filter(item => item.outcome === "accepted");
        const refs = fresh.flatMap(item => item.recordRef ? [item.recordRef] : []);
        if (refs.length && refs.length === fresh.length) {
          setMessage(registration + " 正在提交同步…");
          const summary = await syncRegistered(refs, request.commands[0]!.requestId);
          setMessage(registration + " " + summary);
        } else if (fresh.length) {
          setMessage(registration + " 缺少发布编号，请在列表提交同步。");
        }
      }
      if (count) void Promise.all(["publications", "daily", "summary"].map(key => client.invalidateQueries({ queryKey: ["ops", key] })));
    } catch (error) {
      const failure = api.nativeBatchFailure(error);
      if (failure === "rejected") {
        pending.current = null;
        setUnconfirmed(false);
        setMessage(`登记未受理：${api.reason(error)}`);
      } else {
        setUnconfirmed(true);
        setMessage(failure === "session_expired"
          ? "登录已失效，登记结果待核实。请在新标签页用原账号重新登录，再回到本页重试同一批请求。"
          : "登记结果待核实。请重试原请求，已登记记录不会重复写入。");
      }
    } finally {
      setSubmitting(false);
    }
  }

  // Registration has its own durable result. A missing sync reply must never
  // put successful registrations back into the registration retry flow.
  async function syncRegistered(refs: string[], batchKey: string) {
    try {
      const result = await api.createPublicationSync(refs, batchKey);
      const admitted = result.items.filter(item => item.decision === "accepted" || item.decision === "existing").length;
      return `同步已受理 ${admitted}/${refs.length} 条。请在发布记录查看进度。`;
    } catch {
      return "同步回执未确认，请到发布记录核对，无需重新登记。";
    }
  }

  const options = accounts.map(account => (
    <option key={account.ref} value={account.ref}>{account.name} · {platformLabel[account.platform]}{account.deviceCode ? ` · 设备 ${account.deviceCode}` : ""}</option>
  ));

  return <>
    <PublicationBatchDialog wide title="新增发布" description="可一次粘贴多条链接。切换账号后，请逐行核对实际发布账号和日期。"
      onClose={leave} closeDisabled={locked} onSubmit={submit}
      controls={<div className={styles.controls}>
        <label>批量账号<select value={defaultAccount} disabled={locked || !active.length} onChange={event => setDefaultAccount(event.target.value)}>
          <option value="">不改账号</option>{options}
        </select></label>
        <label>批量日期<input type="date" value={defaultDate} disabled={locked || !active.length} onChange={event => setDefaultDate(event.target.value)} /></label>
        <ActionButton disabled={locked || !active.length || !defaultAccount && !defaultDate} onClick={applyDefaults}>应用到待登记行</ActionButton>
        <ActionButton className={styles.push} aria-expanded={pasteOpen} disabled={locked || !active.length} onClick={() => {
          if (pasteOpen) setPaste("");
          setPasteOpen(!pasteOpen);
        }}>{pasteOpen ? "取消粘贴" : "粘贴链接"}</ActionButton>
        <ActionButton disabled={locked || !active.length || rows.length >= maxRows} onClick={addRow}>添加一行</ActionButton>
      </div>}
      status={<span role="status">{message || (savedCount ? `已登记 ${savedCount} 条 · 待登记 ${active.length} 条` : `待登记 ${active.length} 条`)}</span>}
      actions={<>
        {active.length > 0 && <label><input type="checkbox" checked={syncNew} disabled={locked}
          onChange={event => setSyncNew(event.target.checked)} />登记后同步新增作品</label>}
        <ActionButton onClick={leave} disabled={locked}>{active.length ? "取消" : "完成"}</ActionButton>
        {active.length ? <ActionButton type="submit" variant="primary" busy={submitting} disabled={!!paste.trim() && !unconfirmed}>
          {unconfirmed ? "重试同一批请求" : syncNew ? `登记并同步 ${active.length} 条` : `登记 ${active.length} 条`}
        </ActionButton> : null}
      </>}>
      {pasteOpen ? <div className={styles.paste}>
        <label>发布链接，每行一条<textarea rows={3} value={paste} onChange={event => setPaste(event.target.value)} disabled={locked} /></label>
        <ActionButton onClick={addPastedLinks} disabled={locked || !paste.trim()}>添加链接</ActionButton>
      </div> : null}
      <table className={styles.table} aria-label="待登记发布记录">
        <colgroup><col className={styles.index} /><col /><col className={styles.account} /><col className={styles.date} /><col /><col className={styles.action} /></colgroup>
        <thead><tr><th scope="col" className={styles.index}>序号</th><th scope="col">发布链接</th><th scope="col">账号</th><th scope="col">发布日期</th><th scope="col">标题（可选）</th><th scope="col">操作</th></tr></thead>
        <tbody>{rows.map((row, index) => {
          const number = index + 1;
          const disabled = locked || !!row.saved;
          const errorId = `publication-feedback-${row.id}`;
          const feedback = row.feedback ?? linkWarning(row.id);
          return <tr key={row.id} className={row.saved ? styles.saved : undefined}>
            <th scope="row" className={styles.index}>{number}</th>
            <td>
              <input type="url" name={rowName(row.id, "publicationUrl")} aria-label={`第 ${number} 行发布链接`} placeholder="粘贴发布链接" required
                value={row.publicationUrl} disabled={disabled} aria-invalid={!!feedback && !row.saved && (!invalid || invalid.id !== row.id || invalid.field === "publicationUrl")}
                aria-describedby={feedback ? errorId : undefined} onChange={event => edit(row.id, "publicationUrl", event.target.value)} />
              {feedback ? <span id={errorId} className={`${styles.feedback} ${row.saved ? styles.success : styles.error}`}>{feedback}</span> : null}
            </td>
            <td><select name={rowName(row.id, "accountRef")} aria-label={`第 ${number} 行账号`} value={row.accountRef} disabled={disabled} required
              aria-invalid={invalid?.id === row.id && invalid.field === "accountRef"} aria-describedby={invalid?.id === row.id && invalid.field === "accountRef" ? errorId : undefined}
              onChange={event => edit(row.id, "accountRef", event.target.value)}>
              {!initialAccount && <option value="" disabled>请选择发布账号</option>}{options}
            </select></td>
            <td><input type="date" name={rowName(row.id, "publishedOn")} aria-label={`第 ${number} 行发布日期`} value={row.publishedOn} disabled={disabled} required
              aria-invalid={invalid?.id === row.id && invalid.field === "publishedOn"} aria-describedby={invalid?.id === row.id && invalid.field === "publishedOn" ? errorId : undefined}
              onChange={event => edit(row.id, "publishedOn", event.target.value)} /></td>
            <td><input aria-label={`第 ${number} 行标题`} value={row.title} maxLength={1000} disabled={disabled}
              onChange={event => edit(row.id, "title", event.target.value)} /></td>
            <td>{!row.saved ? <ActionButton variant="quiet" aria-label={`移除第 ${number} 行`} disabled={locked || active.length === 1}
              onClick={() => { setRows(current => current.filter(item => item.id !== row.id)); setMessage(""); }}>移除</ActionButton> : null}</td>
          </tr>;
        })}</tbody>
      </table>
    </PublicationBatchDialog>
    {guard.confirmation}
  </>;
}
