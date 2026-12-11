import { useEffect, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useNavigate } from 'react-router';
import { ActionButton } from '../../../shared/ActionButton';
import { EmptyState } from '../../../shared/EmptyState';
import { InlineNotice } from '../../../shared/InlineNotice';
import { SelectField } from '../../../shared/SelectField';
import cards from '../OpportunityHome.module.css';
import { opportunityV2ErrorMessage, readV2Week } from './api';
import { OpportunityBadge, OpportunityCards, OpportunityPastWeek, OpportunityQueue } from './OpportunityCards';
import { OpportunityCommands } from './OpportunityCommands';
import { useOpportunityCommands } from './commandContext';
import { OpportunityPerformance } from './OpportunityPerformance';
import { opportunityV2Link } from './routes';
import { TopicPoolAdminPanel, type AdminPanelMode } from './TopicPoolAdminPanel';
import type { FallbackSourceKind, OpportunityKind, TopicPoolPolicy, TopicSourceKind, WeekPage } from './types';
import { cardSourceKind, opportunityKinds, readout, sourceKindLabels, sourceKindShortLabels } from './why';
import styles from './OpportunityV2.module.css';

type KindFilter = 'all' | OpportunityKind;
type SourceFilter = 'all' | TopicSourceKind;
const sourceOrder: TopicSourceKind[] = ['own_hit', 'external_hit', 'comment_problem', 'manual_seed'];
const fallbackBuckets: FallbackSourceKind[] = ['own_hit', 'external_hit', 'comment_problem'];
const defaultPolicy: TopicPoolPolicy = {
  version: 0,
  weeklyQuota: 20,
  ownHitPct: 50,
  externalHitPct: 30,
  commentProblemPct: 20,
  ownHitMinViews: 5000,
  externalHitMinLikes: 200,
  cooldownWeeks: 4,
  fallbackOrder: ['external_hit', 'comment_problem', 'own_hit'],
};
const kindOptions = [
  { value: 'all' as const, label: '全部机会类型' },
  ...Object.entries(opportunityKinds).map(([value, label]) => ({ value: value as OpportunityKind, label })),
];
const date = new Intl.DateTimeFormat('zh-CN', { timeZone: 'Asia/Shanghai', month: 'long', day: 'numeric' });
const dateTime = new Intl.DateTimeFormat('zh-CN', { timeZone: 'Asia/Shanghai', month: 'long', day: 'numeric', weekday: 'short', hour: '2-digit', minute: '2-digit' });

function safeDate(value: string | null, formatter: Intl.DateTimeFormat): string {
  if (value === null) return '—';
  const time = Date.parse(value);
  return Number.isFinite(time) ? formatter.format(time) : '—';
}

const cutoff = new Intl.DateTimeFormat('zh-CN', { timeZone: 'Asia/Shanghai', month: 'long', day: 'numeric', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' });

/** 首页与详情统一写成“数据截至 12月9日 09:00”。 */
function dataCutoff(asOf: string | null): string {
  return `数据截至 ${safeDate(asOf, cutoff)}`;
}

function useNow() {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 60_000);
    return () => window.clearInterval(timer);
  }, []);
  return now;
}

/** 一件事一句话；原因留在卡片上。人工事件直接写运营名字，系统事件标“自动处理”。 */
function eventSentence(event: WeekPage['handled'][number]): string {
  const rank = event.rank === null ? '' : `第 ${readout(event.rank)} 名`;
  const backfill = event.backfillProblem === null ? '' : `，由「${event.backfillProblem}」递补`;
  switch (event.kind) {
    case 'marked_wrong': return `标记${rank}「${event.problem}」选错${backfill}`;
    case 'recorded_wrong': return `将${rank}「${event.problem}」记为选错`;
    case 'guardrail_blocked': return `${rank}「${event.problem}」被内容护栏拦下${backfill}`;
    case 'backfilled': return `${rank}「${event.problem}」已递补`;
    case 'undone': return `撤销了${rank}「${event.problem}」的纠正`;
  }
}

function Handled({ events }: { events: WeekPage['handled'] }) {
  const commands = useOpportunityCommands();
  if (!events.length) return null;
  const describedBackfills = new Set(events.flatMap(event =>
    event.kind === 'marked_wrong' && event.backfillProblem !== null && event.backfillDecisionRef
      ? [event.backfillDecisionRef] : [],
  ));
  const displayedEvents = events.filter(event => event.kind !== 'backfilled' || !describedBackfills.has(event.decisionRef));
  return <ul className={styles.events} aria-label="本周变动">
    {displayedEvents.map(event => <li key={event.decisionRef}>
      {event.actor.type === 'human' ? <b className={styles.actor}>{event.actor.displayName}</b>
        : <OpportunityBadge tone="unknown">自动处理</OpportunityBadge>}
      {' '}{eventSentence(event)}
      {event.undoable && event.problem !== '来源已撤回' && commands ? <> <ActionButton size="compact" variant="quiet" disabled={commands.blocked}
        onClick={() => commands.run({ type: 'undo', decisionRef: event.decisionRef })}>撤销</ActionButton></> : null}
    </li>)}
  </ul>;
}

function WeekResult({ page, visible }: { page: WeekPage; visible: number | null }) {
  const stats = page.weekStats;
  if (!page.week.isCurrent) {
    const historical = page.performance.weeks.find(item => item.week === page.week.week);
    return <p className={styles.result}>
      <span>入选 <b>{readout(historical?.picked ?? stats.validPicks)}</b></span>
      <span>已发布 <b>{readout(stats.published)}</b></span>
      <span>命中 <b>{readout(historical?.hit ?? null)}</b></span>
    </p>;
  }
  return <p className={styles.result} aria-live="polite">
    <span>有效入选 <b>{readout(stats.validPicks)} / {readout(stats.quota)}</b></span>
    <span>已领取 <b>{readout(stats.claimed)}</b></span>
    <span>已发布 <b>{readout(stats.published)}</b></span>
    <span>递补 <b>{readout(stats.backfills)}</b></span>
    {stats.shortfall > 0 ? <span>少于配额 <b>{readout(stats.shortfall)}</b></span> : null}
    {visible === null ? null : <span>当前显示 <b>{readout(visible)}</b> 个</span>}
  </p>;
}

function WeekContent({ page, domain, week, hideAdminLinks }: { page: WeekPage; domain: string; week: string; hideAdminLinks: boolean }) {
  const navigate = useNavigate();
  const [kind, setKind] = useState<KindFilter>('all');
  const [sourceFilter, setSourceFilter] = useState<SourceFilter>('all');
  const [adminPanel, setAdminPanel] = useState<AdminPanelMode>('none');
  const now = useNow();
  const planning = page.week.isCurrent && page.week.pickedAt === null;
  const overdue = planning && now >= Date.parse(`${page.week.week}T12:00:00+08:00`);
  const commands = useOpportunityCommands();
  const replacement = commands?.replacement;
  const notice = commands?.notice ?? null;
  const bySource = page.weekStats.bySource;
  const sourceCounts: Record<TopicSourceKind, number> = bySource
    ? {
        own_hit: bySource.ownHit,
        external_hit: bySource.externalHit,
        comment_problem: bySource.commentProblem,
        manual_seed: bySource.manualSeed,
      }
    : {
        own_hit: page.picks.filter(card => cardSourceKind(card) === 'own_hit').length,
        external_hit: page.picks.filter(card => cardSourceKind(card) === 'external_hit').length,
        comment_problem: page.picks.filter(card => cardSourceKind(card) === 'comment_problem').length,
        manual_seed: page.picks.filter(card => cardSourceKind(card) === 'manual_seed').length,
      };
  const bySourceFiltered = sourceFilter === 'all' ? page.picks : page.picks.filter(card => cardSourceKind(card) === sourceFilter);
  const effectiveKind: KindFilter = sourceFilter === 'all' || sourceFilter === 'comment_problem' ? kind : 'all';
  const filtered = effectiveKind === 'all' ? bySourceFiltered : bySourceFiltered.filter(card => card.kind === effectiveKind);
  const isFiltered = sourceFilter !== 'all' || effectiveKind !== 'all';
  const shortfallFor = (bucket: FallbackSourceKind): number => {
    const shortfalls = page.bucketSummary?.shortfalls;
    if (!shortfalls) return 0;
    if (bucket === 'own_hit') return shortfalls.ownHit;
    if (bucket === 'external_hit') return shortfalls.externalHit;
    return shortfalls.commentProblem;
  };
  const bucketShortfallParts = page.bucketSummary
    ? fallbackBuckets
        .filter(bucket => shortfallFor(bucket) > 0)
        .map(bucket => `${sourceKindShortLabels[bucket]}缺 ${readout(shortfallFor(bucket))} 条`)
    : [];
  const weekOptions = [{ value: 'current', label: page.week.isCurrent ? `本周 · ${page.week.weekLabel}` : '本周' },
    ...page.availableWeeks.filter(item => !page.week.isCurrent || item.week !== page.week.week)
      .map(item => ({ value: item.week, label: item.weekLabel }))];
  if (!page.week.isCurrent && !weekOptions.some(option => option.value === week)) weekOptions.push({ value: week, label: page.week.weekLabel });
  const { range } = page.week;
  const notices = [
    page.autoProtection.state === 'triggered' ? <InlineNotice key="protection" tone="error">自动保护已触发：{page.autoProtection.detail}。</InlineNotice> : null,
    page.data.state === 'refreshing' && !planning ? <InlineNotice key="refreshing">部分机会的数据正在更新，数字可能稍后变化。</InlineNotice> : null,
    page.data.state === 'unavailable' && page.week.isCurrent && !planning ? <InlineNotice key="unavailable" tone="warning">本周快照暂不可用。</InlineNotice> : null,
    bucketShortfallParts.length > 0 && page.week.isCurrent && !planning
      ? <InlineNotice key="shortfall" tone="warning">本周期桶配额存在缺口（{bucketShortfallParts.join('、')}），系统已按回退顺序尝试递补并保留缺口记录。</InlineNotice>
      : null,
  ].filter(Boolean);
  const nextPick = safeDate(page.week.nextPickAt, dateTime);
  const emptyReason = page.queue.length === 0 && page.ineligibleTotal === 0 ? '没有可选的问题。'
    : `候补 ${readout(page.queue.length)} 个，不符合资格 ${readout(page.ineligibleTotal)} 个，原因见下方列表。`;
  return <>
    <OpportunityPerformance page={page} header={<div>
      <h1 className="v7-sr-only">机会首页</h1>
      <p className={styles.headMeta}>
        <span>{page.week.weekLabel} · {safeDate(range.start, date)}—{safeDate(range.end, date)}</span>
        <span>{dataCutoff(page.data.asOf)}</span>
        {page.week.isCurrent ? <span>下次选题 {nextPick}</span> : null}
      </p>
    </div>} />
    {notices.length ? <div className={styles.notices}>{notices}</div> : null}
    <Handled events={page.handled} />
    <div className={styles.toolbar} role="group" aria-label="机会筛选">
      <div className={styles.toolbarRow}>
        <div className={styles.field}>
          <SelectField label="周次" value={page.week.isCurrent ? 'current' : week} options={weekOptions} compact
            onChange={value => { setKind('all'); setSourceFilter('all'); void navigate(opportunityV2Link(domain, value)); }} />
        </div>
        {page.week.isCurrent && !planning && (sourceFilter === 'all' || sourceFilter === 'comment_problem')
          ? <div className={styles.field}><SelectField<KindFilter> label="机会类型" value={kind} options={kindOptions} onChange={setKind} compact /></div>
          : null}
        {!planning ? <WeekResult page={page} visible={page.week.isCurrent && isFiltered ? filtered.length : null} /> : null}
        {!hideAdminLinks ? <div className={styles.adminActions}>
          <ActionButton size="compact" variant={adminPanel === 'manual_seed' ? 'ink' : 'outline'}
            onClick={() => setAdminPanel(current => current === 'manual_seed' ? 'none' : 'manual_seed')}>人工加塞</ActionButton>
          <ActionButton size="compact" variant={adminPanel === 'policy' ? 'ink' : 'outline'}
            onClick={() => setAdminPanel(current => current === 'policy' ? 'none' : 'policy')}>配额策略</ActionButton>
        </div> : null}
      </div>
      {page.week.isCurrent && !planning ? <div className={styles.sourceTabs} role="group" aria-label="来源筛选">
        <button type="button" className={styles.sourceTab} aria-pressed={sourceFilter === 'all'}
          onClick={() => setSourceFilter('all')}>全部 <span>{readout(page.picks.length)}</span></button>
        {sourceOrder.map(source => <button key={source} type="button" className={styles.sourceTab}
          aria-pressed={sourceFilter === source} onClick={() => setSourceFilter(source)}>
          {sourceKindLabels[source]} <span>{readout(sourceCounts[source])}</span>
        </button>)}
      </div> : null}
      {notice}
    </div>
    {!hideAdminLinks && adminPanel !== 'none'
      ? <TopicPoolAdminPanel mode={adminPanel} domain={domain} currentWeek={page.week.isCurrent ? page.week.week : ''}
          policy={page.policy ?? defaultPolicy} onClose={() => setAdminPanel('none')} />
      : null}
    {planning ? <div className={overdue ? styles.overdue : undefined} role={overdue ? 'alert' : 'status'}>
      <EmptyState title={overdue ? '本周名单还没生成' : '本周名单生成中'}>
        {overdue ? '已过上海时间周一中午，系统尚未生成本周名单。' : `名单生成后会出现在这里。下次选题 ${nextPick}。`}
      </EmptyState>
    </div> : null}
    {!planning && page.week.isCurrent ? <>
      {filtered.length || (!isFiltered && replacement) ? <OpportunityCards page={page} picks={filtered} week={week} showReplacement={!isFiltered} />
        : !isFiltered ? <EmptyState title="本周没有机会入选">{emptyReason}下次选题 {nextPick}。</EmptyState>
          : <EmptyState title="本周没有符合筛选条件的入选">可以切换回全部来源或全部机会类型。</EmptyState>}
      <OpportunityQueue page={page} week={week} />
    </> : null}
    {!page.week.isCurrent ? (page.picks.length ? <OpportunityPastWeek page={page} week={week} /> : <EmptyState title="该周没有入选记录" />) : null}
    <p className={styles.limitation}>每周一自动选题，选错可以纠正，名额自动递补。提及人数反映讨论热度，判断问题对用户的重要性还要结合其他证据。评论只代表愿意留言的人，每篇作品只采集平台排序靠前的部分评论。</p>
  </>;
}

export function OpportunityV2Home({ domain, week, hideAdminLinks = false }: {
  domain: string; week: string; hideAdminLinks?: boolean;
}) {
  const query = useQuery({
    queryKey: ['opportunity', 'v2', 'week', domain, week],
    queryFn: ({ signal }) => readV2Week(domain, week, signal),
    retry: false,
    refetchOnWindowFocus: week === 'current',
    refetchInterval: current => {
      const page = current.state.data;
      if (week !== 'current' || !page) return false;
      if (page.data.state === 'refreshing') return 60_000;
      const nextWeek = Date.parse(page.week.nextPickAt);
      return Number.isFinite(nextWeek) ? Math.max(60_000, nextWeek - Date.now()) : false;
    },
  });
  const page = query.data;
  const content = query.isError ? <div className={styles.failure}>
    <h1 className="v7-sr-only">机会首页</h1>
    <div role="alert"><p>{opportunityV2ErrorMessage(query.error)}</p>
      <ActionButton onClick={() => void query.refetch()}>重试</ActionButton></div>
  </div>
    : page ? <WeekContent page={page} domain={domain} week={week} hideAdminLinks={hideAdminLinks} />
      : <p role="status">正在读取机会名单…</p>;
  return <div className={`${cards.page} ${styles.homePage}`}>
    {page ? <OpportunityCommands key={page.week.week} domain={domain} week={page.week.week} surface={page} readFailed={query.isError} hideAdminLinks={hideAdminLinks}>
      {content}
    </OpportunityCommands> : content}
  </div>;
}
