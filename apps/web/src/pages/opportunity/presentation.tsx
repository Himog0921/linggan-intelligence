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
export function QualityFlags({ flags }: { flags: readonly string[] }) {
  return flags.length ? <ul className={styles.flags} aria-label="质量标记">{flags.map(flag => <li key={flag}>{flagLabels[flag] ?? flag}</li>)}</ul> : null;
}
export function FocusAuthors({ groups, protocol }: { groups: readonly CreatorGroup[]; protocol: number | null }) {
  const group = groups.find(item => item.protocolVersion === protocol);
  if (!group || !group.ranked.length) return <span className={styles.muted}>暂无可排序作者</span>;
  // 前三位作者中姓名未知的合并成一句，不把「姓名未知」重复列出；也不以作者 ID 冒充姓名（D-046）。
  const top = group.ranked.slice(0, 3);
  const known = top.flatMap(item => item.name === null ? [] : [item.name]);
  const unknown = top.length - known.length;
  // 只看前三位；排序名单更长时写明「前三位」，不把数字读成作者总数。
  const truncated = group.ranked.length > top.length;
  if (!known.length) return <span>{truncated ? `前 ${top.length} 位作者姓名均未知` : unknown === 1 ? '1 位作者，姓名未知' : `${unknown} 位作者，姓名均未知`}</span>;
  return <span>{known.join('、')}{unknown ? <span className={styles.muted}>；{truncated ? '前三位中' : ''}另 {unknown} 位姓名未知</span> : null}</span>;
}
