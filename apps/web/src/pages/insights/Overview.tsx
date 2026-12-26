import { useState } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { ActionButton } from '../../shared/ActionButton';
import { ActionFeedback } from '../../shared/ActionFeedback';
import { LoadingState } from '../../shared/LoadingState';
import { SelectField } from '../../shared/SelectField';
import * as api from './api';
import { clearFilters, groups, label, quantity, states, reason, type Changes } from './model';
import { Drawer, Moment } from './Notes';
import { ResearchPolicy } from './ResearchPolicy';
import s from './Discovery.module.css';

type Summary = Awaited<ReturnType<typeof api.summary>>;
function ratio(numerator: string | null, denominator: string | null) {
  if (numerator === null || denominator === null) return '数据待补';
  if (denominator === '0') return '暂无满足条件的作品';
  return (Number(numerator) * 100 / Number(denominator)).toFixed(2) + '%';
}
function Group({ data, group, filter }: {
  data: Summary; group: 'external_tier' | 'own_perf_tier' | 'cover_ctr_tier'; filter: (changes: Changes) => void;
}) {
  return <section>
    <h3>{groups[group].title}</h3>
    <div className={s.distribution}>
      {Object.entries(groups[group].labels).map(([key, title]) => <button type="button" key={key}
        onClick={() => filter({ [group]: key, featured: 'false' })}>
        <span>{title}</span><b>{quantity(data[group][key], true)}</b>
      </button>)}
    </div>
  </section>;
}
function Counts({ values }: { values: Record<string, string | null> }) {
  return <div className={s.counts}>{Object.entries(values).map(([key, value]) => <div key={key}>
    <span>{key}</span><b>{quantity(value, true)}</b>
  </div>)}</div>;
}

const stages = { completed: '已完成', running: '运行中', failed: '失败', pending: '待处理', queued: '已排队', done: '已完成' };
const modes = { full: '历史回放', incremental: '增量更新', preview: '规则预演' };
function Admin({ data, domain, lost }: { data: NonNullable<Summary['admin']>; domain: string; lost: (error: Error) => void }) {
  const [status, setStatus] = useState('');
  const [due, setDue] = useState(false);
  const plans = useQuery({
    queryKey: ['insights', 'plans', domain, status, due],
    queryFn: async ({ signal }) => {
      try { return await api.plans(domain, status, due, signal); }
      catch (error) { if (error instanceof Error && api.revoked(error)) lost(error); throw error; }
    },
    gcTime: 0, networkMode: 'always',
  });
  const retry = useMutation({
    mutationFn: api.retryPlan, networkMode: 'always',
    onError: error => { if (api.revoked(error)) lost(error); },
    onSuccess: () => { void plans.refetch(); },
  });
  const run = data.run;
  return <section>
    <h3>管理 · 回放与补采</h3>
    {run ? <p>最近{label(modes, run.mode, '运行')} · {label(stages, run.stage)} · 已处理 {quantity(run.processed, true)} / {quantity(run.total, true)} · 失败 {quantity(run.failed, true)}
      <br/>复用 {quantity(run.reused, true)} · 排除 {quantity(run.excluded, true)}
      {run.failure && <small>失败原因 {run.failure}</small>}
      {run.cutoff && <><br/>基准 <Moment at={run.cutoff}/></>}{run.finished && <> · 结束于 <Moment at={run.finished}/></>}<small>运行编号 {run.ref}</small></p> : <p>暂无运行记录</p>}
    <p>最近成功增量 {data.incremental ? <Moment at={data.incremental}/> : '暂无记录'}</p>
    <p>全部领域待处理 {quantity(data.pending, true)} · 失败 {quantity(data.failed, true)}
      {data.oldest && <> · 最早到期 <Moment at={data.oldest}/></>}</p>
    {data.overdue && Object.keys(data.overdue).length > 0 && <details className={s.explain}>
      <summary>全部领域 · 逾期一天以上的原因</summary>
      {Object.entries(data.overdue).map(([code, total]) => <p key={code}>{reason(code)} · {quantity(total, true)} 个计划</p>)}
    </details>}
    <h3>当前领域补采计划</h3>
    <div className={s.facts}>
      <SelectField label="本领域补采状态" value={status} onChange={value => { retry.reset(); setStatus(value); }}
        options={[{ value: '', label: '全部状态' }, ...Object.entries(states).map(([value, label]) => ({ value, label }))]}/>
      <ActionButton aria-pressed={due} variant={due ? 'ink' : 'outline'} onClick={() => { retry.reset(); setDue(!due); }}>仅看到期</ActionButton>
      <ActionButton busy={plans.isFetching} variant="quiet" onClick={() => void plans.refetch()}>刷新计划</ActionButton>
    </div>
    {retry.isError && <ActionFeedback state={api.status(retry.error) ? 'rejected' : 'unconfirmed'}>{api.failure(retry.error)}</ActionFeedback>}
    {retry.isSuccess && <ActionFeedback state="accepted">重试已登记，实际进度以运行回执为准。
      {retry.data && <>下次尝试 <Moment at={retry.data}/></>}</ActionFeedback>}
    <LoadingState subject="补采计划" phase={plans.isPending ? 'initial' : plans.isError ? 'stale_error' : 'ready'}
      error={api.failure(plans.error)} retainsOld={!!plans.data}
      action={<ActionButton onClick={() => void plans.refetch()}>重试</ActionButton>}>
      {plans.data?.length === 0 && <p>当前领域没有符合条件的计划。</p>}
      {plans.data?.length === 100 && <small>已显示优先级最高的 100 个计划，可按状态和到期条件缩小范围。</small>}
      {plans.data?.map(plan => <details className={s.explain} key={plan.ref}>
        <summary>{label(states, plan.status)} · {plan.title?.trim() || '标题待补'}
          <small>{plan.trigger ? reason(plan.trigger) : '评论补采'} · 新采到 {quantity(plan.collected, true)} 条</small>
        </summary>
        <small>作品编号 {plan.work}</small>
        <p>到期 <Moment at={plan.due}/> · 目标新增 {quantity(plan.target, true)} · 新采到 {quantity(plan.collected, true)}</p>
        {plan.next && <p>下次尝试 <Moment at={plan.next}/></p>}
        {plan.blocked && <p>等待原因 {reason(plan.blocked)}</p>}
        {plan.run && <a href={'/collection/tasks?' + new URLSearchParams({ run: plan.run, domain: plan.execution || domain })}>前往采集任务</a>}
        {plan.attempts.map((a, index) => <div className={s.attempt} key={index}>
          <p>开始 <Moment at={a.start}/>{a.end && <> · 结束 <Moment at={a.end}/></>}</p>
          <p>提交 {quantity(a.submitted, true)} · 接纳 {quantity(a.accepted, true)} · 重复 {quantity(a.duplicates, true)}</p>
          <p>新采到 {quantity(a.collected, true)} · 可证实新发表 {quantity(a.published, true)} · 时间未知 {quantity(a.unknown, true)}</p>
          <p>可抽检 {quantity(a.before, true)} → {quantity(a.after, true)}{a.stop && ' · 停止原因 ' + reason(a.stop)}</p>
          {a.receipts.length > 0 && <small>回执编号 {a.receipts.join('、')}</small>}
        </div>)}
        {plan.status === 'failed' && <ActionButton disabled={retry.isPending} onClick={() => retry.mutate(plan.ref)}>重试此计划</ActionButton>}
      </details>)}
    </LoadingState>
  </section>;
}

export function Overview({ query, domain, close, filter, admin, lost }: {
  query: string; domain: string; close: () => void; filter: (changes: Changes) => void; admin: boolean; lost: (error: Error) => void;
}) {
  const [full, setFull] = useState(false);
  const scope = new URLSearchParams(query);
  const caption = scope.has('bookmarked') ? '我的收藏' : scope.get('featured') === 'true' ? '只看精选' : '全部样本';
  const unrestricted = { ...clearFilters, featured: 'false', bookmarked: null };
  const complete = new URLSearchParams(scope);
  for (const key of Object.keys(unrestricted)) complete.delete(key);
  complete.set('featured', 'false');
  complete.set('sort', 'event');
  const summaryQuery = full ? complete.toString() : query;
  const apply = (changes: Changes) => filter(full ? { ...unrestricted, ...changes } : changes);
  const result = useQuery({
    queryKey: ['insights', 'summary', summaryQuery], gcTime: 0, networkMode: 'always',
    queryFn: async ({ signal }) => {
      try { return await api.summary(summaryQuery, signal); }
      catch (error) { if (error instanceof Error && api.revoked(error)) lost(error); throw error; }
    },
  });
  const data = result.data;
  return <Drawer title="数据概览" close={close}>
    {admin && <ResearchPolicy domain={domain} lost={lost}/>}
    <LoadingState subject="数据概览" phase={result.isPending ? 'initial' : result.isError ? 'stale_error' : 'ready'}
      error={api.failure(result.error)} retainsOld={!!data}
      action={<ActionButton onClick={() => void result.refetch()}>重试</ActionButton>}>
      {data && <div className={s.overview}>
      <p>{full ? '当前范围 · 全部样本' : '当前范围与筛选 · ' + caption} · 截至 <Moment at={data.asOf}/></p>
      <Counts values={{ 去重作品: data.total, 外部作品: data.external, 团队发布: data.own }}/>
      {complete.toString() !== query ? <div className={s.switches}>
        <ActionButton variant="quiet" onClick={() => setFull(!full)}>{full ? '返回原筛选' : '切换到全部样本'}</ActionButton>
        {full && <ActionButton variant="quiet" onClick={() => filter(unrestricted)}>浏览全部样本</ActionButton>}
      </div> : null}
      <Group data={data} group="external_tier" filter={apply}/>
      <h3>外部评论与研究</h3>
      <Counts values={{ 总评已知: data.known, '平台评 ≥ 100': data.high, '其中样本 ≥ 10': data.highSampled, 已抽检: data.checked,
        待抽检: data.unchecked, 已建计划: data.plans, 单篇可研究: data.a, 评论可清洗: data.b }}/>
      <p>达到抽检条件的作品占比 {ratio(data.highSampled, data.high)}。按平台总评至少 100 的作品中已有至少 10 条可用样本的占比计算。单篇研究与评论清洗可同时获准。</p>
      <Group data={data} group="own_perf_tier" filter={apply}/>
      <Group data={data} group="cover_ctr_tier" filter={apply}/>
      <h3>团队到期填报</h3>
      <Counts values={{ 已到期: data.mature, 已填阅读: data.reads, 已填点击: data.clicks, 双填齐: data.both,
        日期待核: data.dates, 互动待回采: data.engagement }}/>
      <p>到期双填率 {ratio(data.both, data.mature)} · 目标 100%</p>
      {admin && data.admin && <Admin data={data.admin} domain={domain} lost={lost}/>}
    </div>}
    </LoadingState>
  </Drawer>;
}
