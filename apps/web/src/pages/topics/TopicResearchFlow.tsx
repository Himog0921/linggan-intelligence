import { dailyBudgetWaitText } from '../../shared/aiBudgetWait';
import { TopicProgress } from './TopicProgress';
import type { TopicProgress as Progress } from './types';
import { Link } from 'react-router';
import { TopicAutomation } from './TopicAutomation';
import { useCallback, useEffect, useRef, useState } from 'react';
import { ApiError, isRecord, requestJson } from '../../shared/api';
import { decode, list, optStr, str } from '../../shared/decode';
import { c } from './styles';

import { decodeSnapshot } from './topicDtos';
import { topicRequest } from './topicRequest';
import { parseTopicRunPage, type ResearchCounts, type Run } from './topicResearchModel';
const PHASES = ['讨论提炼', '讨论核验', '归属判断', '归属核验'];
const STATES: Record<string, string> = { pending: '等待', running: '执行中', succeeded: '已通过', failed: '失败', skipped: '未执行', cancelled: '已取消' };
function message(error: unknown) {
  if (error instanceof ApiError && !error.answered) return '回执未知，请用同一请求重试。';
  if (error instanceof ApiError && isRecord(error.responseBody) && Array.isArray(error.responseBody.reasons)) return '暂不能开始：' + error.responseBody.reasons.filter(v => typeof v === 'string').join('、') + '。请核对 AI 设置及底稿。';
  return '操作未完成，请刷新并检查材料状态。';
}
const REASONS: Record<string,string> = {
  topic_assignment_not_required:'没有待归属的讨论，此阶段无需执行', topic_dependency_failed:'前置阶段未通过',
  topic_catalog_changed:'主题目录已更新，此次归属未保存',
  topic_publication_withheld:'来源、许可或控制状态已变化',ai_output_invalid:'模型结果未通过校验',ai_provider_failed:'模型调用失败',
  ai_dispatch_unknown:'发送结果未知，请先核对调用记录',ai_input_limit_before_dispatch:'完整输入超过模型额度，未发送',ai_source_unavailable:'来源当前不可读取',
};
const ELIGIBILITY_REASONS: Record<string, string> = {
  content_understanding_required: '缺少当前材料版本的分析底稿',
  video_transcript_required: '缺少可用转录',
  video_transcript_pending: '等待视频转录',
  video_transcript_unavailable: '无可用口播，已结案',
  ai_source_unavailable: '来源当前不可用',
  ai_prior_dispatch_unresolved: '上次模型调用的送达状态待核对',
};
type SubmissionReceipt = { runRef: string; skippedWorks: { workRef: string; reason: string | null }[] };
export type ResearchSubmission = { commandRef: string; workRefs: string[]; inFlight: Promise<SubmissionReceipt> | null };
export type ResearchRequestState = { get: () => ResearchSubmission | null; set: (value: ResearchSubmission | null) => void };
type ResearchWork = { workRef: string; title?: string | null };
type Props = { progress?: Progress; requestState?: ResearchRequestState; onCompleted?: () => void; domain: string; works: ResearchWork[]; worksUrl?: string };
export function TopicResearchFlow(props: Props) {
  return <DomainResearchFlow key={props.domain} {...props} />;
}
function DomainResearchFlow({ domain, works: immediateWorks, worksUrl, onCompleted, requestState, progress }: Props) {
  const [workAttempt, setWorkAttempt] = useState(0);
  const [workRead, setWorkRead] = useState<{ url: string; attempt: number; works: ResearchWork[] | null }>();
  const readForScope = workRead?.url === worksUrl && workRead?.attempt === workAttempt ? workRead : undefined;
  const works = worksUrl ? readForScope?.works ?? [] : immediateWorks;
  const worksReady = !worksUrl || Boolean(readForScope?.works);
  useEffect(() => {
    if (!worksUrl) return;
    const abort = new AbortController();
    void topicRequest(worksUrl, decodeSnapshot, undefined, abort.signal).then(snapshot => {
      if (snapshot.scope.domainRef !== domain || snapshot.works.length !== snapshot.scope.totalWorkCount)
        throw new ApiError({ kind: 'invalid_response', status: 200 });
      if (!abort.signal.aborted)
        setWorkRead({ url: worksUrl, attempt: workAttempt, works: snapshot.works.map(({ workRef, title }) => ({ workRef, title })) });
    }).catch(() => {
      if (!abort.signal.aborted) setWorkRead({ url: worksUrl, attempt: workAttempt, works: null });
    });
    return () => abort.abort();
  }, [domain, worksUrl, workAttempt]);
  const [localRequest] = useState<ResearchRequestState>(() => {
    let current: ResearchSubmission | null = null;
    return { get: () => current, set: value => { current = value; } };
  });
  const request = requestState ?? localRequest;
  const [selected, setSelected] = useState<string[]>(() => request.get()?.workRefs ?? []), [records, setRecords] = useState<Run[]>([]), [notice, setNotice] = useState(''), [busy, setBusy] = useState(Boolean(request.get()?.inFlight)), [uncertain, setUncertain] = useState(Boolean(request.get()));
  const available = new Set(works.map(work => work.workRef));
  const selection = uncertain ? selected : selected.filter(ref => available.has(ref));
  const [search, setSearch] = useState('');
  const [page, setPage] = useState(0);
  const filtered = works.filter(work => (work.title || '未命名作品').toLocaleLowerCase().includes(search.trim().toLocaleLowerCase()));
  const pages = Math.max(1, Math.ceil(filtered.length / 20));
  const currentPage = Math.min(page, pages - 1);
  const visibleWorks = filtered.slice(currentPage * 20, (currentPage + 1) * 20);
  const visibleRefs = visibleWorks.map(work => work.workRef).join(',');
  const [eligibility, setEligibility] = useState<{ refs: string; reasons: Map<string, string | null> | null }>({ refs: '', reasons: null });
  const [eligibilityRevision, setEligibilityRevision] = useState(0);
  useEffect(() => {
    if (!visibleRefs) return;
    const abort = new AbortController();
    const params = new URLSearchParams({ domainRef: domain, workRefs: visibleRefs });
    void requestJson(`/api/local/topic-research/eligibility?${params}`, { signal: abort.signal })
      .then(value => {
        const reasons = decode(value, root => new Map(list(root, 'works', item => (
          [str(item, 'workRef'), optStr(item, 'reason')] as const
        ))));
        if (!abort.signal.aborted) setEligibility({ refs: visibleRefs, reasons });
      })
      .catch(() => {
        if (!abort.signal.aborted) setEligibility({ refs: visibleRefs, reasons: null });
      });
    return () => abort.abort();
  }, [domain, visibleRefs, eligibilityRevision]);
  const mounted = useRef(false);
  const readVersion = useRef(0);
  const pendingRuns = useRef(new Set<string>());
  const observedRuns = useRef(new Set<string>());
  const previouslyCompletedPointReceipts = useRef<number | null>(null);
  const completedCallback = useRef(onCompleted);
  useEffect(() => { completedCallback.current = onCompleted; }, [onCompleted]);
  const [workResearchPoints, setWorkResearchPoints] = useState<ResearchCounts | null>(null);
  const [poll, setPoll] = useState(false);
  const [automaticEnabled, setAutomaticEnabled] = useState(false);
  const read = useCallback(async () => {
    const version = ++readVersion.current;
    try {
      const { runs: next, workResearchPoints: points } = parseTopicRunPage(await requestJson(`/api/local/topic-research/runs?${new URLSearchParams({ domainRef: domain })}`));
      if (mounted.current && version === readVersion.current) {
        const completed = next.some(run => run.pending === 0 && (!observedRuns.current.has(run.runRef) || pendingRuns.current.has(run.runRef)));
        for (const run of next) observedRuns.current.add(run.runRef);
        pendingRuns.current = new Set(next.filter(run => run.pending > 0).map(run => run.runRef));
        setRecords(next);
        setWorkResearchPoints(points);
        const completedPoints = points?.completedReceiptCount ?? null;
        const priorPoints = previouslyCompletedPointReceipts.current;
        if (completedPoints != null) previouslyCompletedPointReceipts.current = completedPoints;
        if (completed || (completedPoints != null && priorPoints != null && completedPoints > priorPoints)) {
          completedCallback.current?.();
        }
        setPoll(next.some(run => run.pending > 0) || (points?.pendingStageCount ?? 0) > 0);
      }
    } catch (error) {
      if (mounted.current && version === readVersion.current) setNotice(message(error));
    }
  }, [domain]);
  useEffect(() => {
    mounted.current = true;
    queueMicrotask(() => { if (mounted.current) void read(); });
    return () => { mounted.current = false; };
  }, [read]);
  useEffect(() => {
    if (!poll && !automaticEnabled) return;
    const interval = poll ? 3000 : 5000;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    async function tick() {
      await read();
      if (active) timer = setTimeout(() => void tick(), interval);
    }
    timer = setTimeout(() => void tick(), interval);
    return () => { active = false; clearTimeout(timer); };
  }, [poll, automaticEnabled, read]);
  async function refresh() { setEligibilityRevision(value => value + 1); setBusy(true); await read(); if (mounted.current) setBusy(false); }
  const followSubmission = useCallback(async (pending: Promise<SubmissionReceipt>) => {
    try {
      const { runRef, skippedWorks } = await pending;
      if (!mounted.current) return;
      pendingRuns.current.add(runRef);
      if (skippedWorks.length) {
        setSelected(old => old.filter(ref => !skippedWorks.some(work => work.workRef === ref)));
        setEligibilityRevision(value => value + 1);
      }
      const reasons = [...new Set(skippedWorks.map(work => ELIGIBILITY_REASONS[work.reason ?? ''] ?? '材料资格已变化'))];
      setUncertain(false); setNotice(reasons.length ? `已提交可归属作品。跳过 ${skippedWorks.length} 篇（${reasons.join('、')}）` : '已提交'); setPoll(true); await read();
    } catch (error) {
      if (mounted.current) { setNotice(message(error)); setUncertain(Boolean(request.get())); }
    } finally { if (mounted.current) setBusy(false); }
  }, [read, request]);
  useEffect(() => {
    const pending = request.get()?.inFlight;
    if (pending) queueMicrotask(() => { if (mounted.current) void followSubmission(pending); });
  }, [followSubmission, request]);
  async function start() {
    const prior = request.get();
    if (!prior && (!worksReady || !selection.length)) return;
    setBusy(true);
    const submission = prior ?? { commandRef: crypto.randomUUID(), workRefs: selection, inFlight: null };
    request.set(submission);
    if (!submission.inFlight) {
      submission.inFlight = requestJson('/api/local/topic-research', { method: 'POST', body: { commandRef: submission.commandRef, domainRef: domain, workRefs: submission.workRefs } })
        .then(value => {
          const receipt = decode(value, root => ({
            runRef: str(root, 'runRef'),
            skippedWorks: root.skippedWorks === undefined ? [] : list(root, 'skippedWorks', item => ({
              workRef: str(item, 'workRef'), reason: optStr(item, 'reason'),
            })),
          }));
          if (request.get() === submission) request.set(null);
          return receipt;
        }).catch((error: unknown) => {
          submission.inFlight = null;
          if (error instanceof ApiError && error.answered && request.get() === submission) request.set(null);
          throw error;
        });
    }
    await followSubmission(submission.inFlight);
  }
  async function cancel(runRef: string) { setBusy(true); try { await requestJson('/api/local/topic-research/cancel', { method: 'POST', body: { commandRef: crypto.randomUUID(), domainRef: domain, runRef } }); setNotice('已请求取消'); await read(); } catch { setNotice('取消回执未知，请刷新进度核对。'); } finally { setBusy(false); } }
  return <section className={c('lgi-tm-section')} aria-label="主题归属流程">
    <TopicProgress progress={progress} workResearchPoints={workResearchPoints} />
    <div className={c('lgi-tm-row')}>
      <TopicAutomation domain={domain} onEnabledChange={setAutomaticEnabled} />
      <Link to="/settings/models?view=advanced&area=work&task=topic_research">去 AI 设置</Link>
    </div>
    <div className={c('lgi-tm-row')}><input type="search" aria-label="搜索归属作品" placeholder="搜索作品" value={search} disabled={!worksReady} onChange={event => { setSearch(event.target.value); setPage(0); }} /><span>已选 {selection.length} / 10</span></div>
    <div className={c('lgi-tm-row')}><button className={c('lgi-tm-button')} type="button" disabled={busy || (!uncertain && !worksReady) || selection.length === 0} onClick={() => void start()}>{uncertain ? '重试同一请求' : '开始归属'}</button><button className={c('lgi-tm-button')} type="button" disabled={busy} onClick={() => void refresh()}>刷新进度</button></div>
    {!worksReady && (readForScope
      ? <div role="alert"><p>当前范围的归属作品读取未完成。</p>
        <button className={c('lgi-tm-button')} type="button" onClick={() => setWorkAttempt(attempt => attempt + 1)}>重试读取作品</button></div>
      : <p role="status">正在读取当前范围的归属作品…</p>)}
    <fieldset className={c('lgi-tm-research-works')} disabled={busy || uncertain}><legend>本次作品</legend>
      {visibleWorks.map(work => {
        const checked = selection.includes(work.workRef);
        const reason = eligibility.refs === visibleRefs ? eligibility.reasons?.get(work.workRef) : undefined;
        const note = reason ? ELIGIBILITY_REASONS[reason] ?? '当前无法归属' : '';
        return <label className={c('lgi-tm-check-label')} key={work.workRef}>
          <input type="checkbox" checked={checked} disabled={!checked && (reason !== null || selection.length >= 10)} onChange={event => setSelected(event.target.checked ? [...selection, work.workRef] : selection.filter(ref => ref !== work.workRef))} />
          <span>{work.title || '未命名作品'}{note && <small> · {note}</small>}</span>
        </label>;
      })}
      {worksReady && filtered.length === 0 ? <span>没有匹配作品</span> : null}
      {visibleRefs && eligibility.refs !== visibleRefs ? <span role="status">正在核对作品资格</span> : null}
      {visibleRefs && eligibility.refs === visibleRefs && !eligibility.reasons ? <span role="status">作品资格暂不可用。可刷新进度后重试。</span> : null}
    </fieldset>
    {pages > 1 ? <nav className={c('lgi-tm-row')} aria-label="归属作品分页"><button className={c('lgi-tm-button')} type="button" disabled={currentPage === 0} onClick={() => setPage(currentPage - 1)}>上一页</button><span>{currentPage + 1} / {pages}</span><button className={c('lgi-tm-button')} type="button" disabled={currentPage + 1 === pages} onClick={() => setPage(currentPage + 1)}>下一页</button></nav> : null}
    {notice ? <p role="status">{notice}</p> : null}{records.map(run => <article key={run.runRef}><h4>{run.pending ? '归属进行中' : run.failed ? '归属未完成' : run.stages.some(stage => stage.state === 'cancelled') ? '归属已取消' : run.stages.some(stage => stage.researchFailure || stage.rejectedUnitCount) ? '归属部分完成' : '归属完成'} · {run.windows} 个窗口</h4>{run.pending ? <button className={c('lgi-tm-button')} type="button" disabled={busy} onClick={() => void cancel(run.runRef)}>取消归属</button> : null}<ul>{run.stages.map(stage => <li key={stage.window + stage.phase}>窗口 {Array.from(new Set(run.stages.map(item => item.window))).indexOf(stage.window) + 1} · {run.executionMode === 'single_pass' ? '主题归属' : PHASES[stage.phase] ?? '阶段未知'}：{run.executionMode === 'single_pass' && stage.state === 'succeeded' ? '已完成' : STATES[stage.state] ?? stage.state}{stage.sourceCount != null ? ` · 同单元 ${stage.sourceCount} 个来源` : ''}{stage.researchFailure ? ` · 附属研究未通过校验（${stage.researchFailure}）` : ''}{stage.rejectedUnitCount ? ` · 部分接纳，${stage.rejectedUnitCount} 项判断未入图` : ''}{stage.failure ? ` · ${REASONS[stage.failure] ?? '请查看 AI 调用记录'}` : stage.state === 'pending' && stage.wait ? ` · ${dailyBudgetWaitText(stage.state, stage.wait, stage.nextAttemptAt) ?? '等待运行条件满足'}` : ''}</li>)}</ul></article>)}
  </section>;
}
