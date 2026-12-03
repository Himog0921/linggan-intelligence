import { useRef, useState, type FormEvent } from 'react';
import { ActionButton } from '../../shared/ActionButton';
import { ApiError } from '../../shared/api';
import * as api from './teamSettingsApi';
import { ROLE_OPTIONS } from './teamSettingsApi';
import styles from './TeamSettingsPage.module.css';

export function accessError(error: unknown) {
  if (!(error instanceof ApiError)) return '暂时无法保存，请重试。';
  if (error.failure.kind !== 'http' || error.failure.status >= 500) return '保存结果未确认。请重试同一次保存。';
  const code = error.failure.code;
  if (error.failure.status === 403) return '当前会话没有团队管理权限。';
  if (code === 'ops_member_version_changed') return '该成员信息刚被修改过。请关闭后刷新名册再调整。';
  if (code === 'ops_member_role_self') return '不能调整自己的角色，请让另一位管理员操作。';
  if (code === 'ops_member_disabled') return '该成员已停用，不能再调整权限或分组。';
  if (code === 'ops_group_unavailable') return '所选分组已不可用，请刷新后重新选择。';
  if (error.failure.status === 422) return '请填写调整原因并检查所选角色。';
  return '服务器暂时无法完成此操作，请稍后重试。';
}

export function isUnconfirmedAccess(error: unknown) {
  return error instanceof ApiError && (error.failure.kind === 'network'
    || error.failure.kind === 'invalid_response'
    || (error.failure.kind === 'http' && error.failure.status >= 500));
}

export interface PendingAccess {
  request: api.ChangeMemberAccessRequest;
  busy: boolean;
}

export function MemberAccessDialogBody({ member, groups, groupsAvailable, isSelf, pending, onSave }: {
  member: api.TeamMember;
  groups: api.TeamGroup[];
  groupsAvailable: boolean;
  isSelf: boolean;
  pending?: PendingAccess;
  onSave: (request: api.ChangeMemberAccessRequest) => Promise<void>;
}) {
  const [role, setRole] = useState(pending?.request.role ?? member.role);
  const [groupRef, setGroupRef] = useState((pending?.request.group ? pending.request.group.groupRef : member.groupRef) ?? '');
  const [reason, setReason] = useState(pending?.request.reason ?? '');
  const [notice, setNotice] = useState('');
  const locked = pending !== undefined;
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (pending?.busy) return;
    const roleChanged = role !== member.role;
    const groupChanged = (groupRef || null) !== member.groupRef;
    if (!pending && !roleChanged && !groupChanged) { setNotice('角色和分组都没有变化。'); return; }
    if (!pending && !reason.trim()) { setNotice('请填写调整原因，便于日后追溯。'); return; }
    setNotice('');
    try {
      await onSave(pending?.request ?? {
        requestId: crypto.randomUUID(),
        expectedVersion: member.version,
        role: roleChanged ? role : undefined,
        group: groupChanged ? { groupRef: groupRef || null } : undefined,
        reason: reason.trim(),
      });
    } catch (error) {
      if (!isUnconfirmedAccess(error)) setNotice(accessError(error));
    }
  }
  return <form className={styles.form} onSubmit={submit}>
    <fieldset className={styles.choices} disabled={locked || isSelf}>
      <legend>角色</legend>
      {ROLE_OPTIONS.map(option => <label key={option.value} className={styles.choice}>
        <input type="radio" name="member-role" value={option.value} checked={role === option.value} onChange={() => setRole(option.value)} />
        <span>{option.label}<small>{option.hint}</small></span>
      </label>)}
    </fieldset>
    {isSelf ? <p className={styles.hint}>不能调整自己的角色；可以调整自己的分组。</p> : null}
    <label>分组
      <select value={groupRef} disabled={locked || !groupsAvailable} onChange={event => setGroupRef(event.target.value)}>
        <option value="">不属于任何分组</option>
        {groups.map(group => <option key={group.groupRef} value={group.groupRef}>{group.displayName}</option>)}
      </select>
    </label>
    {role === 'lead' && !groupRef ? <p className={styles.hint}>组长需要加入一个分组，才能看到组内成员的数据。</p> : null}
    <label>调整原因<textarea data-initial-focus value={reason} maxLength={1000} disabled={locked} onChange={event => setReason(event.target.value)} placeholder="例如：接手二组账号" /></label>
    {pending ? <p className={styles.notice} role="status">{pending.busy ? '正在保存。收起后可回到此成员查看状态。' : '保存结果未确认。请重试同一次保存。'}</p> : null}
    {notice ? <p className={styles.error} role="status">{notice}</p> : null}
    <footer className={styles.formActions}>
      <ActionButton type="submit" variant="primary" busy={pending?.busy}>{pending && !pending.busy ? '重试保存' : '保存调整'}</ActionButton>
    </footer>
  </form>;
}

export function GroupCreateForm({ onCreated }: { onCreated: (group: { groupRef: string; displayName: string }) => void }) {
  const [name, setName] = useState('');
  const [busy, setBusy] = useState(false);
  const [unconfirmed, setUnconfirmed] = useState(false);
  const [notice, setNotice] = useState('');
  const request = useRef<string | null>(null);
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (busy) return;
    if (!name.trim()) { setNotice('请填写分组名称。'); return; }
    setBusy(true); setNotice('');
    try {
      request.current ??= crypto.randomUUID();
      const created = await api.createGroup({ requestId: request.current, displayName: name.trim() });
      onCreated(created);
    } catch (error) {
      const network = error instanceof ApiError && error.failure.kind === 'network';
      setUnconfirmed(network);
      if (!network) request.current = null;
      setNotice(error instanceof ApiError && error.failure.kind === 'http' && error.failure.code === 'ops_group_name_taken'
        ? '已有同名分组，请换一个名称。'
        : network ? '创建结果未确认。名称已锁定，请直接重试。' : '暂时无法创建分组，请稍后重试。');
    } finally {
      setBusy(false);
    }
  }
  return <form className={styles.form} onSubmit={submit}>
    <label>分组名称<input data-initial-focus required maxLength={160} value={name} disabled={busy || unconfirmed} onChange={event => setName(event.target.value)} placeholder="例如：一组" /></label>
    <p className={styles.hint}>建好分组后，在成员的「角色与分组」里把组长和组员加入该组。</p>
    {notice ? <p className={styles.error} role="status">{notice}</p> : null}
    <footer className={styles.formActions}><ActionButton type="submit" variant="primary" busy={busy}>{unconfirmed ? '重试创建' : '创建分组'}</ActionButton></footer>
  </form>;
}
