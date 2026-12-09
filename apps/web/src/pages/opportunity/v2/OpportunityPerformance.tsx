import { useId, useState, type ReactNode } from 'react';
import { OpportunityBadge } from './OpportunityCards';
import type { WeekPage } from './types';
import { readout } from './why';
import styles from './OpportunityV2.module.css';

const percent = new Intl.NumberFormat('zh-CN', { style: 'percent', maximumFractionDigits: 1 });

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

/** 近 4 周表现：页头一行读数；展开为紧凑小表，未成熟的周写“待成熟”。 */
export function OpportunityPerformance({ page, header }: { page: WeekPage; header: ReactNode }) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const performance = page.performance;
  return <>
    <header className={styles.head}>{header}
      <div className={styles.pulse}>
        <span>近 4 周命中率 <b>{rate(performance.opportunity.hitRate)}</b>（{readout(performance.opportunity.hits)}/{readout(performance.opportunity.published)} 篇）</span>
        <span>其他来源 <b>{rate(performance.otherSources.hitRate)}</b></span>
        <span>自动保护 <ProtectionLabel value={page.autoProtection} /></span>
        <button type="button" className={styles.textToggle} aria-expanded={open} aria-controls={id}
          onClick={() => setOpen(!open)}>{open ? '收起每周' : '每周明细'}</button>
      </div>
    </header>
    <section id={id} hidden={!open} className={styles.perfWeeks} aria-label="近 4 周每周表现">
      <table className={`${styles.table} ${styles.weekTable}`} aria-label="近 4 周每周结果">
        <thead><tr>
          <th scope="col">周次</th><th scope="col" className={styles.num}>入选</th><th scope="col" className={styles.num}>命中</th>
          <th scope="col" className={styles.num}>发布未命中</th><th scope="col" className={styles.num}>撤回未发布</th>
        </tr></thead>
        <tbody>{performance.weeks.map(week => {
          const pending = week.hit === null && week.publishedMiss === null && week.withdrawnUnpublished === null;
          return <tr key={week.week}>
            <th scope="row">{week.weekLabel}</th>
            <td className={styles.num}>{readout(week.picked)}</td>
            {pending ? <td colSpan={3} className={`${styles.num} ${styles.pending}`}>待成熟</td> : <>
              <td className={styles.num}>{readout(week.hit)}</td>
              <td className={styles.num}>{readout(week.publishedMiss)}</td>
              <td className={styles.num}>{readout(week.withdrawnUnpublished)}</td>
            </>}
          </tr>;
        })}</tbody>
      </table>
      <p className={styles.tableNote}>阅读 ≥ {readout(page.rules.ownHitReads)} 记为命中；发布满 {readout(page.rules.maturityDays)} 天后计入。其他来源包括{performance.otherSources.label}。</p>
    </section>
  </>;
}
