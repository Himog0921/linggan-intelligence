import { useId, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { ActionButton } from '../../shared/ActionButton';
import { EmptyState } from '../../shared/EmptyState';
import { LoadingState } from '../../shared/LoadingState';
import { humanMoment } from '../../shared/formatting';
import { LIST_PAGE_SIZE, readCards, type Card } from './opportunityApi';
import { Metric } from './presentation';
import { readableError, supplyLabel } from './labels';
import styles from './OpportunityHome.module.css';

/**
 * 机会首页只做一件事：挑出值得深入的问题。
 * 服务端按跨协议去重的提及人数排序（D-068）；采集协议、比率、区间和质量标记留给机会卡详情。
 */
interface Item { card: Card; rising: boolean; rank: number }

const pad = (value: number) => String(value).padStart(2, '0');

function Pagination({ label, canGoBack, canGoNext, onPrevious, onNext }: { label: string; canGoBack: boolean; canGoNext: boolean; onPrevious: () => void; onNext: () => void }) {
  return <nav className={styles.pagination} aria-label={label}>
    <ActionButton variant="outline" disabled={!canGoBack} onClick={onPrevious}>上一页</ActionButton>
    <ActionButton variant="outline" disabled={!canGoNext} onClick={onNext}>下一页</ActionButton>
  </nav>;
}

function evidenceLinks(domain: string) {
  return [
    { label: '用户问题', to: `/corpus/comments?${new URLSearchParams({ domain, view: 'problems' })}` },
    { label: '作品依据', to: `/corpus/evidence?${new URLSearchParams({ domain })}` },
    { label: '创作者', to: `/corpus/creators?${new URLSearchParams({ domain })}` },
  ];
}

/** 受众集中的作者：取服务端排序的第一组里有姓名的前两位；完整名单在详情里。 */
function topAuthors(card: Card): string | null {
  const ranked = card.channel.groups.find(group => group.ranked.length)?.ranked ?? [];
  const names = ranked.slice(0, 3).flatMap(item => item.name === null ? [] : [item.name]).slice(0, 2);
  return names.length ? names.join('、') : null;
}

function OpportunityCard({ item, domain }: { item: Item; domain: string }) {
  const { card, rising, rank } = item;
  const titleId = useId();
  const authors = topAuthors(card);
  return <li>
    <article className={styles.card} aria-labelledby={titleId}>
      <div className={styles.cardHead}>
        <span className={styles.identifier}><span className="v7-sr-only">第 </span>{pad(rank)}<span className="v7-sr-only"> 位</span></span>
        {rising ? <span className={styles.rising}>本周上升</span> : null}
      </div>
      <h3 className={styles.cardTitle} id={titleId}><Link className={styles.cardLink} to={`/opportunity?${new URLSearchParams({ domain, problem: card.problem.id })}`}>{card.problem.statement}</Link></h3>
      <dl className={styles.readout}>
        <div><dt>提及人数</dt><dd><Metric value={card.demand.mentionersTotal} flags={[]} compactCount /></dd></div>
      </dl>
      <dl className={styles.facts}>
        <div><dt>受众集中的作者</dt><dd>{authors ?? <span className={styles.muted}>—</span>}</dd></div>
        {card.supply.state !== 'not_evaluated' ? <div><dt>供给</dt><dd>{supplyLabel(card.supply.state)}</dd></div> : null}
      </dl>
      <div className={styles.cardFoot} aria-hidden="true"><span>打开机会卡</span><i>↗</i></div>
    </article>
  </li>;
}

function CardGrid({ label, items, domain }: { label: string; items: readonly Item[]; domain: string }) {
  return <ul className={styles.grid} aria-label={label}>{items.map(item => <OpportunityCard key={item.card.problem.id} item={item} domain={domain} />)}</ul>;
}

export function OpportunityHome({ domain }: { domain: string }) {
  const [cursors, setCursors] = useState<(string | null)[]>([null]);
  const cursor = cursors.at(-1) ?? null;
  const query = useQuery({ queryKey: ['opportunity', 'list', domain, cursor], queryFn: ({ signal }) => readCards(domain, cursor, signal), gcTime: 0, refetchOnWindowFocus: true });
  const restart = () => { if (cursor === null) void query.refetch(); else setCursors([null]); };
  const offset = (cursors.length - 1) * LIST_PAGE_SIZE;
  const all = query.data?.items.map((card, index) => ({
    card, rising: query.data.comparisons[index]?.groups.some(group => group.status === 'rising') ?? false,
  })) ?? [];
  // 提及人数为 0 的问题收在本页末尾；人数未知（旧卡片待重建）的仍然列出。编号按显示顺序连续。
  const shown = [...all.filter(item => item.card.demand.mentionersTotal !== 0), ...all.filter(item => item.card.demand.mentionersTotal === 0)];
  const items: Item[] = shown.map((item, index) => ({ ...item, rank: offset + index + 1 }));
  const active = items.filter(item => item.card.demand.mentionersTotal !== 0);
  const silent = items.filter(item => item.card.demand.mentionersTotal === 0);
  const updating = items.some(item => item.card.flags.includes('stale_read_model'));
  const pager = (label: string) => query.data ? <Pagination label={label} canGoBack={cursors.length > 1} canGoNext={query.data.page.hasMore}
    onPrevious={() => setCursors(old => old.slice(0, -1))} onNext={() => { const next = query.data.page.nextCursor; if (next) setCursors(old => [...old, next]); }} /> : null;
  return <div className={styles.page}>
    <header className={styles.head}>
      <div>
        <h1>机会首页</h1>
        <p>按提及人数排序。点开问题查看原声、趋势和作者依据。</p>
      </div>
      <nav className={styles.sources} aria-label="依据入口"><span>查看</span>{evidenceLinks(domain).map(item => <Link key={item.to} to={item.to}>{item.label}</Link>)}</nav>
    </header>
    {query.isPending ? <LoadingState phase="initial" subject="机会列表" />
      : query.isError ? <LoadingState phase="stale_error" subject="机会列表" error={readableError(query.error)} retainsOld={false} action={<ActionButton onClick={restart}>从第一页重新读取</ActionButton>} />
      : !query.data.items.length ? <EmptyState kind="no_material" title="当前领域还没有机会卡。">需要先在评论研究里归并出用户问题。</EmptyState>
      : <>
        {updating ? <p className={styles.updating} role="status">部分问题的数据正在更新，数字可能稍后变化。</p> : null}
        {active.length ? <CardGrid label="机会列表" items={active} domain={domain} /> : null}
        {silent.length ? <details className={styles.silent}>
          <summary>本页另有 {silent.length} 个问题当前没有提及</summary>
          <CardGrid label="当前没有提及的问题" items={silent} domain={domain} />
        </details> : null}
        <footer className={styles.foot}>
          <span title={query.data.page.asOf}>读取于 {humanMoment(query.data.page.asOf)}</span>
          {pager('机会列表翻页')}
        </footer>
      </>}
    <p className={styles.limitation}>提及人数反映讨论热度，不等于问题对用户的重要性；评论只代表愿意留言的人，且每篇作品只采集平台排序靠前的部分评论。</p>
  </div>;
}
