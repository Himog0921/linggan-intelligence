import { useEffect, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { ApiError } from '../../shared/api';
import { approveCli, changeGrant, identity, roster, type Domain } from './cliApi';
import { ActionButton } from '../../shared/ActionButton';
import styles from './CliPage.module.css';

const command = 'curl -fsS https://intelligence.lingganboom.fun/cli/install.sh | /bin/sh';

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
  return <section>
    <h2>按领域管理研究权限</h2>
    <p>可查作品和评论、登记观察目标、采集单篇作品并发起基础研究。研究可能产生模型费用。不会授予巡检、模型配置或团队管理权限。</p>
    {grants.isError ? <p role="alert">授权名单读取失败，请刷新页面。</p> : !grants.data ? <p>正在读取名单…</p> : <>
      <div className={styles.controls}>
        <select aria-label="团队成员" value={member} onChange={e => selectMember(e.target.value)}>
          <option value="">选择成员</option>
          {grants.data.members.map(m => <option value={m.ref} key={m.ref}>{m.name} · {m.email}</option>)}
        </select>
        <select aria-label="研究领域" value={domain} onChange={e => selectDomain(e.target.value)}>
          <option value="">选择领域</option>
          {domains.map(d => <option value={d.domainRef} key={d.domainRef}>{d.name}</option>)}
        </select>
        <ActionButton variant="primary" disabled={!domain || !member || pending || grants.data.items.some(i => i.memberRef === member && i.domainRef === domain)} onClick={() => void update(member, domain, true)}>授予研究权限</ActionButton>
      </div>
      {grants.data.items.length === 0 && <p>尚未单独授权成员。</p>}
      {grants.data.items.map(i => <div className={styles.row} key={i.memberRef + i.domainRef}>
        <span>{i.member} · {i.domain}</span>
        <ActionButton disabled={pending} onClick={() => void update(i.memberRef, i.domainRef, false)}>撤销授权</ActionButton>
      </div>)}
    </>}
    <p role="status">{notice}</p>
    <a href="/settings/team">返回团队与权限</a>
  </section>;
}

function Install() {
  const [label, setLabel] = useState('复制安装命令');
  async function copy() {
    try { await navigator.clipboard.writeText(command); setLabel('已复制'); }
    catch { setLabel('请选中命令复制'); }
  }
  return <section>
    <h2>在苹果芯片的电脑上安装</h2>
    <p>在终端粘贴并执行下方命令。安装器会核对程序，配置命令路径，安装智能助手技能，并打开浏览器供你确认登录。</p>
    <pre>{command}</pre>
    <ActionButton variant="primary" onClick={() => void copy()}>{label}</ActionButton>
    <h2>登录后，新开一个终端窗口</h2>
    <p>运行 <code>lgi whoami</code> 查看身份和研究范围。运行 <code>lgi domains list</code> 查看可用领域，用 <code>lgi use 领域名</code> 设为默认。</p>
    <p>重启智能助手后，可以直接说「查看本周选题，解释第一条为什么入选」。研究员也可复制一篇分享文案，运行 <code>lgi research --clipboard</code> 预览，确认后再提交。</p>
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
  return <main className={styles.page}>
    <header>灵感智能  / 命令行工具  0.3.0</header>
    <h1>{challenge ? '授权这台电脑' : '团队命令行工具'}</h1>
    {!challenge && <Install />}
    {session.isPending ? <p>正在核对身份…</p> : anonymous ? <section>
      <h2>用本人的团队账号登录</h2>
      <p>在新窗口中登录后，返回这里继续。</p>
      <div className={styles.controls}><a href="/login" target="_blank" rel="noreferrer">打开登录页</a>
        <ActionButton onClick={() => void session.refetch()}>我已登录，继续</ActionButton></div>
    </section> : !person || session.isError ? <p role="alert">无法核对当前身份，请刷新页面。</p> : <>
      <section>
        <h2>{person.displayName} · {person.role === 'admin' ? '管理员' : person.domains.length ? '研究员' : '团队成员'}</h2>
        <p>{person.role === 'admin' ? '拥有管理员权限，包含团队管理和模型配置。' : person.domains.length ? '可研究的领域包括 ' + person.domains.map(d => d.name).join('、') : '可查询周选题与发布记录。如需采集和研究，请联系管理员授权。'}</p>
      </section>
      {challenge ? (/^[a-f0-9]{64}$/.test(challenge) ? <Approval key={challenge} challenge={challenge} /> : <p>授权链接不完整，请重新运行登录命令。</p>) : person.role === 'admin' && <Grants domains={person.domains} />}
    </>}
  </main>;
}
