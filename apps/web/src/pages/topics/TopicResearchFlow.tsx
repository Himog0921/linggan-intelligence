import { dailyBudgetWaitText } from '../../shared/aiBudgetWait';
import { TopicProgress } from './TopicProgress';
import type { TopicProgress as Progress } from './types';
import { useCallback, useEffect, useRef, useState } from 'react';
import { requestJson } from '../../shared/api';
import { c } from './styles';

import { parseTopicRunPage, type ResearchCounts, type Run } from './topicResearchModel';
const PHASES = ['讨论提炼', '讨论核验', '归属判断', '归属核验'];
const STATES: Record<string, string> = { pending: '等待', running: '执行中', succeeded: '已通过', failed: '失败', skipped: '未执行', cancelled: '已取消' };
const REASONS: Record<string,string> = {
  topic_assignment_not_required:'没有待归属的讨论，此阶段无需执行', topic_dependency_failed:'前置阶段未通过',
  topic_catalog_changed:'主题目录已更新，此次归属未保存',
  topic_publication_withheld:'来源、许可或控制状态已变化',ai_output_invalid:'模型结果未通过校验',ai_provider_failed:'模型调用失败',
  ai_dispatch_unknown:'发送结果未知，请先核对调用记录',ai_input_limit_before_dispatch:'完整输入超过模型额度，未发送',ai_source_unavailable:'来源当前不可读取',
};
type Props = { progress?: Progress; onCompleted?: () => void; domain: string };

export function TopicResearchFlow(props: Props) {
  return <DomainResearchReceipts key={props.domain} {...props} />;
}

function DomainResearchReceipts({ domain, onCompleted, progress }: Props) {
  const [records, setRecords] = useState<Run[] | null>(null);
  const [notice, setNotice] = useState('');
  const [busy, setBusy] = useState(false);
  const mounted = useRef(false);
  const readVersion = useRef(0);
  const pendingRuns = useRef(new Set<string>());
  const observedRuns = useRef(new Set<string>());
  const previouslyCompletedPointReceipts = useRef<number | null>(null);
  const completedCallback = useRef(onCompleted);
  useEffect(() => { completedCallback.current = onCompleted; }, [onCompleted]);
  const [workResearchPoints, setWorkResearchPoints] = useState<ResearchCounts | null>(null);
  const [poll, setPoll] = useState(false);
  const read = useCallback(async () => {
    const version = ++readVersion.current;
    setBusy(true);
    try {
      const { runs: next, workResearchPoints: points } = parseTopicRunPage(await requestJson(`/api/local/topic-research/runs?${new URLSearchParams({ domainRef: domain })}`));
      if (mounted.current && version === readVersion.current) {
        const completed = next.some(run => run.pending === 0 && (!observedRuns.current.has(run.runRef) || pendingRuns.current.has(run.runRef)));
        for (const run of next) observedRuns.current.add(run.runRef);
        pendingRuns.current = new Set(next.filter(run => run.pending > 0).map(run => run.runRef));
        setRecords(next);
        setNotice('');
        setWorkResearchPoints(points);
        const completedPoints = points?.completedReceiptCount ?? null;
        const priorPoints = previouslyCompletedPointReceipts.current;
        if (completedPoints != null) previouslyCompletedPointReceipts.current = completedPoints;
        if (completed || (completedPoints != null && priorPoints != null && completedPoints > priorPoints)) {
          completedCallback.current?.();
        }
        setPoll(next.some(run => run.pending > 0) || (points?.pendingStageCount ?? 0) > 0);
      }
    } catch {
      if (mounted.current && version === readVersion.current) setNotice('主题归属回执暂时无法读取。');
    } finally {
      if (mounted.current && version === readVersion.current) setBusy(false);
    }
  }, [domain]);
  useEffect(() => {
    mounted.current = true;
    queueMicrotask(() => { if (mounted.current) void read(); });
    return () => { mounted.current = false; };
  }, [read]);
  useEffect(() => {
    if (!poll) return;
    const interval = 3000;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    async function tick() {
      await read();
      if (active) timer = setTimeout(() => void tick(), interval);
    }
    timer = setTimeout(() => void tick(), interval);
    return () => { active = false; clearTimeout(timer); };
  }, [poll, read]);
  return <section className={c('lgi-tm-section')} aria-label="主题归属历史回执">
    <TopicProgress progress={progress} workResearchPoints={workResearchPoints} />
    <button className={c('lgi-tm-button')} type="button" disabled={busy} onClick={() => void read()}>刷新进度</button>
    {notice ? <p role="status">{notice}</p> : records === null ? <p role="status">正在读取历史回执…</p>
      : records.length === 0 ? <p>暂无主题归属回执。</p> : null}
    {records?.map(run => <article key={run.runRef}><h4>{run.pending ? '归属进行中' : run.failed ? '归属未完成' : run.stages.some(stage => stage.state === 'cancelled') ? '归属已取消' : run.stages.some(stage => stage.researchFailure || stage.rejectedUnitCount) ? '归属部分完成' : '归属完成'} · {run.windows} 个窗口</h4><ul>{run.stages.map(stage => <li key={stage.window + stage.phase}>窗口 {Array.from(new Set(run.stages.map(item => item.window))).indexOf(stage.window) + 1} · {run.executionMode === 'single_pass' ? '主题归属' : PHASES[stage.phase] ?? '阶段未知'}：{run.executionMode === 'single_pass' && stage.state === 'succeeded' ? '已完成' : STATES[stage.state] ?? stage.state}{stage.sourceCount != null ? ` · 同单元 ${stage.sourceCount} 个来源` : ''}{stage.researchFailure ? ` · 附属研究未通过校验（${stage.researchFailure}）` : ''}{stage.rejectedUnitCount ? ` · 部分接纳，${stage.rejectedUnitCount} 项判断未入图` : ''}{stage.failure ? ` · ${REASONS[stage.failure] ?? '请查看 AI 调用记录'}` : stage.state === 'pending' && stage.wait ? ` · ${dailyBudgetWaitText(stage.state, stage.wait, stage.nextAttemptAt) ?? '等待运行条件满足'}` : ''}</li>)}</ul></article>)}
  </section>;
}
