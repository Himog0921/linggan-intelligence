import { useEffect, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { ApiError } from '../../shared/api';
import { approveCli, changeGrant, identity, roster, type Domain } from './cliApi';
import { ActionButton } from '../../shared/ActionButton';
import styles from './CliPage.module.css';

import handbook from 'virtual:cli-handbook';
import scriptUrl from '../../../cli-guide/ui.js?url&no-inline';

function Guide({ embedded = false }: { embedded?: boolean }) {
  // Keep chapter navigation, printing and command examples isolated from authorization forms.
  const source = handbook.html.replace('__GUIDE_SCRIPT__', scriptUrl);
  return <iframe title="CLI 使用手册" className={styles.guide}
    srcDoc={embedded ? source.replace('<body>', '<body data-embedded>') : source} />;
}

function Grants({ domains }: { domains: Domain[] }) {
  const grants = useQuery({ queryKey: ['cli-grants'], queryFn: roster });
  const [member, selectMember] = useState('');
  const [domain, selectDomain] = useState('');
  const [pending, setPending] = useState(false);
  const [notice, setNotice] = useState('');
  async function update(memberRef: string, domainRef: string, enabled: boolean) {
    setPending(true);
    try {
      await changeGrant(memberRef, domainRef, enabled);
      setNotice(enabled ? '已授予研究权限。' : '已撤销研究权限。');
    } catch { setNotice('未确认变更，请核对最新授权列表。'); }
    finally { await grants.refetch(); setPending(false); }
  }
  const granted = grants.data?.items.some(i => i.memberRef === member && i.domainRef === domain);
  return <section>
    <h2>命令行研究授权</h2>
    <p>按领域授权后，成员可以查询作品和评论、登记观察目标、采集单篇笔记。现有和新增研究员也可在该领域按关键词批量采集，每词最多 200 篇。研究员可以用自己的智能助手研究单篇或多篇已入库作品。研究报告保存在本机，使用助手账号的额度。采集可能触发既有自动研究并产生费用。撤权后无法继续查询，已提交任务不会自动取消，已导出的文件仍留在本机。</p>
    {grants.isError ? <p role="alert">授权名单读取失败，请刷新页面。</p> : !grants.data ? <p>正在读取名单…</p> : <>
      <div className={styles.fields}>
        <label>团队成员
        <select disabled={pending || !grants.data.members.length} value={member} onChange={e => selectMember(e.target.value)}>
          <option value="">选择成员</option>
          {grants.data.members.map(m => <option value={m.ref} key={m.ref}>{m.name} · {m.email}</option>)}
        </select></label>
        <label>研究领域
        <select disabled={pending || !domains.length} value={domain} onChange={e => selectDomain(e.target.value)}>
          <option value="">选择领域</option>
          {domains.map(d => <option value={d.domainRef} key={d.domainRef}>{d.name}</option>)}
        </select></label>
        <ActionButton variant="primary" disabled={!domain || !member || pending || granted} onClick={() => void update(member, domain, true)}>授予研究权限</ActionButton>
      </div>
      {!grants.data.members.length && <p>暂无可选成员，请先在成员管理中邀请同事并让对方完成激活。</p>}
      {!domains.length && <p>暂无可用领域，请先启用研究领域。</p>}
      {granted && <p>该成员已有此领域的研究权限。</p>}
      {notice && <p role="status">{notice}</p>}
      <h3>已授权成员</h3>
      {grants.data.items.length === 0 && <p>尚未单独授权成员。</p>}
      {grants.data.items.map(i => <div className={styles.row} key={i.memberRef + i.domainRef}>
        <span>{i.member} · {i.domain}</span>
        <ActionButton disabled={pending} onClick={() => void update(i.memberRef, i.domainRef, false)}>撤销授权</ActionButton>
      </div>)}
    </>}
  </section>;
}

function Approval({ challenge }: { challenge: string }) {
  const [stage, setStage] = useState<'new'|'busy'|'done'|'failed'|'cancel'>('new');
  async function approve() {
    setStage('busy');
    try {
      await approveCli(challenge);
      setStage('done');
      window.history.replaceState(null, '', '/cli');
    } catch { setStage('failed'); }
  }
  if (stage === 'done') return <p role="status">授权已确认。请回到终端查看登录结果，完成后可关闭本页。</p>;
  if (stage === 'cancel') return <p>未授权。请回到终端按下控制键和 C 键退出。</p>;
  if (stage === 'failed') return <p role="alert">授权未确认，请先查看终端。如未登录，重新发起授权。</p>;
  return <section>
    <h2>核对终端上的配对码</h2>
    <pre className={styles.code}>{challenge.slice(0, 8).toUpperCase()}</pre>
    <p>仅当你刚刚在自己的电脑上发起登录，且两处配对码完全相同时确认。请勿批准他人发来的链接。</p>
    <p>此电脑将获得你当前账号的操作权限，会话有效期为七天。可在终端运行 <code>lgi auth logout</code> 退出。</p>
    <div className={styles.controls}><ActionButton variant="primary" busy={stage === 'busy'} onClick={() => void approve()}>确认授权</ActionButton>
      <ActionButton disabled={stage === 'busy'} onClick={() => setStage('cancel')}>取消</ActionButton></div>
  </section>;
}

export function TeamCliPanel({ grants }: { grants: boolean }) {
  const session = useQuery({ queryKey: ['cli-profile'], queryFn: identity, retry: false, enabled: grants });
  if (!grants) return <Guide embedded />;
  return <div className={styles.panel} role="region" aria-label="命令行研究授权" tabIndex={0}>
    {session.isPending ? <p>正在核对身份…</p> : session.isError ? <p role="alert">无法核对当前身份，请刷新页面。</p>
      : session.data.role === 'admin' ? <Grants domains={session.data.domains} /> : <p>仅管理员可管理研究授权。</p>}
  </div>;
}

export function CliPage() {
  const [challenge, setChallenge] = useState(() => window.location.hash.slice(1));
  useEffect(() => {
    const changed = () => setChallenge(window.location.hash.slice(1));
    window.addEventListener('hashchange', changed);
    return () => window.removeEventListener('hashchange', changed);
  }, []);
  const session = useQuery({ queryKey: ['cli-profile'], queryFn: identity, retry: false });
  const person = session.data;
  const anonymous = session.error instanceof ApiError && session.error.failure.kind === 'http' && session.error.failure.status === 401;
  useEffect(() => {
    if (!challenge && person?.role === 'admin') window.location.replace('/settings/team#cli');
  }, [challenge, person?.role]);
  if (!challenge) {
    return <main className={styles.publicGuide}>
      <Guide />
    </main>;
  }
  return <main className={styles.page}>
    <div className={styles.content}>
    <header>灵感智能 / 命令行工具 {handbook.version}</header>
    <h1>授权这台电脑</h1>
    {session.isPending ? <p>正在核对身份…</p> : anonymous ? <section>
      <h2>用本人的团队账号登录</h2>
      <p>在新窗口中登录后，返回这里继续。</p>
      <div className={styles.controls}><a href="/login" target="_blank" rel="noreferrer">打开登录页</a>
        <ActionButton onClick={() => void session.refetch()}>我已登录，继续</ActionButton></div>
    </section> : !person || session.isError ? <p role="alert">无法核对当前身份，请刷新页面。</p> : <>
      <section>
        <h2>{person.displayName} · {person.role === 'admin' ? '管理员' : person.domains.length ? '研究员' : '团队成员'}</h2>
        <p>{person.role === 'admin' ? '拥有管理员权限，包含团队管理和模型配置。' : person.domains.length ? '可研究的领域包括 ' + person.domains.map(d => d.name).join('、') : '可查询发布记录。如需采集和研究，请联系管理员授权。'}</p>
      </section>
      {challenge ? (/^[a-f0-9]{64}$/.test(challenge) ? <Approval key={challenge} challenge={challenge} /> : <p>授权链接不完整，请重新运行登录命令。</p>) : null}
    </>}
    </div>
  </main>;
}
