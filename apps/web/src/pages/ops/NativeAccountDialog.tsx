import { AccountProfileField } from "./AccountProfileField";
import { useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ActionButton } from "../../shared/ActionButton";
import { ApiError } from "../../shared/api";
import * as api from "./api";
import { Dialog } from "./ui";
import { c } from "./styles";
import { useOpsLeave } from "./useOpsLeave";

/** Minimal, receipt-bound account entry. More fields remain server-owned until their edit flows exist. */
export function NativeAccountDialog({ domainRef, close }: { domainRef: string; close: () => void }) {
  const client = useQueryClient();
  const businesses = useQuery({
    queryKey: ["ops", "account-creation-businesses"],
    queryFn: ({ signal }) =>
      api.get(api.url("account-creation-businesses"), api.accountCreationBusinesses, signal),
  });
  const [selectedDomain, setSelectedDomain] = useState("");
  const options = businesses.data ?? [];
  const defaultDomain = options.find(option => option.domainRef === domainRef)?.domainRef
    ?? (options.length === 1 ? options[0]?.domainRef ?? "" : "");
  const selected = options.find(option => option.domainRef === (selectedDomain || defaultDomain));
  const [platform, setPlatform] = useState<"xhs" | "douyin">("xhs");
  const [accountName, setAccountName] = useState("");
  const [profileUrl, setProfileUrl] = useState("");
  const [platformUserId, setPlatformUserId] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const requestId = useRef<string | null>(null);
  const [retrySameRequest, setRetrySameRequest] = useState(false);
  const [message, setMessage] = useState("");
  const locked = submitting || retrySameRequest;
  const dirty = Boolean(accountName || profileUrl || platformUserId
    || (selectedDomain && selectedDomain !== defaultDomain) || platform !== "xhs");
  const guard = useOpsLeave({ dirty, pending: locked, onClose: close });
  const leave = () => {
    if (submitting) return;
    if (retrySameRequest) {
      setMessage("创建结果未确认。请重试同一请求后再关闭。");
      return;
    }
    guard.requestClose();
  };
  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (submitting || !selected) return;
    const id = requestId.current || crypto.randomUUID();
    requestId.current = id;
    setSubmitting(true); setMessage("");
    try {
      const result = await api.createNativeAccount({
        requestId: id, domainRef: selected.domainRef, platform, accountName,
        profileUrl: profileUrl.trim() || null, platformUserId: platformUserId.trim() || null,
        handle: null, status: null, isRetained: null, followerCount: null,
        deviceCode: null, ipLocation: null, notes: null,
      });
      if (result.outcome !== "accepted" && result.outcome !== "unchanged") {
        requestId.current = null; setRetrySameRequest(false);
        setMessage(api.profileLinkProblem(result.code) ?? `未创建：${result.code}`); return;
      }
      requestId.current = null; setRetrySameRequest(false);
      await Promise.all([
        client.invalidateQueries({ queryKey: ["ops", "accounts"] }),
        client.invalidateQueries({ queryKey: ["ops", "businesses"] }),
        client.invalidateQueries({ queryKey: ["ops", "account-creation-businesses"] }),
        client.invalidateQueries({ queryKey: ["ops", "summary"] }),
      ]);
      close();
    } catch (error) {
      if (error instanceof ApiError && !error.answered) {
        setRetrySameRequest(true);
        setMessage("提交结果未确认。请保持字段不变并重试同一请求，避免重复创建账号。");
      } else {
        requestId.current = null; setRetrySameRequest(false);
        setMessage(`未创建：${api.reason(error)}`);
      }
    } finally { setSubmitting(false); }
  }
  return <><Dialog label="新增原生账号" onClose={leave}>
    <form className={c("ops-dialog-body")} onSubmit={submit}>
      <h2>新增账号</h2>
      <label>业务<select required value={selected?.domainRef ?? ""} onChange={e => setSelectedDomain(e.target.value)} disabled={locked || !options.length}>
        <option value="" disabled>请选择业务</option>
        {options.map(option => <option key={option.domainRef} value={option.domainRef}>{option.name}</option>)}
      </select></label>
      {businesses.isPending ? <p role="status">正在读取可选业务…</p> : null}
      {businesses.isError ? <p role="alert">可选业务读取失败。<ActionButton type="button" onClick={() => void businesses.refetch()}>重试</ActionButton></p> : null}
      {businesses.isSuccess && !options.length ? <p role="status">暂无可新增账号的业务，请联系管理员。</p> : null}
      <label>平台<select value={platform} onChange={e => setPlatform(e.target.value as "xhs" | "douyin")} disabled={locked}><option value="xhs">小红书</option><option value="douyin">抖音</option></select></label>
      <label>账号名称<input required maxLength={512} value={accountName} onChange={e => setAccountName(e.target.value)} disabled={locked} /></label>
      <AccountProfileField platform={platform} name={accountName} value={profileUrl} change={setProfileUrl} locked={locked} />
      <label>平台用户编号<input value={platformUserId} onChange={e => setPlatformUserId(e.target.value)} disabled={locked} /></label>
      {message ? <p role="status">{message}</p> : null}
      <footer><ActionButton type="button" onClick={leave} disabled={submitting || retrySameRequest}>取消</ActionButton><ActionButton type="submit" disabled={submitting || !selected}>{submitting ? "正在提交…" : retrySameRequest ? "重试同一请求" : "创建账号"}</ActionButton></footer>
    </form>
  </Dialog>{guard.confirmation}</>;
}
