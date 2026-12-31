import { useState } from 'react';
import { useMutation } from '@tanstack/react-query';
import { Link, useLocation, useNavigate } from 'react-router';
import { formatCountBoundary } from '../../shared/formatting';
import { writingUrl, type Summary } from './api';
import { useHandoffs } from './handoffHistory';
import { writingError } from './presentation';
import { createEdition, remember } from './editions/editions';
import { initDeck, readDeck } from './editions/graphics';
import { useHubNavigation, useHubPlans, useHubPreview, type Scope } from './hubData';
import { HubDialog, HubTime } from './HubShared';
import { HomeTopics } from './HubTopics';
import { StartPlanAction } from './StartPlanAction';
import { StudioIcon } from './StudioIcon';
import s from './WritingHub.module.css';
import home from './HubDrafts.module.css';

const recent = 3;
const views = ['所有稿件','写作中','已交付'] as const;
export function HubDrafts({ scope }: { scope: Scope }) {
  const plans = useHubPlans(scope);
  const go = useHubNavigation(scope.domain);
  const { receipts, unavailable, pending } = useHandoffs(scope.memberRef,scope.domain);
  const [filter,select] = useState<number>(0);
  const [limit,expand] = useState(recent);
  const rows = plans.data?.pages.flatMap(page => page.items) ?? [];
  const visible = rows.map(summary => ({
    summary, handed: receipts.some(r => r.plan === summary.plan_ref && r.revision === summary.revision),
  })).filter(row => !filter || row.handed === (filter === 2));
  const expanded = limit > recent;
  const more = visible.length > limit || plans.hasNextPage;
  const older = more && <button className={s.quiet} disabled={plans.isFetchingNextPage}
    onClick={() => { if (visible.length <= limit) void plans.fetchNextPage(); expand(limit + 6); }}>
    更早的稿件 <StudioIcon name="down" size={13} />
  </button>;
  return <div className={home.recent}>
    <div className={s.head + ' ' + home.head}>
      <h1>我的创作 {plans.isSuccess && <sup>{formatCountBoundary(rows.length).exact}{plans.hasNextPage && '+'}</sup>}</h1>
      <div className={s.row}><StartPlanAction domain={scope.domain} />
        <button className={s.primary} onClick={() => go('pool')}>去选题池 <StudioIcon name="arrow" /></button>
      </div>
    </div>
    <div className={s.between}>
      <div className={s.tabs}>{views.map((label,i) => <button key={label} aria-pressed={filter === i}
        className={filter === i ? s.sel : ''} onClick={() => { select(i); expand(recent); }}>{label}</button>)}</div>
      {expanded ? <button className={s.quiet} onClick={() => expand(recent)}>
        收起稿件 <StudioIcon name="up" size={13} />
      </button> : older}
    </div>
    {unavailable && <small>交付状态暂时无法完整核对，先显示本机记录。</small>}
    {(plans.isPending || pending) && <p className={s.hint} role="status">正在读取稿件…</p>}
    {plans.isError && <button className={s.text} onClick={() => void plans.refetch()}>重新读取写案</button>}
    {!pending && visible.slice(0,limit).map(({summary,handed}) =>
      <Draft key={summary.plan_ref} summary={summary} handed={handed} member={scope.memberRef} />)}
    {plans.isSuccess && !pending && !visible.length && <div className={s.empty}>
      {plans.hasNextPage ? '当前已读稿件中没有匹配结果。' : filter ? '还没有这类稿件。' : '这里还没有稿件。选择一个题目，或直接写下第一句话。'}
    </div>}
    {expanded && older}
    <HomeTopics scope={scope} />
  </div>;
}

function Draft({ summary, handed, member }: { summary: Summary; handed: boolean; member: string }) {
  const { state } = useLocation();
  const navigate = useNavigate();
  const [warning,setWarning] = useState('');
  const { domain_ref: domain, plan_ref: id } = summary;
  const { plan, text, pending, count } = useHubPreview(member, summary);
  const duplicate = useMutation({
    mutationFn: async () => {
      if (!plan) throw new Error('plan');
      const copy = await createEdition(plan,'copy',crypto.randomUUID());
      try {
        initDeck(copy,'copy',plan);
        remember(plan,{id:copy.plan_ref,kind:'copy'});
      } catch {
        setWarning(copy.plan_ref);
        return;
      }
      void navigate(writingUrl(domain,copy.plan_ref),{state});
    },
  });
  return <div className={s.docrow + ' ' + home.row}>
    <Link to={writingUrl(domain,id)} state={state} className={s.doc} aria-label={summary.title || '未命名写案'}>
      <span><small className={s.badge + ' ' + (handed ? s.green : s.red)}>{handed ? '已交付' : '写作中'}</small>
        <strong title={summary.title}>{summary.title || '未命名写案'}</strong>
        <small>{text == null ? pending ? '正在读取…' : '打开查看最新正文' : Array.from(text).slice(0,68).join('') || '尚未开始正文'}</small>
      </span>
      <span>
        {plan && count != null && <small>{formatCountBoundary(count).exact} 字 · {formatCountBoundary(1 + readDeck(plan).pages.length).exact} 张图</small>}
        <small><HubTime at={summary.updated_at} /> 保存</small>
      </span>
      <b>继续写 <StudioIcon name="arrow" /></b>
    </Link>
    <button aria-label="另写一篇" className={s.icon} title="另写一篇" disabled={!plan || duplicate.isPending}
      onClick={() => duplicate.mutate()}><StudioIcon name="copy" /></button>
    {duplicate.isError && <small role="alert">{writingError(duplicate.error)}</small>}
    {warning && <HubDialog title="副本已建立" close={() => setWarning('')}>
      <p>副本已保存，但本机图页或同题关联未能保存。</p><Link className={s.primary} to={writingUrl(domain,warning)}>打开副本</Link>
    </HubDialog>}
  </div>;
}
