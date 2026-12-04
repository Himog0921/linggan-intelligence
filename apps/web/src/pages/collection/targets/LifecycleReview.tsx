import type { Lifecycle } from './api';
import { compact, exact, metricLabel, percentile, type Bucket } from './chartMath';
import styles from './inspection/TargetResearch.module.css';

function Figure({ label, value, hint }: { label: string; value: string | number; hint: string }) {
  return (
    <div title={hint}>
      <dt>{label}</dt>
      <dd>{value}</dd>
    </div>
  );
}
/** Key readings for the current chart; each hint explains how the number is computed. */
export function Review({
  p,
  week,
  distribution,
  buckets,
}: {
  p: Lifecycle;
  week: boolean;
  distribution: boolean;
  buckets: Bucket[];
}) {
  const values = p.points.map((v) => v.value),
    metric = metricLabel(p.metric),
    newCount = p.points.filter((v) => v.new).length,
    low = percentile(values, 0.25) ?? 0,
    high = percentile(values, 0.75) ?? 0,
    median = percentile(values, 0.5) ?? 0;
  return (
    <dl className={`${styles.facts} ${styles.figures}`} aria-label="关键数字">
      {distribution ? (
        <>
          <Figure label={`${metric}常见区间`} value={`${compact(low)}–${compact(high)}`} hint={`中间一半作品的${metric}范围（第 25 到 75 百分位）：${exact(low)}–${exact(high)}`} />
          <Figure label="评论超过点赞 20%" value={`${p.points.filter((v) => v.discussionRate !== null && v.discussionRate > 0.2).length} 篇`} hint="评论数超过点赞数 20% 的作品，通常讨论较多" />
          <Figure label="无法计算评论比例" value={`${p.points.filter((v) => v.discussionRate === null).length} 篇`} hint="缺少评论或点赞数据，或点赞为 0" />
        </>
      ) : (
        <>
          <Figure label={`${metric}中位数`} value={compact(median)} hint={`图中作品${metric}的中位数：${exact(median)}`} />
          <Figure label="图中作品密度" value={`${(p.eligible / Math.max(1, buckets.length)).toFixed(1)} 篇 / 活跃${week ? '周' : '月'}`} hint={`只计算有作品计入图表的 ${buckets.length} 个${week ? '周' : '月'}`} />
          <Figure label="巡查新发现" value={`${newCount} 篇`} hint="最近一次巡查新发现、且已计入图表的作品" />
        </>
      )}
    </dl>
  );
}
