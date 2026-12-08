import { useId, useState, type ReactNode } from 'react';
import { OpportunityBadge } from './OpportunityCards';
import type { WeekPage } from './types';
import { readout } from './why';
import styles from './OpportunityV2.module.css';

const percent = new Intl.NumberFormat('zh-CN', { style: 'percent', maximumFractionDigits: 1 });
const segments = [
  ['hit', '命中', styles.hit], ['publishedMiss', '发布未命中', styles.miss], ['withdrawnUnpublished', '撤回未发布', styles.unpub],
] as const;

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

export function OpportunityPerformance({ page, header }: { page: WeekPage; header: ReactNode }) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const performance = page.performance;
  return <>
    <header className={styles.head}>{header}
      <div className={styles.pulse}>
        <span>近 4 周命中率 <b>{rate(performance.opportunity.hitRate)}</b>（{readout(performance.opportunity.hits)} / {readout(performance.opportunity.published)} 篇）</span>
        <span>其他来源 <b>{rate(performance.otherSources.hitRate)}</b></span>
        <span>自动保护 <ProtectionLabel value={page.autoProtection} /></span>
        <button type="button" className={styles.textToggle} aria-expanded={open} aria-controls={id}
          onClick={() => setOpen(!open)}>{open ? '收起每周' : '每周明细'}</button>
      </div>
    </header>
    <section id={id} hidden={!open} className={styles.perfWeeks} aria-label="近 4 周每周表现">
      <ul className={styles.weeks}>{performance.weeks.map(week => <li key={week.week}>
        <span>{week.weekLabel}</span>
        <span className={styles.rail} role="img"
          aria-label={segments.map(([key, label]) => `${label} ${readout(week[key])}`).join('，')}>
          {segments.map(([key, label, className]) => {
            const value = week[key];
            if (value === null || value === 0 || week.picked === null || week.picked === 0) return null;
            // The rail represents all picks. Its unused width leaves unknown outcomes visible.
            return <i key={key} className={className} style={{ width: `${value / week.picked * 100}%` }}
              title={`${label} ${readout(value)}`} />;
          })}
        </span>
        <span>入选 <b>{readout(week.picked)}</b></span>
      </li>)}</ul>
      <div className={styles.legend}>
        {segments.map(([key, label, className]) => <span key={key}><i className={className} />{label}</span>)}
        <span>阅读 ≥ {readout(page.rules.ownHitReads)} 记为命中</span>
        <span>其他来源包括{performance.otherSources.label}</span>
      </div>
    </section>
  </>;
}
