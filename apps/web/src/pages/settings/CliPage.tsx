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
  const granted = grants.data?.items.some(i => i.memberRef === member && i.domainRef === domain);
  return <section>
    <h2>命令行研究授权</h2>
    <p>按领域授权后，成员可以查询作品和评论、登记观察目标、采集单篇并发起基础研究。现有和新增研究员也可在该领域按关键词批量采集，每词最多 200 篇。研究员也可以对已入库作品批量发起基础研究。采集可能触发既有自动研究并产生费用。撤权后无法继续查询，已提交任务不会自动取消。</p>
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

function Install() {
  const [label, setLabel] = useState('复制安装或更新命令');
  async function copy() {
    try { await navigator.clipboard.writeText(command); setLabel('已复制'); }
    catch { setLabel('请选中命令复制'); }
  }
  return <section>
    <h2>安装或更新命令行工具</h2>
    <p>适用于搭载苹果芯片的电脑。首次安装和升级都在终端执行下方命令，无需卸载旧版。安装器会更新八个助手技能，并检查表格导出环境。</p>
    <pre>{command}</pre>
    <ActionButton variant="primary" onClick={() => void copy()}>{label}</ActionButton>
    <h3>更新后，新开终端和助手对话</h3>
    <p>运行 <code>lgi --version</code> 确认版本为 <code>0.6.0</code>。如浏览器提示登录，请本人核对配对码。用过试用版的同事也请改用 <code>lgi</code>。</p>
    <p>运行 <code>lgi whoami</code> 查看身份和研究范围。运行 <code>lgi domains list</code> 查看可用领域，用 <code>lgi use 领域名</code> 设为默认。</p>
    <p>批次脚本需要 3.10 或以上版本的 <code>Python</code>。如提示表格支持未就绪，请按终端说明补齐依赖后重新执行安装命令。</p>
    <h3>跨篇洞察</h3>
    <p>可以说「用上次的研究计划，找出至少两篇共同支持的需求，列出内容机会，推荐三个选题并附原文证据」。助手会把单篇线索和反例单独列出，证据不足时少推荐。只读取已有研究，不启动新采集或 L1，也不自动写入选题池。</p>
    <h3>批量基础研究</h3>
    <p>可以说「把上次那批笔记按收藏取前 10 篇，先看能复用几篇」。确认后再说「最多新做 6 篇 L1，完成后导出研究卡和证据」。新研究可能产生模型费用。请保留研究计划文件，方便接续和重导。</p>
    <p>可以直接说「查本周选题」或「用已有笔记做一份去重表格」。研究员可以说「在考研自习领域，按自习室和冲刺各采 20 篇，按收藏排序，去重导出 Excel」。可查询本人批次并导出可用互动数据。历史建档、巡检和完整证据库检索仍需管理员权限。</p>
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

export function TeamCliPanel() {
  const session = useQuery({ queryKey: ['cli-profile'], queryFn: identity, retry: false });
  return <div className={styles.panel} role="region" aria-label="命令行工具与研究授权" tabIndex={0}>
    {session.isPending ? <p>正在核对身份…</p> : session.isError ? <p role="alert">无法核对当前身份，请刷新页面。</p>
      : session.data.role === 'admin' ? <Grants domains={session.data.domains} /> : <p>仅管理员可管理研究授权。</p>}
    <div>
      <Install />
      <a href="/cli" target="_blank" rel="noreferrer">打开同事安装页</a>
    </div>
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
  return <main className={styles.page}>
    <div className={styles.content}>
    <header>灵感智能  / 命令行工具  0.6.0</header>
    <h1>{challenge ? '授权这台电脑' : '团队命令行工具'}</h1>
    {!challenge && person?.role === 'admin' && <a href="/settings/team#cli">前往团队与权限管理命令行研究授权</a>}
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
      {challenge ? (/^[a-f0-9]{64}$/.test(challenge) ? <Approval key={challenge} challenge={challenge} /> : <p>授权链接不完整，请重新运行登录命令。</p>) : null}
    </>}
    </div>
  </main>;
}
