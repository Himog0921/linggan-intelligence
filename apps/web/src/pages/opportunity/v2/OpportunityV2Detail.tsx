import { useId, useRef, useState, type KeyboardEvent } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { ActionButton } from '../../../shared/ActionButton';
import { opportunityV2ErrorMessage, readV2Detail, readV2ErrorCode } from './api';
import { OpportunityBadge, PickStatusBadge } from './OpportunityCards';
import { DetailDecision, DetailMethod } from './OpportunityDetailDecision';
import { CommentsPanel, WorksPanel } from './OpportunityDetailEvidence';
import { ExistingPanel, HistoryPanel } from './OpportunityDetailHistory';
import { opportunityV2Link } from './routes';
import type { CommentScope, CommentSort, OpportunityDetail } from './types';
import { opportunityKinds, readout } from './why';
import styles from './OpportunityV2Detail.module.css';

const tabs = [
  { id: 'comments', label: '评论' }, { id: 'works', label: '涉及作品' },
  { id: 'existing', label: '已有内容' }, { id: 'history', label: '历史' },
] as const;
type Tab = typeof tabs[number]['id'];

const cutoff = new Intl.DateTimeFormat('zh-CN', {
  timeZone: 'Asia/Shanghai', year: 'numeric', month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit',
});

export function OpportunityV2DetailRoute({ domain, problem, week }: { domain: string; problem: string; week: string }) {
  const [unavailable, setUnavailable] = useState(false);
  const query = useQuery({
    queryKey: ['opportunity', 'v2', 'detail', domain, problem, week],
    queryFn: ({ signal }) => readV2Detail(domain, problem, week, signal),
    refetchOnWindowFocus: true, retry: false, gcTime: 0,
  });
  return <section className={styles.page}>
    <Link className={styles.back} to={opportunityV2Link(domain, week)}>返回机会首页</Link>
    {unavailable || readV2ErrorCode(query.error) === 'problem_not_found'
      ? <p role="alert">这个问题的详情已不可查看。问题可能已降为候选，或来源已撤回。</p>
      : query.isError ? <div role="alert"><p>{opportunityV2ErrorMessage(query.error)}</p>
        <ActionButton onClick={() => void query.refetch()}>重试</ActionButton></div>
      : query.isPending ? <p role="status">正在读取机会详情…</p>
      : <Detail key={query.data.problemRef} data={query.data} domain={domain} onUnavailable={() => setUnavailable(true)} />}
  </section>;
}

function Detail({ data, domain, onUnavailable }: { data: OpportunityDetail; domain: string; onUnavailable: () => void }) {
  const id = useId();
  const [tab, setTab] = useState<Tab>('comments');
  const [scope, setScope] = useState<CommentScope>('all');
  const [sort, setSort] = useState<CommentSort>('likes');
  const buttons = useRef<Partial<Record<Tab, HTMLButtonElement | null>>>({});
  const { readouts, rules, pick, why, problemRef } = data;
  const recentLabel = `近 ${rules.recentWindowDays} 天新增`;
  const timestamp = Date.parse(data.data.asOf);
  const asOf = Number.isFinite(timestamp) ? cutoff.format(timestamp) : '—';

  function activate(next: Tab, filters?: CommentScope) {
    if (filters !== undefined) setScope(filters);
    setTab(next);
    buttons.current[next]?.focus();
  }

  function onTabKeyDown(event: KeyboardEvent<HTMLElement>) {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    const index = tabs.findIndex(entry => entry.id === tab);
    const next = event.key === 'Home' ? tabs[0] : event.key === 'End' ? tabs.at(-1)
      : tabs[(index + (event.key === 'ArrowRight' ? 1 : -1) + tabs.length) % tabs.length];
    if (next) activate(next.id);
  }

  const metrics: Array<{ label: string; value: string; tab: Tab; scope?: CommentScope }> = [
    { label: '累计提及人数', value: readout(readouts.total), tab: 'comments', scope: 'all' },
    { label: recentLabel, value: readouts.recentNew === null ? '—' : `+${readout(readouts.recentNew)}`, tab: 'comments', scope: 'recent' },
    { label: '涉及作品', value: readout(readouts.works), tab: 'works' },
    { label: '外部回答', value: readout(readouts.externalAnswers), tab: 'existing' },
  ];

  return <>
    <header className={styles.head}>
      <h1>{data.problem}</h1>
      <div className={styles.row}>
        {data.kind === null ? null : <OpportunityBadge>{opportunityKinds[data.kind]}</OpportunityBadge>}
        {pick?.backfill ? <OpportunityBadge tone="warning">递补</OpportunityBadge> : null}
        {pick ? <PickStatusBadge status={pick.status} /> : why.rank.inQueue ? <OpportunityBadge tone="unknown">候补</OpportunityBadge> : null}
        {data.sampleSmall === true ? <OpportunityBadge tone="warning">样本少</OpportunityBadge> : null}
        <span className={styles.muted}>数据截至 {asOf}</span>
      </div>
    </header>
    <div className={styles.detail}>
      <div className={styles.mainCol}>
        <div className={styles.readouts} role="group" aria-label="关键读数">
          {metrics.map(item => <button key={item.label} type="button" aria-controls={`${id}-panel-${item.tab}`}
            onClick={() => activate(item.tab, item.scope)}>
            <strong>{item.value}</strong><span>{item.label}</span><em aria-hidden="true">查看</em>
          </button>)}
        </div>
        <div role="tablist" aria-label="机会详情分区" className={styles.tabs} onKeyDown={onTabKeyDown}>
          {tabs.map(item => <button key={item.id} type="button" role="tab" id={`${id}-tab-${item.id}`}
            aria-selected={item.id === tab} aria-controls={`${id}-panel-${item.id}`} tabIndex={item.id === tab ? 0 : -1}
            ref={button => { buttons.current[item.id] = button; }} onClick={() => activate(item.id)}>{item.label}</button>)}
        </div>
        {tabs.map(item => <section key={item.id} id={`${id}-panel-${item.id}`} role="tabpanel"
          aria-labelledby={`${id}-tab-${item.id}`} hidden={item.id !== tab} className={styles.panel} tabIndex={0}>
          {item.id !== tab ? null
            : item.id === 'comments' ? <CommentsPanel domain={domain} problem={problemRef} scope={scope} sort={sort}
              onScope={setScope} onSort={setSort} recentDays={rules.recentWindowDays} readouts={readouts} onUnavailable={onUnavailable} />
            : item.id === 'works' ? <WorksPanel domain={domain} problem={problemRef} total={readouts.works} onUnavailable={onUnavailable} />
            : item.id === 'existing' ? <ExistingPanel existing={data.existing} />
            : <HistoryPanel history={data.history} />}
        </section>)}
      </div>
      <DetailDecision data={data} domain={domain} />
    </div>
    <DetailMethod rules={rules} asOf={asOf} />
  </>;
}
