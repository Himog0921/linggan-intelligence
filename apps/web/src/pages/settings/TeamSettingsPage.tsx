import { PersonName } from "../ops/PersonName";
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { ModalDialog } from '../../corpus/ModalDialog';
import { OpsFrame } from '../ops/OpsFrame';
import { Empty, OpsConfirmDialog, Status, Tabs } from '../ops/ui';
import { useOpsLeave } from '../ops/useOpsLeave';
import { c } from '../ops/styles';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { ActionButton } from '../../shared/ActionButton';
import { ApiError } from '../../shared/api';
import * as api from './teamSettingsApi';
import styles from './TeamSettingsPage.module.css';
import handbook from 'virtual:cli-handbook';
import { TeamCliPanel } from './CliPage';
import { OffboardingPanel, StopReceipt } from './OffboardingPanel';
import { pendingAccountsUrl, readPendingStop } from './teamSettingsApi';
import { GroupCreateForm, MemberAccessDialogBody, type PendingAccess } from './MemberAccessDialog';
import { ROLE_OPTIONS } from './teamSettingsApi';

const ROSTER_KEY = ['ops-auth', 'members'] as const;
const GROUPS_KEY = ['ops-auth', 'groups'] as const;

interface MemberAccessEditor {
  member: api.TeamMember;
  resumedRequestId?: string;
}

const roleLabel: Record<api.TeamMember['role'], string> = { admin: '管理员', lead: '组长', operator: '运营' };
const stateLabel: Record<api.TeamMember['state'], string> = { active: '可登录', invited: '待签收', disabled: '已停用' };

/** A one-time link handed over through a team channel: an invitation or a password reset. */
interface LinkReceipt {
  kind: 'invite' | 'reset';
  name: string;
  receipt: api.InvitationReceipt;
}

function linkFor(link: LinkReceipt) {
  return api.shareableLink(link.kind === 'invite' ? '/invite/accept' : '/password-reset', link.receipt);
}

function validity(seconds: number) {
  return seconds >= 7200 ? `${Math.floor(seconds / 3600)} 小时` : `${Math.max(1, Math.round(seconds / 60))} 分钟`;
}

function accessError(error: unknown) {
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

function isUnconfirmedAccess(error: unknown) {
  return error instanceof ApiError && (error.failure.kind === 'network'
    || error.failure.kind === 'invalid_response'
    || (error.failure.kind === 'http' && error.failure.status >= 500));
}

function errorText(error: unknown, action: 'invite' | 'deactivate') {
  if (!(error instanceof ApiError)) return action === 'invite' ? '暂时无法创建邀请，请重试。' : '暂时无法停用成员，请重试。';
  if (error.failure.kind === 'network') return action === 'invite'
    ? '邀请创建结果未确认。为避免生成多条有效链接，请先重新读取成员列表并确认。'
    : '停用结果未确认。请保持本次原因不变，重试同一请求。';
  if (error.failure.kind === 'invalid_response') return '服务器返回内容无法核对，请稍后重试。';
  if (error.failure.status === 403) return '当前会话没有团队管理权限。';
  if (error.failure.status === 409) return action === 'invite' ? '此邮箱当前不可邀请。请先刷新成员列表核对状态。' : '成员状态已变化或受最后一位管理员保护。请刷新后核对。';
  if (error.failure.status === 422) return action === 'invite' ? '请检查姓名、邮箱和角色。' : '停用请求内容无效，请检查原因。';
  return '服务器暂时无法完成此操作，请稍后重试。';
}

function GuardedTeamDialog({ labelledBy, restoreFocus, onClose, children }: {
  labelledBy: string;
  restoreFocus?: () => HTMLElement | null;
  onClose: () => void;
  children: (requestClose: () => void, setDirty: (dirty: boolean) => void, setLocked: (locked: boolean) => void) => ReactNode;
}) {
  const [dirty, setDirty] = useState(false);
  const [locked, setLocked] = useState(false);
  const guard = useOpsLeave({ dirty: dirty || locked, onClose });
  const requestClose = () => { if (!locked) guard.requestClose(); };
  return <><ModalDialog labelledBy={labelledBy} className={styles.modal} onClose={requestClose} restoreFocus={restoreFocus}>
    {children(requestClose, setDirty, setLocked)}
  </ModalDialog>{guard.confirmation}</>;
}

function InviteForm({ onCreated, busy, onBusy, groups, onDirty }: {
  onCreated: (receipt: api.InvitationReceipt, name: string, groupNotice: string) => void;
  busy: boolean;
  onBusy: (busy: boolean) => void;
  groups: api.TeamGroup[];
  onDirty: (dirty: boolean) => void;
}) {
  const [email, setEmail] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [role, setRole] = useState<api.TeamMember['role']>('operator');
  const [groupRef, setGroupRef] = useState('');
  const dirty = Boolean(email || displayName || groupRef || role !== 'operator');
  useEffect(() => onDirty(dirty), [dirty, onDirty]);
  const [notice, setNotice] = useState('');
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (busy) return;
    onBusy(true); setNotice('');
    try {
      const receipt = await api.createInvitation({ email, displayName, role });
      let groupNotice = '';
      if (groupRef) {
        try {
          await api.assignGroup(receipt.memberRef, { requestId: crypto.randomUUID(), groupRef, reason: '邀请时分组' });
        } catch {
          groupNotice = '邀请已生成，但分组未确认。请在名册中通过「角色与分组」核对并重新分组。';
        }
      }
      setEmail(''); setDisplayName(''); setRole('operator'); setGroupRef('');
      onCreated(receipt, displayName.trim(), groupNotice);
    } catch (error) { setNotice(errorText(error, 'invite')); }
    finally { onBusy(false); }
  }
  return <form className={styles.form} onSubmit={submit}>
    <label>姓名<input data-initial-focus required value={displayName} disabled={busy} onChange={event => setDisplayName(event.target.value)} /></label>
    <label>工作邮箱<input type="email" required autoComplete="email" value={email} disabled={busy} onChange={event => setEmail(event.target.value)} /></label>
    <fieldset className={styles.choices} disabled={busy}>
      <legend>角色</legend>
      {ROLE_OPTIONS.map(option => <label key={option.value} className={styles.choice}>
        <input type="radio" name="invite-role" value={option.value} checked={role === option.value} onChange={() => setRole(option.value)} />
        <span>{option.label}<small>{option.hint}</small></span>
      </label>)}
    </fieldset>
    <label>分组（可选）
      <select value={groupRef} disabled={busy} onChange={event => setGroupRef(event.target.value)}>
        <option value="">暂不分组</option>
        {groups.map(group => <option key={group.groupRef} value={group.groupRef}>{group.displayName}</option>)}
      </select>
    </label>
    {notice ? <p className={styles.error} role="status">{notice}</p> : null}
    <footer className={styles.formActions}><ActionButton type="submit" variant="primary" busy={busy}>生成邀请链接</ActionButton></footer>
  </form>;
}

function memberStatus(member: api.TeamMember) {
  if (member.state !== 'invited') return stateLabel[member.state];
  if (member.invitationState === 'expired') return '邀请已过期';
  if (member.invitationState === 'revoked') return '邀请已撤销';
  return member.invitationState === 'pending' ? '待签收' : '尚无有效邀请';
}

export function TeamSettingsPage() {
  const [tab, setTab] = useState(() => window.location.hash);
  const grants = tab === '#cli-grants';
  const showCli = tab === '#cli' || grants;
  useEffect(() => {
    const changed = () => setTab(window.location.hash);
    window.addEventListener('hashchange', changed);
    return () => window.removeEventListener('hashchange', changed);
  }, []);
  const client = useQueryClient();
  const roster = useQuery({ queryKey: ROSTER_KEY, enabled: !showCli, queryFn: ({ signal }) => api.fetchRoster(signal), retry: false, refetchOnWindowFocus: false });
  const [showInvite, setShowInvite] = useState(false);
  const [copyNotice, setCopyNotice] = useState('');
  const [filter, setFilter] = useState<api.TeamMember['state'] | 'test'>('active');
  const [link, setLink] = useState<LinkReceipt | null>(null);
  const [linkNotice, setLinkNotice] = useState('');
  const [editing, setEditing] = useState<MemberAccessEditor | null>(null);
  const [pendingAccess, setPendingAccess] = useState<ReadonlyMap<string, PendingAccess>>(() => new Map());
  const savingAccess = useRef(new Set<string>());
  const [creatingGroup, setCreatingGroup] = useState(false);
  const [memberAction, setMemberAction] = useState<{ member: api.TeamMember; kind: 'reset' | 'reissue' | 'revoke' } | null>(null);
  const [resetBusy, setResetBusy] = useState<string | null>(null);
  const [deactivating, setDeactivating] = useState<api.TeamMember | null>(null);
  const [resumeOverride, setResumeOverride] = useState<{ actor: string; stop: ReturnType<typeof readPendingStop> } | null>(null);
  const [viewingReceipt, setViewingReceipt] = useState<string | null>(null);
  const [inviteNotice, setInviteNotice] = useState('');
  const [inviteBusy, setInviteBusy] = useState(false);
  const members = roster.data?.members ?? [];
  // Groups are read only when a dialog needs them; the roster already names each member's group.
  const groups = useQuery({
    queryKey: GROUPS_KEY, queryFn: ({ signal }) => api.fetchGroups(signal),
    enabled: showInvite || editing !== null || creatingGroup, retry: false, refetchOnWindowFocus: false,
  });
  const actor = roster.data?.actorMemberRef ?? null;
  const storedAtEntry = useMemo(() => actor ? readPendingStop(actor) : null, [actor]);
  const resume = resumeOverride?.actor === actor ? resumeOverride.stop : storedAtEntry;
  function openStop(member: api.TeamMember) {
    const saved = actor ? readPendingStop(actor) : null;
    if (saved && actor) {
      setResumeOverride({ actor, stop: saved });
      setDeactivating(null);
    } else {
      setDeactivating(member);
    }
  }
  const pastReceipt = useQuery({
    queryKey: ['ops-auth', 'deactivation', viewingReceipt],
    queryFn: ({ signal }) => api.fetchDeactivation(viewingReceipt ?? '', signal),
    enabled: viewingReceipt !== null, retry: false,
  });
  const staff = members.filter(member => !member.opsTestMember);
  const tests = members.filter(member => member.opsTestMember);
  const current = staff.filter(member => member.state === 'active').length;
  const waiting = staff.filter(member => member.state === 'invited').length;
  const visibleMembers = filter === 'test' ? tests : staff.filter(member => member.state === filter);
  function closeInvite() {
    if (inviteBusy) return;
    setShowInvite(false);
    setLink(null);
    setLinkNotice('');
    setCopyNotice('');
  }
  async function copyInvitation(link: string) {
    try {
      await navigator.clipboard.writeText(link);
      setCopyNotice('已复制链接');
    } catch {
      const input = document.querySelector<HTMLInputElement>('#invite-link');
      input?.focus();
      input?.select();
      setCopyNotice('链接已选中，请手动复制。');
    }
  }
  async function refresh() {
    await Promise.all([client.invalidateQueries({ queryKey: ROSTER_KEY }), client.invalidateQueries({ queryKey: GROUPS_KEY })]);
  }
  function updatePendingAccess(memberRef: string, pending?: PendingAccess) {
    setPendingAccess(current => {
      const next = new Map(current);
      if (pending) next.set(memberRef, pending);
      else next.delete(memberRef);
      return next;
    });
  }
  function openAccess(member: api.TeamMember) {
    setEditing({ member, resumedRequestId: pendingAccess.get(member.memberRef)?.request.requestId });
  }
  async function saveAccess(editor: MemberAccessEditor, request: api.ChangeMemberAccessRequest) {
    const { memberRef, displayName } = editor.member;
    if (savingAccess.current.has(memberRef)) return;
    savingAccess.current.add(memberRef);
    updatePendingAccess(memberRef, { request, busy: true });
    try {
      const receipt = await api.changeMemberAccess(memberRef, request);
      updatePendingAccess(memberRef);
      setEditing(current => current === editor
        || (current?.member.memberRef === memberRef && current.resumedRequestId === request.requestId)
        ? null : current);
      const changes: string[] = [];
      if (request.role !== undefined) changes.push(`角色改为${roleLabel[receipt.role]}`);
      if (request.group !== undefined) {
        const groupName = groups.data?.find(group => group.groupRef === receipt.groupRef)?.displayName;
        changes.push(receipt.groupRef ? `分组改为${groupName ?? '所选分组'}` : '已移出分组');
      }
      setInviteNotice(receipt.outcome === 'unchanged' ? `${displayName}：角色与分组未变化。` : `${displayName}：${changes.join('，')}。`);
      void refresh();
    } catch (error) {
      const unconfirmed = isUnconfirmedAccess(error);
      updatePendingAccess(memberRef, unconfirmed ? { request, busy: false } : undefined);
      const message = accessError(error);
      setInviteNotice(`${displayName}：${message}`);
      if (!unconfirmed) {
        void refresh();
        return message;
      }
    } finally {
      savingAccess.current.delete(memberRef);
    }
  }
  async function issueReset(member: api.TeamMember) {
    if (resetBusy) return;
    setResetBusy(member.memberRef); setInviteNotice('');
    try {
      const receipt = await api.issuePasswordReset(member.memberRef);
      setCopyNotice(''); setLinkNotice('');
      setLink({ kind: 'reset', name: member.displayName, receipt });
    } catch (error) {
      setInviteNotice(error instanceof ApiError && error.failure.kind === 'network'
        ? '重设链接生成结果未确认。再次生成会让上一条链接失效，可直接重试。'
        : error instanceof ApiError && error.failure.kind === 'http' && error.failure.status === 409
          ? '只能为可登录的其他成员生成重设链接；待签收成员请重新生成邀请。'
          : '暂时无法生成重设链接，请稍后重试。');
    } finally {
      setResetBusy(null);
    }
  }
  async function updateInvitation(member: api.TeamMember, revoke: boolean) {
    if (inviteBusy) return;
    setInviteBusy(true); setInviteNotice('');
    try {
      if (revoke && member.invitationRef) {
        await api.revokeInvitation(member.invitationRef);
        setLink(current => current?.receipt.ref === member.invitationRef ? null : current);
        setInviteNotice('邀请已撤销。');
      } else {
        setCopyNotice('');
        const updated = await api.createInvitation({ email: member.email, displayName: member.displayName, role: member.role });
        setLinkNotice('');
        setLink({ kind: 'invite', name: member.displayName, receipt: updated });
      }
    } catch (error) {
      setInviteNotice(errorText(error, 'invite'));
    } finally {
      setInviteBusy(false);
      void refresh();
    }
  }
  return <OpsFrame section="team" domain="all" scope={null} manageTeam
    meta={showCli ? <span>命令行工具 · {handbook.version}</span> : <><span>邀请与重设链接不发邮件</span><span>角色与分组调整立即生效</span></>}>
    <main className={c('ops-main')} aria-labelledby="team-settings-title">
      <h1 id="team-settings-title" className="v7-sr-only" tabIndex={-1}>团队与权限</h1>
      <div className={c('ops-toolbar')}>
        <Tabs label="团队管理" current={grants ? 'cli-grants' : showCli ? 'cli' : 'members'}
          values={[['members', '成员管理'], ['cli', 'CLI 使用手册'], ['cli-grants', '研究授权']]}
          onSelect={value => { window.location.hash = value; }} />
      </div>
      {showCli ? <TeamCliPanel grants={grants} /> : <>
      {inviteNotice ? <p className={c('ops-task-result')} role="status">{inviteNotice}</p> : null}
      <div className={c('ops-toolbar')}>
        <div className={c('ops-tools')}>
          <span className={c('ops-counts')} aria-live="polite">{roster.data ? `成员 ${members.length} · 可登录 ${current} · 待激活 ${waiting}` : ''}</span>
          <ActionButton onClick={() => setCreatingGroup(true)}><IntelligenceIcon name="add" size={16}/>新建分组</ActionButton>
          <ActionButton disabled={inviteBusy} onClick={() => { setLink(null); setCopyNotice(''); setShowInvite(true); }}><IntelligenceIcon name="add" size={16}/>邀请成员</ActionButton>
          <ActionButton busy={roster.isFetching && !roster.isPending} onClick={() => void roster.refetch()}><IntelligenceIcon name="refresh" size={16}/>刷新</ActionButton>
        </div>
        {roster.data ? <Tabs label="成员状态" current={filter} onSelect={value => setFilter(value as typeof filter)} values={[
          ['active', `可登录 ${current}`],
          ['invited', `待激活 ${waiting}`],
          ['disabled', `已停用 ${staff.length - current - waiting}`],
          ...(tests.length ? [['test', `测试账号 ${tests.length}`] as const] : []),
        ]} /> : null}
      </div>
      {roster.isPending ? <Status>正在读取成员名册…</Status> : null}
      {roster.isError ? <Status error retry={() => void roster.refetch()}>成员名册无法读取。{errorText(roster.error, 'invite')}</Status> : null}
      {roster.data ? <div className={c('ops-table-wrap') + ' ' + styles.rosterViewport} role="region" aria-label="成员名册表格，可横向滚动" tabIndex={0}>
        <table className={c('ops-table') + ' ' + styles.members}>
          <colgroup>
            <col className={styles.colMember} /><col className={c('ops-col-platform')} /><col className={c('ops-col-person')} />
            <col className={c('ops-col-state')} /><col className={c('ops-col-number')} /><col />
          </colgroup>
          <thead><tr><th scope="col">成员</th><th scope="col">角色</th><th scope="col">分组</th><th scope="col">状态</th><th scope="col" className={c('ops-number')} title="当前负责的运营账号数">负责账号</th><th scope="col">操作</th></tr></thead>
          <tbody>{visibleMembers.length ? visibleMembers.map(member => <tr key={member.memberRef}>
            <th scope="row">
              <div className={styles.memberIdentity}>
                <b className={c('ops-ellipsis')} title={member.displayName}><PersonName name={member.displayName} memberRef={member.memberRef} />{member.memberRef === actor ? <span className={styles.selfTag}>当前登录</span> : null}</b>
                <small className={c('ops-ellipsis')} title={member.email}>{member.email}</small>
              </div>
            </th>
            <td>{roleLabel[member.role]}</td>
            <td>{member.groupName
              ? <>{member.groupName}{member.groupHasActiveLead === false ? <small className={styles.cellNote}>管理员代管</small> : null}</>
              : <span className={styles.muted}>未分组</span>}</td>
            <td><span className={styles.memberStatus} data-state={member.state}>{memberStatus(member)}</span></td>
            <td className={c('ops-number')}>{member.currentAccountCount}{member.state === 'disabled' && member.currentAccountCount > 0 ? <small className={styles.cellNote}>待接管</small> : null}</td>
            <td><div className={styles.actions}>
              {member.state === 'active' && !member.opsTestMember ? <a href={`/ops/accounts?assign_to=${encodeURIComponent(member.memberRef)}`}>分配账号</a> : null}
              {member.state !== 'disabled' ? <ActionButton variant="quiet" onClick={() => openAccess(member)}>角色与分组</ActionButton> : null}
              {member.state === 'active' && member.memberRef !== actor ? <ActionButton variant="quiet" busy={resetBusy === member.memberRef} disabled={resetBusy !== null && resetBusy !== member.memberRef} onClick={() => setMemberAction({ member, kind: 'reset' })}>重设密码</ActionButton> : null}
              {member.state === 'invited' ? <ActionButton variant="quiet" busy={inviteBusy} onClick={() => setMemberAction({ member, kind: 'reissue' })}>重新生成邀请</ActionButton> : null}
              {member.state === 'invited' && member.invitationState === 'pending' && member.invitationRef
                ? <ActionButton variant="quiet" disabled={inviteBusy} onClick={() => setMemberAction({ member, kind: 'revoke' })}>撤销邀请</ActionButton> : null}
              {member.state === 'disabled' && member.currentAccountCount > 0 ? <a href={pendingAccountsUrl(member.memberRef)}>去接管</a> : null}
              {member.latestDeactivationRef ? <ActionButton variant="quiet" onClick={() => setViewingReceipt(member.latestDeactivationRef)}>查看停用回执</ActionButton> : null}
              {member.state === 'active' && member.memberRef !== actor ? <ActionButton variant="quiet" className={styles.consequence} onClick={() => openStop(member)}>办理离职</ActionButton> : null}
            </div></td>
          </tr>) : <Empty columns={6} text="此状态下暂无成员。" />}</tbody>
        </table>
      </div> : null}
      </>}
    </main>
    {memberAction ? <OpsConfirmDialog
      title={memberAction.kind === 'reset' ? '生成重设密码链接？' : memberAction.kind === 'reissue' ? '重新生成邀请？' : '撤销邀请？'}
      confirmLabel={memberAction.kind === 'revoke' ? '确认撤销' : '生成链接'}
      onCancel={() => setMemberAction(null)} onConfirm={() => {
        setMemberAction(null);
        if (memberAction.kind === 'reset') void issueReset(memberAction.member);
        else void updateInvitation(memberAction.member, memberAction.kind === 'revoke');
      }}>
      {memberAction.kind === 'reset'
        ? `为「${memberAction.member.displayName}」生成一次性链接。旧重设链接会失效。对方用新链接设好密码后，其他设备将退出登录。`
        : memberAction.kind === 'reissue'
          ? `为「${memberAction.member.displayName}」生成新的邀请链接，旧邀请链接将失效。`
          : `撤销「${memberAction.member.displayName}」的待签收邀请，已发出的邀请链接将失效。`}
    </OpsConfirmDialog> : null}
    {showInvite || link ? <GuardedTeamDialog labelledBy="invite-title" onClose={closeInvite}>
      {(close, setDirty, setLocked) => <>
      <header className={styles.modalHeader}>
        <div><h2 id="invite-title">{link ? (link.kind === 'invite' ? '邀请链接已生成' : '重设密码链接已生成') : '邀请成员'}</h2>
          <p>{link ? `尚未发送邮件。复制链接并通过团队渠道交给${link.name}。` : '受邀人用链接设置密码后即可登录，随后可为其分配运营账号。'}</p></div>
        <ActionButton onClick={close} disabled={inviteBusy} aria-label="关闭邀请">关闭</ActionButton>
      </header>
      {link ? <div className={styles.form}>
        <label>{link.kind === 'invite' ? '一次性设密链接' : '一次性重设链接'}<input id="invite-link" readOnly value={linkFor(link).url} onFocus={event => event.currentTarget.select()} /></label>
        {linkFor(link).localOnly ? <p className={styles.warning} role="alert">这是本机地址，同事的电脑打不开。请在团队公网地址登录后重新生成，或请部署者配置公网入口。</p> : null}
        <p>链接有效期为 {validity(link.receipt.expiresInSeconds)}，只能使用一次；再次生成会让这条链接失效。{link.kind === 'invite'
          ? '成员激活后，从名册点「分配账号」。'
          : '对方设好新密码后，其他设备上的登录会全部退出。'}</p>
        {linkNotice ? <p className={styles.error} role="status">{linkNotice}</p> : null}
        <footer className={styles.formActions}><span role="status">{copyNotice}</span><ActionButton variant="primary" onClick={() => void copyInvitation(linkFor(link).url)}>复制链接</ActionButton></footer>
      </div> : <InviteForm busy={inviteBusy} onDirty={setDirty} onBusy={busy => { setLocked(busy); setInviteBusy(busy); }} groups={groups.data ?? []} onCreated={(created, name, groupNotice) => {
        setDirty(false); setLinkNotice(groupNotice); setLink({ kind: 'invite', name, receipt: created }); void refresh();
      }} />}
      </>}
    </GuardedTeamDialog> : null}
    {editing ? <GuardedTeamDialog key={editing.member.memberRef} labelledBy="access-title" onClose={() => { setEditing(null); void refresh(); }}>
      {(close, setDirty) => <>
      <header className={styles.modalHeader}>
        <div><h2 id="access-title">角色与分组 · {editing.member.displayName}</h2><p>调整立即生效：对方下一次操作时就按新角色和分组核对权限。</p></div>
        <ActionButton onClick={close} aria-label="关闭角色与分组">关闭</ActionButton>
      </header>
      {groups.isError ? <p className={styles.notice} role="alert">分组列表暂不可读取，暂时只能调整角色。</p> : null}
      {groups.isPending ? <p className={styles.notice} role="status">正在读取分组…</p> : <MemberAccessDialogBody key={editing.member.memberRef} member={editing.member} groups={groups.data ?? []}
        groupsAvailable={!groups.isError} isSelf={editing.member.memberRef === actor} pending={pendingAccess.get(editing.member.memberRef)}
        onDirty={setDirty} onSave={request => saveAccess(editing, request)} />}
      </>}
    </GuardedTeamDialog> : null}
    {creatingGroup ? <GuardedTeamDialog labelledBy="group-title" onClose={() => setCreatingGroup(false)}>
      {(close, setDirty, setLocked) => <>
      <header className={styles.modalHeader}>
        <div><h2 id="group-title">新建分组</h2><p>{groups.data?.length ? `已有分组：${groups.data.map(group => `${group.displayName}（${group.memberCount} 人${group.leadNames.length ? `，组长 ${group.leadNames.join('、')}` : '，暂无组长'}）`).join('；')}` : '还没有分组。组长只能看到自己所在分组成员的数据。'}</p></div>
        <ActionButton onClick={close} aria-label="关闭新建分组">关闭</ActionButton>
      </header>
      <GroupCreateForm onDirty={setDirty} onLocked={setLocked} onCreated={group => { setCreatingGroup(false); setInviteNotice(`已创建分组「${group.displayName}」。`); void refresh(); }} />
      </>}
    </GuardedTeamDialog> : null}
    {deactivating || resume ? <GuardedTeamDialog key={deactivating?.memberRef ?? resume?.memberRef} labelledBy="deactivate-title"
      restoreFocus={() => document.getElementById('team-settings-title')} onClose={() => {
      setDeactivating(null);
      if (actor) setResumeOverride({ actor, stop: null });
    }}>
      {(close, setDirty) => <>
      <header className={styles.modalHeader}>
        <div><h2 id="deactivate-title">{deactivating ? `办理离职 · ${deactivating.displayName}` : '继续办理离职'}</h2></div>
        <ActionButton onClick={close} aria-label="关闭离职">关闭</ActionButton>
      </header>
      <OffboardingPanel key={deactivating?.memberRef ?? resume?.memberRef} actor={actor}
        member={deactivating ?? members.find(item => item.memberRef === resume?.memberRef) ?? null}
        members={members} resume={deactivating ? null : resume} onDirty={setDirty} onDone={() => void refresh()} />
      </>}
    </GuardedTeamDialog> : null}
    {viewingReceipt ? <ModalDialog labelledBy="stop-receipt-title" className={styles.modal} onClose={() => setViewingReceipt(null)}>
      <header className={styles.modalHeader}><h2 id="stop-receipt-title">离职回执</h2><ActionButton onClick={() => setViewingReceipt(null)} data-initial-focus>关闭回执</ActionButton></header>
      {pastReceipt.data ? <StopReceipt receipt={pastReceipt.data} members={members} /> : null}
      {pastReceipt.isPending ? <p className={styles.empty} role="status">正在读取停用回执…</p> : null}
      {pastReceipt.isError ? <p className={styles.empty} role="alert">停用回执暂不可读取。</p> : null}
    </ModalDialog> : null}
  </OpsFrame>;
}
