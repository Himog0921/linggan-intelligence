import { useRef, useState, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ActionButton } from "../../shared/ActionButton";
import { IntelligenceIcon } from "../../shared/IntelligenceIcon";
import { ApiError } from "../../shared/api";
import * as api from "./api";
import { platformLabel } from "./format";
import { c } from "./styles";
import { Dialog } from "./ui";
import { useOpsLeave } from "./useOpsLeave";

type PublicationDialogProps = {
  publication: api.Publication;
  close: () => void;
  saved: (message: string, identityChanged?: boolean) => void;
};

function usePublicationCommand({ publication, close, saved }: PublicationDialogProps) {
  const client = useQueryClient();
  const pending = useRef<api.PublicationCommand | null>(null);
  const inFlight = useRef(false);
  const [busy, setBusy] = useState(false);
  const [retry, setRetry] = useState(false);
  const [loginRequired, setLoginRequired] = useState(false);
  const [stale, setStale] = useState(false);
  const [message, setMessage] = useState("");
  async function submit(action: api.PublicationCommand["action"], changes: api.PublicationChanges = {}) {
    if (inFlight.current || stale) return;
    const identity = { requestId: crypto.randomUUID(), expectedVersion: publication.editVersion };
    pending.current ??= action === "edit" ? { ...identity, action, changes } : { ...identity, action };
    inFlight.current = true;
    setBusy(true);
    setMessage("");
    setLoginRequired(false);
    try {
      const submitted = pending.current;
      const receipt = await api.changeNativePublication(publication.ref, submitted);
      if (receipt.outcome === "accepted" && receipt.recordRef !== publication.ref) throw new Error("publication receipt mismatch");
      pending.current = null;
      setRetry(false);
      if (receipt.outcome === "accepted") {
        await Promise.all(["publications", "daily", "summary", "overview", "trend"].map(key =>
          client.invalidateQueries({ queryKey: ["ops", key] })));
        const identityChanged = submitted.action === "edit" && !!(submitted.changes.accountRef || submitted.changes.publicationUrl);
        saved(action === "delete" ? "已删除发布登记。可在「已删除」中恢复。" :
          action === "restore" ? "已恢复发布登记。" : identityChanged
            ? "已保存发布记录。当前账号或链接已变更，请重新同步。" : "已保存发布记录。",
          identityChanged);
        close();
      } else if (receipt.outcome === "stale" || receipt.code === "ops_native_publication_account_changed") {
        setStale(true);
        setMessage("记录已更新。请关闭后重新打开，核对最新值。");
        await client.invalidateQueries({ queryKey: ["ops", "publications"] });
      } else {
        const errors: Record<string, string> = {
          ops_native_forbidden: "当前成员无权更改这条发布记录。",
          ops_native_publication_import_readonly: "历史迁入登记只能补录阅读量和封面点击率。",
          ops_native_url_invalid: "请输入完整的发布链接。",
          ops_native_publication_account_invalid: "请选择同一业务和平台内你当前负责的账号。",
          ops_native_publication_not_found: "这条发布记录已不可用。",
          ops_native_account_unassigned: "请先核实这条发布所属的账号。",
        };
        setMessage(api.publicationLinkError(receipt.code) || errors[receipt.code] || "保存失败。请核对填写内容后重试。");
      }
    } catch (error) {
      if (error instanceof ApiError && error.failure.kind === "http" && error.failure.status === 401) {
        setLoginRequired(true);
        setRetry(true);
        setMessage("登录已失效。请在新标签页用原账号登录，再回来重试同一请求。");
      } else if (!(error instanceof ApiError) || !error.answered
        || (error.failure.kind === "http" && error.failure.status >= 500)) {
        setRetry(true);
        setMessage("提交结果待确认。请重试同一请求。");
      } else {
        pending.current = null;
        setRetry(false);
        setMessage(api.reason(error));
      }
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
  }
  return { submit, busy, retry, stale, message, loginRequired, blocked: busy || retry };
}

function PublicationLoginLink() {
  return <a href="/login?next=%2Fops%2Fpublications" target="_blank" rel="noreferrer">重新登录</a>;
}

const metrics = [
  { key: "likes", label: "点赞" },
  { key: "collects", label: "收藏" },
  { key: "comments", label: "评论" },
] as const;
function inputCount(text: string) {
  const value = text.trim();
  if (!value) return null;
  if (!/^\d+$/.test(value) || !Number.isSafeInteger(Number(value))) return undefined;
  return Number(value);
}
function inputRate(text: string) {
  const value = text.trim();
  if (!value) return null;
  if (!/^(?:\d{1,3}(?:\.\d{1,2})?|\.\d{1,2})$/.test(value) || Number(value) > 100) return undefined;
  return Math.round(Number(value) * 100);
}
function localMinute() {
  const now = new Date();
  return new Date(now.getTime() - now.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
}

export function NativePublicationEditDialog(props: PublicationDialogProps & {
  accounts: readonly api.Account[];
  viewerRef: string;
  focusLink?: boolean;
}) {
  const { publication, accounts, viewerRef, close } = props;
  const native = publication.source === "native";
  const initial = {
    account: publication.accountRef ?? "", date: publication.businessDate, title: publication.title ?? "",
    url: publication.url,
    views: publication.views.value?.toString() ?? "", rate: publication.coverClickRate?.toString() ?? "",
    likes: publication.likes?.toString() ?? "", collects: publication.collects?.toString() ?? "",
    comments: publication.comments?.toString() ?? "",
  };
  const [draft, setDraft] = useState(initial);
  const [initialAsOf] = useState(localMinute);
  const [asOf, setAsOf] = useState(initialAsOf);
  const [error, setError] = useState("");
  const command = usePublicationCommand(props);
  const dirty = Object.keys(initial).some(key => draft[key as keyof typeof draft] !== initial[key as keyof typeof draft]) || asOf !== initialAsOf;
  const guard = useOpsLeave({ dirty, pending: command.blocked, onClose: close });
  const choices = accounts.filter(account => viewerRef && account.currentResponsibleMemberRef === viewerRef
    && account.platform === publication.platform && account.domainRef === publication.registrationDomainRef
    && account.nativeState !== "archived");
  const selectedOffer = choices.some(account => account.ref === draft.account);
  function change(key: keyof typeof draft, value: string) {
    setDraft(previous => ({ ...previous, [key]: value }));
    setError("");
  }
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (command.retry) {
      void command.submit("edit");
      return;
    }
    const changes: api.PublicationChanges = {};
    if (native) {
      if (draft.account !== initial.account && draft.account) {
        if (!selectedOffer) {
          setError("该账号已不在你当前负责的名单里，请重新选择。");
          return;
        }
        changes.accountRef = draft.account;
      }
      if (draft.url.trim() !== initial.url) changes.publicationUrl = draft.url.trim();
      if (draft.date !== initial.date && draft.date) changes.publishedOn = draft.date;
      if (draft.title !== initial.title) changes.title = draft.title.trim() || null;
      for (const metric of metrics) {
        if (draft[metric.key] === initial[metric.key]) continue;
        const amount = inputCount(draft[metric.key]);
        if (amount === undefined) { setError(`${metric.label}请填非负整数。`); return; }
        changes[metric.key] = amount;
      }
    }
    if (draft.views !== initial.views || asOf !== initialAsOf) {
      const count = inputCount(draft.views);
      const time = new Date(asOf);
      if (count === undefined || Number.isNaN(time.getTime())) {
        setError("阅读量请填非负整数，并选择有效的采样时间。");
        return;
      }
      changes.views = { value: count, asOf: time.toISOString() };
    }
    if (draft.rate !== initial.rate) {
      const rate = inputRate(draft.rate);
      if (rate === undefined) { setError("封面点击率请填 0 到 100 的百分数，最多两位小数。"); return; }
      changes.rateBps = rate;
    }
    if (Object.keys(changes).length) void command.submit("edit", changes);
  }
  return <>
    <Dialog label="编辑发布记录" className="ops-publication-editor" onClose={() => { if (!command.blocked) guard.requestClose(); }}>
      <form onSubmit={submit}>
        <header className={c("ops-detail-head")}>
          <div className={c("ops-detail-identity")}>
            <h2>编辑发布记录</h2>
            <div className={c("ops-detail-meta")}>
              <span>{platformLabel[publication.platform]}</span>
              <span>{publication.account?.name ?? "账号待核实"}</span>
              <time dateTime={publication.businessDate}>{publication.businessDate}</time>
            </div>
          </div>
          <ActionButton variant="quiet" onClick={guard.requestClose} disabled={command.blocked}
            aria-label="关闭编辑" title="关闭编辑"><IntelligenceIcon name="close" size={16} /></ActionButton>
        </header>
        <div className={c("ops-publication-edit-scroll")}>
          {native ? <fieldset disabled={command.blocked}>
            <legend>发布信息</legend>
            <div className={c("ops-publication-edit-grid")}>
              {choices.length ? <label>账号<select value={selectedOffer ? draft.account : ""} onChange={event => change("account", event.target.value || initial.account)}>
                {!choices.some(account => account.ref === initial.account) ? <option value="">保持当前账号</option> : null}
                {choices.map(account => <option key={account.ref} value={account.ref}>{account.name}</option>)}
              </select></label> : <div className={c("ops-edit-readonly-account")}>
                <span>账号</span><strong>{publication.account?.name ?? "账号待核实"}</strong>
              </div>}
              <label>发布日期<input required type="date" value={draft.date} onChange={event => change("date", event.target.value)} /></label>
            </div>
            {draft.account !== initial.account || draft.url.trim() !== initial.url
              ? <p className={c("ops-note")}>更换账号或链接后，需要重新同步以核对作者。只交接负责人时，请到账号管理中操作。</p> : null}
            <label>发布链接<input type="url" required maxLength={4096} value={draft.url}
              autoFocus={props.focusLink} onChange={event => change("url", event.target.value)} /></label>
            <label>标题<input maxLength={1000} value={draft.title} onChange={event => change("title", event.target.value)} /></label>
          </fieldset> : <p className={c("ops-note", "ops-edit-import-note")}>历史记录可补录阅读量和封面点击率。</p>}
          <fieldset disabled={command.blocked}>
            <legend>运营指标</legend>
            <p className={c("ops-note")}>清空已填写的数值会标为未填。实际为零时填 0。</p>
            <div className={c("ops-publication-edit-grid")}>
              <label>阅读量<input inputMode="numeric" value={draft.views} onChange={event => change("views", event.target.value)} /></label>
              <label>封面点击率<span className={c("ops-percent-input")}><input inputMode="decimal" value={draft.rate}
                onChange={event => change("rate", event.target.value.replace(/\s*[%％]\s*$/, ""))} /><span aria-hidden="true">%</span></span></label>
            </div>
            <label>阅读量采样时间<input type="datetime-local" value={asOf} onChange={event => setAsOf(event.target.value)} /></label>
            {native ? <div className={c("ops-publication-edit-grid")}>{metrics.map(metric =>
              <label key={metric.key}>{metric.label}<input inputMode="numeric" value={draft[metric.key]} onChange={event => change(metric.key, event.target.value)} /></label>
            )}</div> : null}
          </fieldset>
        </div>
        <footer>
          {error || command.message ? <p role="alert">{error || command.message} {command.loginRequired ? <PublicationLoginLink /> : null}</p> : null}
          <ActionButton disabled={command.blocked} onClick={guard.requestClose}>取消</ActionButton>
          <ActionButton type="submit" variant="primary" busy={command.busy} disabled={command.stale || !dirty}>
            {command.retry ? "重试同一请求" : "保存"}
          </ActionButton>
        </footer>
      </form>
    </Dialog>
    {guard.confirmation}
  </>;
}

export function NativePublicationLifecycleDialog(props: PublicationDialogProps) {
  const { publication, close } = props;
  const command = usePublicationCommand(props);
  const action = publication.deleted ? "restore" : "delete";
  const verb = publication.deleted ? "恢复" : "删除";
  return <Dialog label={`${verb}发布登记`} className="ops-publication-lifecycle" onClose={() => { if (!command.blocked) close(); }}>
    <form className={c("ops-dialog-body")} onSubmit={event => { event.preventDefault(); void command.submit(action); }}>
      <h2>{verb}发布登记？</h2>
      <p>{publication.title || "无标题发布"}</p>
      <p className={c("ops-note")}>{publication.account?.name ?? "账号待核实"} · {publication.businessDate}</p>
      <p className={c("ops-note")}>{publication.deleted ? "恢复后重新计入发布统计。" : "确认后从发布记录移除，并更新统计。可在「已删除」中恢复。"}</p>
      {command.message ? <p role="alert">{command.message} {command.loginRequired ? <PublicationLoginLink /> : null}</p> : null}
      <footer>
        <ActionButton autoFocus disabled={command.blocked} onClick={close}>取消</ActionButton>
        <ActionButton type="submit" variant={publication.deleted ? "primary" : "danger"} busy={command.busy} disabled={command.stale}>
          {command.retry ? "重试同一请求" : `确认${verb}`}
        </ActionButton>
      </footer>
    </form>
  </Dialog>;
}
