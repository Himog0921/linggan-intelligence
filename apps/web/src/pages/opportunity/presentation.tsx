import type { CreatorGroup } from './opportunityApi';
import { flagLabels, formatValue } from './labels';
import styles from './Opportunity.module.css';

/** All metric values carry the server's quality flags; no thresholds are inferred here. */
export function Metric({ value, flags, suffix = '', compactCount = false }: { value: number | null; flags: readonly string[]; suffix?: string; compactCount?: boolean }) {
  const note = flags.map(flag => flagLabels[flag] ?? flag).join('；');
  const display = compactCount && value !== null && value >= 10_000
    ? `${(value / 10_000).toLocaleString('zh-CN', { maximumFractionDigits: 1 })}万`
    : formatValue(value);
  return <span className={styles.metricValue} title={value === null ? note || '未知' : `${value}${note ? `；${note}` : ''}`} data-quality={flags.join(' ')}>{display}{value === null ? '' : suffix}</span>;
}
export function QualityFlags({ flags, className = styles.flags }: { flags: readonly string[]; className?: string }) {
  return flags.length ? <ul className={className} aria-label="质量标记">{flags.map(flag => <li key={flag}>{flagLabels[flag] ?? flag}</li>)}</ul> : null;
}
export function FocusAuthors({ groups, protocol }: { groups: readonly CreatorGroup[]; protocol: number | null }) {
  const group = groups.find(item => item.protocolVersion === protocol);
  if (!group || !group.ranked.length) return <span className={styles.muted}>暂无可排序作者</span>;
  return <span>{group.ranked.slice(0, 3).map(item => item.name ?? '姓名未知').join('、')}</span>;
}
