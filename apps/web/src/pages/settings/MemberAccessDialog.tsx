import { useRef, useState, type FormEvent } from 'react';
import { ActionButton } from '../../shared/ActionButton';
import { ApiError } from '../../shared/api';
import * as api from './teamSettingsApi';
import { ROLE_OPTIONS } from './teamSettingsApi';
import styles from './TeamSettingsPage.module.css';

function accessError(error: unknown) {
  if (!(error instanceof ApiError)) return '暂时无法保存，请重试。';
  if (error.failure.kind === 'network') return '保存结果未确认。内容已锁定，请直接重试同一次保存。';
  if (error.failure.kind === 'invalid_response') return '服务器返回内容无法核对，请刷新名册后核对结果。';
  const code = error.failure.code;
  if (error.failure.status === 403) return '当前会话没有团队管理权限。';
  if (code === 'ops_member_version_changed') return '该成员信息刚被修改过。请关闭后刷新名册再调整。';
  if (code === 'ops_member_role_self') return '不能调整自己的角色，请让另一位管理员操作。';
  if (code === 'ops_member_disabled') return '该成员已停用，不能再调整权限或分组。';
  if (code === 'ops_group_unavailable') return '所选分组已不可用，请刷新后重新选择。';
  if (error.failure.status === 422) return '请填写调整原因并检查所选角色。';
  return '服务器暂时无法完成此操作，请稍后重试。';
}

/** Role and group are separate server commands; each keeps its request identity until answered. */
export function MemberAccessDialogBody({ member, groups, isSelf, onSaved }: {
  member: api.TeamMember;
  groups: api.TeamGroup[];
  isSelf: boolean;
  onSaved: (summary: string) => void;
}) {
  const [role, setRole] = useState(member.role);
  const [groupRef, setGroupRef] = useState(member.groupRef ?? '');
  const [reason, setReason] = useState('');
  const [busy, setBusy] = useState(false);
  const [unconfirmed, setUnconfirmed] = useState(false);
  const [notice, setNotice] = useState('');
  // What the server has already accepted in this dialog, so a retry only sends what is left.
  const [saved, setSaved] = useState<{ role: api.TeamMember['role']; group: string | null; version: number }>({
    role: member.role, group: member.groupRef, version: member.version,
  });
  const requests = useRef<{ role?: string; group?: string }>({});
  const locked = busy || unconfirmed;
  const roleLabel = (value: string) => ROLE_OPTIONS.find(option => option.value === value)?.label ?? value;
  const groupLabel = (value: string | null) => value ? `分组改为${groups.find(group => group.groupRef === value)?.displayName ?? '所选分组'}` : '已移出分组';
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (busy) return;
    let current = saved;
    const roleChanged = role !== current.role;
    const groupChanged = (groupRef || null) !== current.group;
    if (!roleChanged && !groupChanged) { setNotice('角色和分组都没有变化。'); return; }
    if (!reason.trim()) { setNotice('请填写调整原因，便于日后追溯。'); return; }
    setBusy(true); setNotice('');
    const done: string[] = [];
    let step: 'role' | 'group' = 'role';
    try {
      if (roleChanged) {
        requests.current.role ??= crypto.randomUUID();
        const result = await api.changeRole(member.memberRef, { requestId: requests.current.role, expectedVersion: current.version, role, reason });
        current = { ...current, role: result.role, version: result.resultingVersion };
        requests.current.role = undefined;
        done.push(`角色改为${roleLabel(result.role)}`);
      }
      step = 'group';
      if (groupChanged) {
        const target = groupRef || null;
        requests.current.group ??= crypto.randomUUID();
        await api.assignGroup(member.memberRef, { requestId: requests.current.group, groupRef: target, reason });
        current = { ...current, group: target };
        requests.current.group = undefined;
        done.push(groupLabel(target));
      }
      setUnconfirmed(false);
      onSaved(`${member.displayName}：${done.join('，')}。`);
    } catch (error) {
      const network = error instanceof ApiError && error.failure.kind === 'network';
      // A definitive answer ends that request; a later attempt is a new command with a new id.
      if (!network) requests.current[step] = undefined;
      setUnconfirmed(network);
      const failed = step === 'role' ? '角色未保存' : '分组未保存';
      setNotice(done.length ? `已保存：${done.join('，')}。${failed}：${accessError(error)}` : accessError(error));
    } finally {
      setSaved(current);
      setBusy(false);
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
      <select value={groupRef} disabled={locked} onChange={event => setGroupRef(event.target.value)}>
        <option value="">不属于任何分组</option>
        {groups.map(group => <option key={group.groupRef} value={group.groupRef}>{group.displayName}</option>)}
      </select>
    </label>
    {role === 'lead' && !groupRef ? <p className={styles.hint}>组长需要加入一个分组，才能看到组内成员的数据。</p> : null}
    <label>调整原因<textarea data-initial-focus value={reason} maxLength={1000} disabled={locked} onChange={event => setReason(event.target.value)} placeholder="例如：接手二组账号" /></label>
    {notice ? <p className={styles.error} role="status">{notice}</p> : null}
    <footer className={styles.formActions}>
      <ActionButton type="submit" variant="primary" busy={busy}>{unconfirmed ? '重试保存' : '保存调整'}</ActionButton>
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
