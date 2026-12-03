import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { ActionButton } from '../../shared/ActionButton';
import { EmptyState } from '../../shared/EmptyState';
import { LoadingState } from '../../shared/LoadingState';
import { humanMoment } from '../../shared/formatting';
import { readCards, type Card, type Comparison, type DemandGroup, type Tier } from './opportunityApi';
import { FocusAuthors, Metric } from './presentation';
import { comparisonReason, flagLabels, protocolLabel, readableError, supplyLabel, tierLabel } from './labels';
import styles from './OpportunityHome.module.css';

interface Row { card: Card; group: DemandGroup; comparison: Comparison }

const pad = (value: number) => String(value).padStart(2, '0');

function Pagination({ label, canGoBack, canGoNext, onPrevious, onNext }: { label: string; canGoBack: boolean; canGoNext: boolean; onPrevious: () => void; onNext: () => void }) {
  return <nav className={styles.pagination} aria-label={label}>
    <ActionButton variant="outline" disabled={!canGoBack} onClick={onPrevious}>上一页</ActionButton>
    <ActionButton variant="outline" disabled={!canGoNext} onClick={onNext}>下一页</ActionButton>
  </nav>;
}

function evidenceLinks(domain: string) {
  return [
    { label: '查看用户问题', to: `/corpus/comments?${new URLSearchParams({ domain, view: 'problems' })}` },
    { label: '查看作品依据', to: `/corpus/evidence?${new URLSearchParams({ domain })}` },
    { label: '查看创作者', to: `/corpus/creators?${new URLSearchParams({ domain })}` },
  ];
}

/** 证据等级：文字 + 前置符号 + 颜色三通道；候选用空心菱形，成立用实心墨块，显著用信号色块。 */
function TierMark({ tier }: { tier: Tier }) {
  return <span className={styles.tier} data-tier={tier}>{tierLabel(tier)}</span>;
}

/** 周对比状态只复述服务端判定；不可比较项写出原因，不归入上升。 */
function ComparisonMark({ comparison }: { comparison: Comparison }) {
  if (comparison.status === 'incomparable') return <span className={styles.comparison} data-status="incomparable">不可比较：{comparisonReason(comparison.reason)}</span>;
  return <span className={styles.comparison} data-status={comparison.status}>{comparison.status === 'rising' ? '观察到上升' : '本周未观察到上升'}</span>;
}

function OpportunityCard({ row, index, domain }: { row: Row; index: number; domain: string }) {
  const { card, group, comparison } = row;
  const flags = [...new Set([...card.flags, ...group.flags])];
  const detail = `/opportunity?${new URLSearchParams({ domain, problem: card.problem.id })}`;
  const titleId = `opportunity-${card.problem.id}-${group.protocolVersion ?? 'unknown'}`;
  return <li>
    <article className={styles.card} data-status={comparison.status} aria-labelledby={titleId}>
      <div className={styles.cardHead}>
        <span className={styles.identifier}>OP {pad(index + 1)}</span>
        <span className={styles.protocol}>{protocolLabel(group.protocolVersion)}</span>
        <TierMark tier={group.evidenceTier} />
      </div>
      <h3 className={styles.cardTitle} id={titleId}><Link className={styles.cardLink} to={detail}>{card.problem.statement}</Link></h3>
      {flags.length ? <ul className={styles.flags} aria-label="质量标记">{flags.map(flag => <li key={flag}>{flagLabels[flag] ?? flag}</li>)}</ul> : null}
      <dl className={styles.readouts}>
        <div className={styles.primaryReadout}><dt>提及人数</dt><dd><Metric value={group.mentionersTotal} flags={flags} /></dd></div>
        <div><dt>本周提及率</dt><dd><Metric value={comparison.currentRatePer1k} flags={flags} /></dd></div>
        <div><dt>上周提及率</dt><dd><Metric value={comparison.previousRatePer1k} flags={flags} /></dd></div>
      </dl>
      <p className={styles.readoutNote}><ComparisonMark comparison={comparison} /><span>每千条评论 · 按作品发布周</span></p>
      <dl className={styles.facts}>
        <div><dt>供给</dt><dd>{supplyLabel(card.supply.state)}</dd></div>
        <div><dt>受众集中的作者</dt><dd><FocusAuthors groups={card.channel.groups} protocol={group.protocolVersion} /></dd></div>
      </dl>
      <div className={styles.cardFoot} aria-hidden="true"><span>打开机会卡</span><i>↗</i></div>
    </article>
  </li>;
}

function CardSection({ id, index, title, note, rows, offset, domain }: { id: string; index: string; title: string; note: string; rows: Row[]; offset: number; domain: string }) {
  return <section className={styles.section} aria-labelledby={id}>
    <header className={styles.sectionHead}>
      <span className={styles.sectionIndex} aria-hidden="true">{index}</span>
      <h2 id={id}>{title}</h2>
      <span className={styles.sectionCount}>{rows.length} 项</span>
      <p>{note}</p>
    </header>
    <ul className={styles.grid} aria-label={title}>{rows.map((row, i) => <OpportunityCard key={`${row.card.problem.id}:${row.group.protocolVersion ?? 'unknown'}`} row={row} index={offset + i} domain={domain} />)}</ul>
  </section>;
}

export function OpportunityHome({ domain }: { domain: string }) {
  const [cursors, setCursors] = useState<(string | null)[]>([null]);
  const cursor = cursors.at(-1) ?? null;
  const query = useQuery({ queryKey: ['opportunity', 'list', domain, cursor], queryFn: ({ signal }) => readCards(domain, cursor, signal), gcTime: 0, refetchOnWindowFocus: true });
  const restart = () => { if (cursor === null) void query.refetch(); else setCursors([null]); };
  const rows: Row[] = query.data?.items.flatMap((card, index) => card.demand.groups.flatMap((group, groupIndex) => {
    const comparison = query.data?.comparisons[index]?.groups[groupIndex];
    return comparison ? [{ card, group, comparison }] : [];
  })) ?? [];
  const rising = rows.filter(row => row.comparison.status === 'rising');
  const other = rows.filter(row => row.comparison.status !== 'rising');
  const pager = (label: string) => query.data ? <Pagination label={label} canGoBack={cursors.length > 1} canGoNext={query.data.page.hasMore}
    onPrevious={() => setCursors(old => old.slice(0, -1))} onNext={() => { const next = query.data.page.nextCursor; if (next) setCursors(old => [...old, next]); }} /> : null;
  return <div className={styles.page}>
    <h1 className="v7-sr-only">机会首页</h1>
    <div className={styles.results}>
      <p className={styles.scope}>
        {query.data && !query.isError ? <>
          <span>本页 {query.data.items.length} 个问题；同一问题按采集协议分别展示。</span>
          <span title={query.data.page.asOf}>读取于 {humanMoment(query.data.page.asOf)}（北京时间）</span>
        </> : <span>围绕用户问题，查看讨论、作品和作者依据。</span>}
      </p>
      <nav className={styles.sources} aria-label="依据入口">{evidenceLinks(domain).map(item => <Link key={item.to} to={item.to}>{item.label}</Link>)}</nav>
      {query.data && query.data.items.length && !query.isError ? pager('机会列表顶部翻页') : null}
    </div>
    {query.isPending ? <LoadingState phase="initial" subject="机会列表" />
      : query.isError ? <div className={styles.failure} role="alert"><p>{readableError(query.error)}</p><ActionButton onClick={restart}>从第一页重新读取</ActionButton></div>
      : !query.data.items.length ? <EmptyState kind="no_material" title="当前领域尚无可读取的机会卡。">机会卡需要先有已归并的用户问题和对应周期的评论；空列表不代表领域里没有需求。</EmptyState>
      : <>
        {rising.length ? <CardSection id="rising-title" index="01" title="本周观察到上升的问题" note="同一已知采集协议的本周与上周提及率对比；这不是显著性或市场趋势判断。" rows={rising} offset={0} domain={domain} />
          : <section className={styles.section} aria-labelledby="rising-title"><header className={styles.sectionHead}><span className={styles.sectionIndex} aria-hidden="true">01</span><h2 id="rising-title">本周观察到上升的问题</h2><span className={styles.sectionCount}>0 项</span></header><p className={styles.quiet}>本页没有观察到上升的问题。</p></section>}
        {other.length ? <CardSection id="other-title" index="02" title="本页其他观察与不可比较项" note="这些问题仍可查看；不可比较的项目不会视为上升。" rows={other} offset={rising.length} domain={domain} /> : null}
        <div className={styles.bottomPager}>{pager('机会列表底部翻页')}</div>
      </>}
    <p className={styles.limitation}>提及人数反映讨论热度，不等于问题对用户的重要性；评论只代表愿意留言的人，且每篇作品只采集平台排序靠前的部分评论。</p>
  </div>;
}
