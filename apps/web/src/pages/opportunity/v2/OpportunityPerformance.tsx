import { useId, useState, type ReactNode } from 'react';
import { OpportunityBadge } from './OpportunityCards';
import type { TopicSourceKind, WeekPage } from './types';
import { readout, sourceKindLabels, sourceKindTones } from './why';
import styles from './OpportunityV2.module.css';

const percent = new Intl.NumberFormat('zh-CN', { style: 'percent', maximumFractionDigits: 1 });
const sourceRows: Array<{ kind: TopicSourceKind; key: 'ownHit' | 'externalHit' | 'commentProblem' | 'manualSeed' }> = [
  { kind: 'own_hit', key: 'ownHit' },
  { kind: 'external_hit', key: 'externalHit' },
  { kind: 'comment_problem', key: 'commentProblem' },
  { kind: 'manual_seed', key: 'manualSeed' },
];

function ProtectionLabel({ value }: { value: WeekPage['autoProtection'] }) {
  if (value.state === 'not_triggered') return <OpportunityBadge tone="success">未触发</OpportunityBadge>;
  if (value.state === 'triggered') return <OpportunityBadge tone="danger">已触发</OpportunityBadge>;
  const labels = {
    no_published_data: '缺发布数据', below_min_published: '发布数未达门槛', waiting_for_second_week: '等待第二周',
  };
  return <OpportunityBadge tone="unknown">{labels[value.reason]}</OpportunityBadge>;
}

function rate(value: number | null) {
  return value === null ? '—' : percent.format(value);
}

/** 近 4 周表现：页头一行读数；展开为紧凑小表，没有结果的指标保留未知。 */
export function OpportunityPerformance({ page, header }: { page: WeekPage; header: ReactNode }) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const performance = page.performance;
  // The rolling window uses today's policy. Pick explanations retain the draw's rules.
  const hitThreshold = page.policy?.ownHitMinViews ?? page.rules.ownHitReads;
  const pending = performance.opportunity.pendingMaturity;
  const bySource = performance.bySource;
  return <>
    <header className={styles.head}>{header}
      <div className={styles.pulse}>
        <span>近 4 周命中率 <b>{rate(performance.opportunity.hitRate)}</b>（{readout(performance.opportunity.hits)}/{readout(performance.opportunity.published)} 篇）</span>
        {pending !== null && pending > 0 ? <span>待成熟 <b>{readout(pending)}</b> 篇</span> : null}
        <span>其他来源 <b>{rate(performance.otherSources.hitRate)}</b></span>
        <span>自动保护 <ProtectionLabel value={page.autoProtection} /></span>
        <button type="button" className={styles.textToggle} aria-expanded={open} aria-controls={id}
          onClick={() => setOpen(!open)}>{open ? '收起每周' : '每周明细'}</button>
      </div>
    </header>
    <section id={id} hidden={!open} className={styles.perfWeeks} aria-label="近 4 周每周表现">
      {bySource ? <table className={`${styles.table} ${styles.weekTable}`} aria-label="分来源近 4 周命中率">
        <thead><tr>
          <th scope="col">来源</th><th scope="col" className={styles.num}>命中率</th>
          <th scope="col" className={styles.num}>命中</th><th scope="col" className={styles.num}>已成熟</th>
          <th scope="col" className={styles.num}>待成熟</th>
        </tr></thead>
        <tbody>{sourceRows.map(({ kind, key }) => {
          const stats = bySource[key];
          return <tr key={kind}>
            <th scope="row"><OpportunityBadge tone={sourceKindTones[kind]}>{sourceKindLabels[kind]}</OpportunityBadge></th>
            <td className={styles.num}>{rate(stats.hitRate)}</td>
            <td className={styles.num}>{readout(stats.hits)}</td>
            <td className={styles.num}>{readout(stats.published)}</td>
            <td className={styles.num}>{readout(stats.pendingMaturity)}</td>
          </tr>;
        })}</tbody>
      </table> : null}
      <table className={`${styles.table} ${styles.weekTable}`} aria-label="近 4 周每周结果">
        <thead><tr>
          <th scope="col">周次</th><th scope="col" className={styles.num}>入选</th><th scope="col" className={styles.num}>命中</th>
          <th scope="col" className={styles.num}>发布未命中</th><th scope="col" className={styles.num}>撤回未发布</th>
        </tr></thead>
        <tbody>{performance.weeks.map(week => <tr key={week.week}>
          <th scope="row">{week.weekLabel}</th>
          <td className={styles.num}>{readout(week.picked)}</td>
          <td className={styles.num}>{readout(week.hit)}</td>
          <td className={styles.num}>{readout(week.publishedMiss)}</td>
          <td className={styles.num}>{readout(week.withdrawnUnpublished)}</td>
        </tr>)}</tbody>
      </table>
      <p className={styles.tableNote}>{hitThreshold === null ? '未记录命中门槛。' : `阅读 ≥ ${readout(hitThreshold)} 记为命中。`}发布满 {readout(page.rules.maturityDays)} 天后计入。其他来源包括{performance.otherSources.label}。</p>
    </section>
  </>;
}
