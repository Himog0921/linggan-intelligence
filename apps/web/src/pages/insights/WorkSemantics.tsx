import { humanMoment } from '../../shared/formatting';
import type { WorkSummary } from './api';
import { borrowKinds, borrowPreview, covers, diagnoses, external, hooks, label, pct, performance, quantity } from './model';
import s from './WorkSemantics.module.css';

export type WorkDimension = 'primary' | 'reading' | 'cover' | 'diagnosis';
const positive = new Set(['viral_allround', 'high_discussion', 'high_save_utility', 'like_breakout',
  'read_qualified', 'cover_excellent', 'dual_benchmark']);
const warning = new Set(['hook_induced', 'cover_weak', 'read_hit_weak_cover', 'excellent_cover_retest']);
const unknown = new Set(['data_pending', 'immature', 'ctr_pending']);

export function WorkMark({ summary, dimension = 'primary', onClick, badge }: {
  summary?: WorkSummary | null; dimension?: WorkDimension; onClick?: () => void; badge?: string;
}) {
  const evaluation = summary?.evaluation;
  const own = summary?.identity === 'own';
  const spec = dimension === 'diagnosis' ? [diagnoses, evaluation?.diagnosis] as const
    : dimension === 'cover' ? [covers, evaluation?.coverTier] as const
      : own || dimension === 'reading' ? [performance, evaluation?.performance] as const
        : [external, evaluation?.tier] as const;
  const [labels, value] = spec;
  if (!value && dimension === 'diagnosis') return null;
  const text = label(labels, value, '待判定');
  const limitation = dimension === 'primary' && !own && summary?.commentCheck?.state === 'UNCHECKED_LOW_SAMPLE';
  const tone = !value || unknown.has(value) ? 'unknown' : positive.has(value) ? 'positive' : warning.has(value) ? 'warning' : 'neutral';
  const description = text + (limitation ? '，样本不足' : '') + '，查看判定依据';
  if (badge && onClick) return <button type="button" className={badge} data-tone={tone} onClick={onClick}
    aria-haspopup="dialog" aria-label={description} title={limitation ? '样本不足' : undefined}>{text}</button>;
  const contents = <><span className={s.mark} data-tone={tone}>{text}</span>{limitation && <span className={s.limitation}>样本不足</span>}</>;
  return onClick ? <button type="button" className={s.trigger} onClick={onClick} aria-label={description}>
    {contents}
  </button> : <span className={s.trigger}>{contents}</span>;
}

export function BorrowLine({ summary, onClick, compact }: { summary?: WorkSummary | null; onClick?: () => void; compact?: boolean }) {
  const preview = borrowPreview(summary);
  if (!preview) return null;
  const kind = label(borrowKinds, preview.kind, '表达');
  const contents = <><strong>{kind}</strong><span className={s.borrowText}>{preview.shortAction}</span></>;
  return onClick ? <button className={compact ? s.borrowCompact : s.borrow} type="button" onClick={onClick} aria-haspopup="dialog"
    title={preview.shortAction} aria-label={'借' + kind + '，' + preview.shortAction}>{compact ? '借法' : contents}</button>
    : <span className={s.borrow}>{contents}</span>;
}

const metricNames = { likes: '赞', saves: '藏', comments: '平台评', views: '阅读', ctr: '点击' };
export type MetricName = keyof typeof metricNames;
export function WorkMetric({ summary, metric, exact, compact, fallback = null }: {
  summary?: WorkSummary | null; metric: MetricName; exact?: boolean; compact?: boolean; fallback?: string | number | null;
}) {
  const datum = summary?.metrics?.[metric];
  let value = fallback;
  if (summary) value = datum?.state === 'KNOWN' ? datum.value : null;
  const count = typeof value === 'string' ? value : null;
  const display = metric === 'ctr' ? pct(typeof value === 'number' ? value : null)
    : compact && !exact && count?.length === 4 ? count : quantity(count, exact);
  return <span className={compact ? s.metric + ' ' + s.metricCompact : s.metric}>{compact && metric === 'comments'
    ? <abbr title="平台总评">评</abbr> : metricNames[metric]} <b data-missing={value === null}>{display}</b></span>;
}

function WorkMoment({ at }: { at: string | null | undefined }) {
  return at ? <time dateTime={at}>{humanMoment(at)}</time> : <span>时间待补</span>;
}

const reasons = {
  data_pending: '部分判定数据待补。',
  metrics_pending: '赞、藏或平台总评存在缺项，暂缓分档。',
  hook_induced: '平台总评、抽检数量和诱发特征占比均达到判定线。',
  viral_allround: '点赞达到全能线，且收藏或平台总评达到对应判定线。',
  high_discussion: '平台总评达到高评线。抽检只代表已采样本。',
  high_save_utility: '收藏达到基础线，且藏赞比或收藏总量达到判定线。',
  like_breakout: '点赞达到突围线，前序类别均未命中。',
  regular_sample: '三项指标已知，前序类别均未命中。',
  low_sample: '当前可用的评论样本不足。',
  read_qualified: '阅读已达到判定线。',
  high_engage_potential: '已到期，收藏或平台总评达到互动线。',
  regular_perf: '已到期，阅读和互动均低于对应判定线。',
  immature: '尚在观察期，当前阅读未达判定线。',
  date_pending: '发布日期待核。',
  read_pending: '已到期，阅读量待补。',
  engagement_pending: '阅读未达判定线，互动数据待补。',
  cover_weak: '封面点击率低于及格线。',
  cover_pass: '封面点击率达到及格线。',
  cover_excellent: '封面点击率达到优秀线。',
  ctr_pending: '封面点击率待补。',
};
const channels = { detail: '作品详情', discovery: '发现记录', ledger_report: '台账填报', ledger_import: '台账导入' };

export function WorkBasis({ summary, showMarks = true }: { summary?: WorkSummary | null; showMarks?: boolean }) {
  if (!summary?.evaluation) return <p>待判定</p>;
  const { evaluation } = summary;
  const own = summary.identity === 'own';
  const metrics: MetricName[] = own ? ['views', 'ctr'] : ['likes', 'saves', 'comments'];
  const check = summary.commentCheck;
  return <div className={s.basis}>
    {showMarks && <div className={s.basisMarks}><WorkMark summary={summary}/>{own && <WorkMark summary={summary} dimension="cover"/>}</div>}
    {showMarks && own && evaluation.diagnosis && <p>{label(diagnoses, evaluation.diagnosis)}</p>}
    <p>判定于 <WorkMoment at={evaluation.evaluatedAt}/> · 规则版本 {evaluation.rule}</p>
    {evaluation.reasons.length > 0 && <ul>{[...new Set(evaluation.reasons.map(code => label(reasons, code, '判定原因待核。')))].map(text => <li key={text}>{text}</li>)}</ul>}
    <h4>采用的观测</h4>
    <dl>{metrics.map(metric => {
      const datum = summary.metrics?.[metric];
      return <div key={metric}><dt><WorkMetric metric={metric} summary={summary} exact/></dt>
        <dd>观测 <WorkMoment at={datum?.observedAt}/>
          {datum?.channel && ' · ' + label(channels, datum.channel, '通道待核')}
          {datum?.sourceRef && <small>来源 {datum.sourceRef}</small>}
        </dd></div>;
    })}</dl>
    {check && <>
      <h4>评论抽检</h4>
      <p>平台总评 {quantity(check.platform, true)} · 可用样本 {quantity(check.sampled, true)} · 命中诱发特征 {quantity(check.matched, true)}</p>
      {check.matched !== null && check.sampled !== null && check.sampled !== '0' &&
        <p>命中 / 可用样本 {quantity(check.matched, true)} / {quantity(check.sampled, true)}
          {check.ratio !== null && ' · ' + pct(check.ratio)}</p>}
      <p>{label(hooks, check.state, '抽检待核')}{check.sampledAt && <> · 截至 <WorkMoment at={check.sampledAt}/></>}</p>
      {check.excluded !== null && <p>未计入样本 {quantity(check.excluded, true)} 条</p>}
      {check.verifiedEffective !== null && <p>已核有效评论 {quantity(check.verifiedEffective, true)}</p>}
    </>}
  </div>;
}
