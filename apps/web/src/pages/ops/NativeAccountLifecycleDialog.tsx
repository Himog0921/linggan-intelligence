import { AccountProfileField } from "./AccountProfileField";
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ActionButton } from "../../shared/ActionButton";
import { ApiError } from "../../shared/api";
import * as api from "./api";
import { accountStatus } from "./format";
import { Dialog } from "./ui";
import { c } from "./styles";
import { useOpsLeave } from "./useOpsLeave";

function nullable(value: string) { return value.trim() || null; }
function count(value: string): number | null | undefined {
  if (!value.trim()) return null;
  const parsed = Number(value);
  return Number.isSafeInteger(parsed) && parsed >= 0 ? parsed : undefined;
}
function useReceiptCommand(close: () => void) {
  const client = useQueryClient();
  const requestId = useRef<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [retry, setRetry] = useState(false);
  const [stale, setStale] = useState(false);
  const [message, setMessage] = useState("");
  async function submit(run: (requestId: string) => ReturnType<typeof api.updateNativeAccount>) {
    if (submitting) return;
    const id = requestId.current || crypto.randomUUID(); requestId.current = id;
    setSubmitting(true); setMessage("");
    try {
      const receipt = await run(id);
      if (receipt.outcome === "accepted" || receipt.outcome === "unchanged") {
        requestId.current = null; setRetry(false);
        await Promise.all([client.invalidateQueries({ queryKey: ["ops", "accounts"] }), client.invalidateQueries({ queryKey: ["ops", "summary"] })]);
        close(); return;
      }
      requestId.current = null; setRetry(false);
      setStale(receipt.outcome === "stale");
      setMessage(receipt.outcome === "stale" ? "记录已被其他操作更新，未覆盖。列表已刷新，请重新核对。" : api.profileLinkProblem(receipt.code) ?? `服务器拒绝：${receipt.code}`);
      if (receipt.outcome === "stale") await client.invalidateQueries({ queryKey: ["ops", "accounts"] });
    } catch (error) {
      if (error instanceof ApiError && !error.answered) {
        setRetry(true); setMessage("提交结果未确认。字段已锁定，请重试同一请求以避免重复操作。");
      } else { requestId.current = null; setRetry(false); setMessage(`操作未完成：${api.reason(error)}`); }
    } finally { setSubmitting(false); }
  }
  function leave(requestClose: () => void) {
    if (submitting) return;
    if (retry) {
      setMessage("提交结果未确认。请重试同一请求后再关闭。");
      return;
    }
    requestClose();
  }
  return { submitting, retry, stale, message, locked: submitting || retry, submit, leave };
}

export function ImportedAccountEditDialog({ account, close }: { account: api.Account; close: () => void }) {
  const [deviceCode, setDeviceCode] = useState(account.deviceCode ?? "");
  const [profileUrl, setProfileUrl] = useState(account.profileUrl ?? "");
  const [profileEdited, setProfileEdited] = useState(false);
  // Re-pasting the same imported short URL must still run the server's redirect check.
  const profileChanged = nullable(profileUrl) !== account.profileUrl || (profileEdited && account.syncIdentity === "short_link");
  const dirty = nullable(deviceCode) !== account.deviceCode || profileChanged;
  const command = useReceiptCommand(close);
  const guard = useOpsLeave({ dirty, pending: command.locked, onClose: close });
  const leave = () => command.leave(guard.requestClose);
  return <><Dialog label="编辑迁入账号资料" onClose={leave}>
    <form className={c("ops-dialog-body")} onSubmit={event => {
      event.preventDefault();
      void command.submit(requestId => api.updateImportedAccount(account.ref, {
        requestId, expectedVersion: account.deviceCodeVersion, deviceCode: nullable(deviceCode),
        ...(profileChanged ? { profileUrl: nullable(profileUrl) } : {}),
      }));
    }}>
      <h2>编辑账号资料</h2>
      <p>{account.name}</p>
      <AccountProfileField platform={account.platform} name={account.name} value={profileUrl} saved={account.profileUrl}
        change={value => { setProfileEdited(true); setProfileUrl(value); }} locked={command.locked} />
      <label>设备编号<input maxLength={512} value={deviceCode} disabled={command.locked}
        onChange={event => setDeviceCode(event.target.value)} /></label>
      {command.message ? <p role="status">{command.message}</p> : null}
      <footer>
        <ActionButton type="button" onClick={leave} disabled={command.locked}>取消</ActionButton>
        <ActionButton type="submit" variant="primary" disabled={!dirty || command.submitting}>
          {command.submitting ? "正在保存…" : command.retry ? "重试同一请求" : "保存资料"}
        </ActionButton>
      </footer>
    </form>
  </Dialog>{guard.confirmation}</>;
}

export function ImportedAccountStatusDialog({ account, version, close }: { account: api.Account; version: number; close: () => void }) {
  const initial = api.operatingStatuses.find(value => value === account.status) ?? "";
  const [status, setStatus] = useState<api.OperatingStatus | "">(initial);
  const command = useReceiptCommand(close);
  const guard = useOpsLeave({ dirty: status !== initial, pending: command.locked, onClose: close });
  const leave = () => command.leave(guard.requestClose);
  return <><Dialog label="编辑运营状态" onClose={leave}>
    <form className={c("ops-dialog-body")} onSubmit={event => {
      event.preventDefault();
      if (status && status !== initial && !command.stale) {
        void command.submit(requestId => api.updateImportedAccountStatus(account.ref, {
          requestId, expectedVersion: version, status,
        }));
      }
    }}>
      <h2>编辑运营状态</h2>
      <p>{account.name} · 当前{account.status ? accountStatus[account.status] ?? account.status : "未填"}</p>
      <label>运营状态
        <select required value={status} disabled={command.locked || command.stale}
          onChange={event => setStatus(api.operatingStatuses.find(value => value === event.target.value) ?? "")}>
          <option value="" disabled>选择运营状态</option>
          {api.operatingStatuses.map(value => <option key={value} value={value}>{accountStatus[value]}</option>)}
        </select>
      </label>
      {command.message ? <p role="status">{command.stale ? "记录已被其他操作更新。请关闭后重新打开编辑，核对最新状态。" : command.message}</p> : null}
      <footer>
        <ActionButton type="button" onClick={leave} disabled={command.locked}>取消</ActionButton>
        <ActionButton type="submit" variant="primary" disabled={command.submitting || command.stale || !status || status === initial}>
          {command.submitting ? "正在保存…" : command.retry ? "重试同一请求" : "保存状态"}
        </ActionButton>
      </footer>
    </form>
  </Dialog>{guard.confirmation}</>;
}

export function NativeAccountEditDialog({ account, close }: { account: api.Account; close: () => void }) {
  const initialStatus = account.status === "warming" || account.status === "paused" ? account.status : "active";
  const [name, setName] = useState(account.name); const [profileUrl, setProfileUrl] = useState(account.profileUrl || "");
  const [handle, setHandle] = useState(account.handle || ""); const [status, setStatus] = useState<"active" | "warming" | "paused">(initialStatus);
  const [retained, setRetained] = useState(account.isRetained ?? true); const [followers, setFollowers] = useState(account.followerCount?.toString() || "");
  const [deviceCode, setDeviceCode] = useState(account.deviceCode || ""); const [ipLocation, setIpLocation] = useState(account.ipLocation || ""); const [notes, setNotes] = useState(account.notes || "");
  const command = useReceiptCommand(close);
  const dirty = name !== account.name || profileUrl !== (account.profileUrl || "") || handle !== (account.handle || "")
    || status !== initialStatus || retained !== (account.isRetained ?? true)
    || followers !== (account.followerCount?.toString() || "") || deviceCode !== (account.deviceCode || "")
    || ipLocation !== (account.ipLocation || "") || notes !== (account.notes || "");
  const guard = useOpsLeave({ dirty, pending: command.locked, onClose: close });
  const leave = () => command.leave(guard.requestClose);
  function onSubmit(event: React.FormEvent) {
    event.preventDefault(); const followerCount = count(followers);
    if (followerCount === undefined) return;
    void command.submit(requestId => api.updateNativeAccount(account.ref, { requestId, expectedVersion: account.nativeVersion!, accountName: name, profileUrl: nullable(profileUrl), handle: nullable(handle), status, isRetained: retained, followerCount, deviceCode: nullable(deviceCode), ipLocation: nullable(ipLocation), notes: nullable(notes) }));
  }
  return <><Dialog label="编辑原生账号" className="ops-account-edit" onClose={leave}>
    <form className={c("ops-account-edit-form")} onSubmit={onSubmit}>
      <header>
        <h2><IntelligenceIcon name="edit" size={18}/> 编辑账号资料</h2>
        <p className={c("ops-note")}>平台和平台账号身份沿用当前记录，历史归属据此保留。</p>
      </header>
      <div className={c("ops-account-edit-scroll")}>
        <fieldset>
          <legend>账号基础</legend>
          <label>账号名称<input required maxLength={512} value={name} onChange={e => setName(e.target.value)} disabled={command.locked} /></label>
          <AccountProfileField platform={account.platform} name={name} value={profileUrl} saved={account.profileUrl}
            change={setProfileUrl} locked={command.locked} />
          <label>账号号 / Handle<input maxLength={512} value={handle} onChange={e => setHandle(e.target.value)} disabled={command.locked} /></label>
        </fieldset>
        <fieldset>
          <legend>运营信息</legend>
          <label>账号状态<select value={status} onChange={e => setStatus(e.target.value as typeof status)} disabled={command.locked}><option value="active">运营中</option><option value="warming">养号中</option><option value="paused">暂停</option></select></label>
          <label>粉丝数（可选）<input type="number" min="0" step="1" value={followers} onChange={e => setFollowers(e.target.value)} disabled={command.locked} /></label>
          <label>设备编号<input maxLength={512} value={deviceCode} onChange={e => setDeviceCode(e.target.value)} disabled={command.locked} /></label>
          <label>IP 所在地<input maxLength={512} value={ipLocation} onChange={e => setIpLocation(e.target.value)} disabled={command.locked} /></label>
          <label className={c("ops-account-retained")}><input type="checkbox" checked={retained} onChange={e => setRetained(e.target.checked)} disabled={command.locked} /> 保留账号</label>
          <label>备注<textarea maxLength={4000} value={notes} onChange={e => setNotes(e.target.value)} disabled={command.locked} /></label>
        </fieldset>
      </div>
      <footer>
        {command.message ? <p role="status">{command.message}</p> : null}
        <ActionButton type="button" onClick={leave} disabled={command.locked}>取消</ActionButton>
        <ActionButton type="submit" variant="primary" disabled={command.submitting}>{command.submitting ? "正在保存…" : command.retry ? "重试同一请求" : "保存资料"}</ActionButton>
      </footer>
    </form>
  </Dialog>{guard.confirmation}</>;
}

export function NativeAccountArchiveDialog({ account, restore, close }: { account: api.Account; restore: boolean; close: () => void }) {
  const [reason, setReason] = useState("");
  const command = useReceiptCommand(close);
  const guard = useOpsLeave({ dirty: reason !== "", pending: command.locked, onClose: close });
  const leave = () => command.leave(guard.requestClose);
  function onSubmit(event: React.FormEvent) { event.preventDefault(); void command.submit(requestId => (restore ? api.restoreNativeAccount : api.archiveNativeAccount)(account.ref, { requestId, expectedVersion: account.nativeVersion!, reason })); }
  const verb = restore ? "恢复" : "归档";
  return <><Dialog label={`${verb}原生账号`} onClose={leave}><form className={c("ops-dialog-body")} onSubmit={onSubmit}>
    <h2><IntelligenceIcon name={restore ? "restore" : "archive"} size={18}/> {verb}账号</h2><p className={c("ops-note")}>{restore ? "恢复后可再次登记发布；不会补造历史发布或责任记录。" : "归档后不再可登记发布或编辑；历史记录和原生回执保留。"}</p>
    <label>{verb}原因<input required maxLength={1000} value={reason} onChange={e => setReason(e.target.value)} disabled={command.locked} /></label>{command.message ? <p role="status">{command.message}</p> : null}
    <footer><ActionButton type="button" onClick={leave} disabled={command.locked}>取消</ActionButton><ActionButton type="submit" disabled={command.submitting}>{command.submitting ? "正在提交…" : command.retry ? "重试同一请求" : `确认${verb}`}</ActionButton></footer>
  </form></Dialog>{guard.confirmation}</>;
}
