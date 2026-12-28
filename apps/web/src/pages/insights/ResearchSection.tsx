import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useTeamSession } from '../../app/useTeamSession';
import { ActionButton } from '../../shared/ActionButton';
import { decode, obj, str } from '../../shared/decode';
import { InlineNotice } from '../../shared/InlineNotice';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { status, type Detail } from './api';
import { borrowKinds, borrowPreview, label, quantity, researchBlockTitles as blockTitles } from './model';
import { Moment, type OriginalTarget } from './Notes';
import { PickBorrow } from './PickBorrow';
import { BorrowLine } from './WorkSemantics';
import { countKeys, countLabels, readResearchBrief, type ResearchBlock, type ResearchBrief, type ResearchFragment, type ResearchState, type ResearchTask } from './researchApi';
import { ResearchEvidence } from './ResearchEvidence';
import { ResearchProgress } from './ResearchProgress';
import s from './Research.module.css';

const stateLabels: Record<ResearchState, string> = {
  not_run: '还没有研究这部分', queued: '已排队，尚未开始', running: '正在研究这部分',
  waiting: '材料还待补充', ready: '', partial: '已核对部分材料，还有内容待确认',
  no_signal: '已研究这批材料，暂未发现对应线索', failed: '这部分研究未完成',
  stale: '原材料已变化，相关结论待复核', unavailable: '当前无法使用这部分材料',
  unverified: '当前结果无法核对',
};
const gapLabels = {
  source_unavailable: '部分依据当前无法使用', dependency_unverified: '部分依据有待核对',
  missing_context: '回复语境待补', missing_image: '原图待补', missing_material: '研究所需材料待补',
  source_withdrawn: '部分依据已停用', relation_unverified: '材料之间的关系待核',
  insufficient_evidence: '还缺充分依据', unknown_coverage: '已核范围待确认',
};
const changeLabels = {
  initial: '首次可读', added: '新增', updated: '已更新', changed: '已更新', keep: '仍可用', narrow: '适用范围收窄',
  amend: '已修订', withdraw: '已停用', pending: '待核', removed: '已停用',
};
const dispositions = { attach: '补充现有选题', add_angle: '可以换个讲法', propose: '可以另写', hold: '暂缓' };
const claimLabels = {
  source_claim: '原作说法', reader_report: '读者自述', observed_fact: '可见事实',
  research_interpretation: '研究解释', editorial_suggestion: '编辑建议',
};
const coverageScopes = { work: '本篇作品', sample: '本次采得的样本', reviewed_sample: '本次已审样本' };
const refreshLabel = '刷新研究';

function Gaps({ values }: { values: string[] }) {
  const labels = [...new Set(values.map(value => label(gapLabels, value, '还有材料或依据待核对')))];
  return labels.length > 0 && <ul className={s.gaps}>{labels.map(item => <li key={item}>{item}</li>)}</ul>;
}

function Coverage({ coverage }: { coverage: NonNullable<ResearchBrief['coverage']> }) {
  return <section className={s.coverage}>
    <h4>评论覆盖</h4>
    <dl>
      {countKeys.map(name => <div key={name}>
        <dt>{countLabels[name]}</dt><dd>{coverage.counts[name] == null ? '待核' : quantity(coverage.counts[name], true)}</dd>
      </div>)}
    </dl>
    {coverage.asOf && <p className={s.secondary}>截至 <Moment at={coverage.asOf}/></p>}
    {coverage.scope && <p className={s.secondary}>范围 · {label(coverageScopes, coverage.scope, '待核')}</p>}
    <Gaps values={coverage.gaps}/>
  </section>;
}

function TaskContent({ task, evidence }: { task: ResearchTask; evidence: ReactNode }) {
  return <>
    <p><strong>{dispositions[task.disposition]}</strong>{task.reason && <> · {task.reason}</>}</p>
    {task.scope && <p>可回答范围 · {task.scope}</p>}
    {task.nextCheck && <p>重看条件 · {task.nextCheck}</p>}
    {task.proposal && <div className={s.proposal}>
      <h5>可用写案</h5>
      {task.proposal.title && <p>{task.proposal.title}</p>}
      {task.proposal.points.length > 0 && <ul className={s.list}>{task.proposal.points.map((point, i) =>
        <li key={i}>{point}</li>)}</ul>}
    </div>}
    {evidence}
  </>;
}

function Changes({ brief }: { brief: ResearchBrief }) {
  const { changes, originalTask, independentTasks, blocks } = brief;
  if (!changes) return null;
  return <section className={s.changes}>
    <h4>这次变化</h4>
    {changes.length === 0 && <p className={s.secondary}>已核对两个版本，没有实质变化。</p>}
    {changes.map(item => {
      const task = item.taskRef && (item.taskRef === originalTask?.ref
        ? originalTask : independentTasks?.find(task => task.ref === item.taskRef));
      const affected = blocks?.filter(block => block.fragments?.some(fragment => item.fragmentKeys.includes(fragment.key)));
      const target = task ? task.decision : affected?.map(block => blockTitles[block.slot]).join('、');
      return <div key={item.ref} className={s.change}>
        <p><strong>{label(changeLabels, item.kind, '已更新')}{target && ' · ' + target}</strong></p>
        <p>{item.why}</p>
        {item.before && <p>前版 · {item.before}</p>}
        {item.after && <p>当前 · {item.after}</p>}
        {item.kept.length > 0 && <p>仍可用 · {item.kept.join('；')}</p>}
        {item.gaps.length > 0 && <Gaps values={item.gaps}/>}
      </div>;
    })}
  </section>;
}

function ExpressionDetail({ fragment }: { fragment: ResearchFragment }) {
  const { asset } = fragment;
  const historical = asset?.origin === 'reuse_deep';
  return <>
    {historical && <p className={s.secondary}>历史研究提炼 · 采用前核对原作</p>}
    <p>{asset?.operation ?? fragment.text}</p>
    {asset && <>
      <p>{historical ? '归纳的原作做法' : '原作做法'} · {asset.observation}</p>
      {asset.steps.length > 0 && <ol className={s.list}>{asset.steps.map((step, index) => <li key={index}>{step}</li>)}</ol>}
      {asset.preserve && <p>保留 · {asset.preserve}</p>}
      {asset.replace && <p>替换 · {asset.replace}</p>}
      {asset.useWhen && <p>适用 · {asset.useWhen}</p>}
      {asset.avoidWhen && <p>避开 · {asset.avoidWhen}</p>}
      {asset.limits.length > 0 && <ul className={s.list}>{asset.limits.map((limit, index) => <li key={index}>{limit}</li>)}</ul>}
    </>}
  </>;
}

function canTake(block: ResearchBlock, fragment: ResearchFragment) {
  return !!block.revision && (block.slot === 'construction' || block.slot === 'expression') &&
    (block.state === 'ready' || block.state === 'partial') && fragment.kind === 'editorial_suggestion' && fragment.refs.length > 0;
}

type SectionProps = {
  note: Detail; domain: string; target?: Extract<OriginalTarget, { section: 'borrow' }>;
  recheckOriginal: () => Promise<{ data?: Detail }>;
  lost: (error: Error) => void;
  openSource: (profile: string) => void;
  evidenceEscapeRef: RefObject<(() => boolean) | null>;
};
type ReadProps = SectionProps & { heading: RefObject<HTMLButtonElement | null> };
type Selection = { revision: string; readAt: number; verifiedAt: number; ref: string; id: string; trigger: HTMLButtonElement };

export function ResearchSection(props: SectionProps) {
  const [expanded, setExpanded] = useState(!!props.target);
  const [target, setTarget] = useState(props.target);
  const heading = useRef<HTMLButtonElement>(null);
  const id = useId();
  const preview = borrowPreview(props.note.workSummary);
  useLayoutEffect(() => {
    if (props.target) heading.current?.focus();
  }, [props.target]);
  return <section className={s.research} aria-labelledby={id + '-button'}>
    <h3><ActionButton variant="quiet" id={id + '-button'} ref={heading} className={s.sectionToggle}
      aria-expanded={expanded} aria-controls={id} onClick={() => setExpanded(value => !value)}>
      <IntelligenceIcon name={expanded ? 'prev' : 'next'} size={16}/>{preview || target ? '可借什么' : '作品研究'}
    </ActionButton></h3>
    {preview && !expanded && <BorrowLine summary={props.note.workSummary} onClick={() => {
      setTarget({ section: 'borrow', revision: preview.revision, fragment: preview.fragment });
      setExpanded(true);
      heading.current?.focus();
    }}/>}
    <div id={id} hidden={!expanded}>
      {expanded && <MemberResearch {...props} target={target} heading={heading}/>}
    </div>
  </section>;
}

function memberRef(value: unknown) {
  return decode(value, row => str(obj(row, 'member'), 'ref'));
}

function MemberResearch(props: ReadProps) {
  const { note, domain, heading, lost } = props;
  const session = useTeamSession(['insights-research', domain, note.ref]);
  useLayoutEffect(() => {
    if (!session.isError) return;
    if (status(session.error) === 401) lost(session.error);
    else heading.current?.focus({ preventScroll: true });
  }, [session.isError, session.error, heading, lost]);
  if (session.isError) return <InlineNotice tone="warning"
    action={<ActionButton size="compact" onClick={() => void session.refetch()}>重试</ActionButton>}>
    暂时无法确认研究访问权限。
  </InlineNotice>;
  if (session.isPending) return <p className={s.secondary} role="status">正在核对研究访问权限…</p>;
  let member: string;
  try { member = memberRef(session.data); }
  catch {
    return <InlineNotice tone="warning" action={<ActionButton size="compact" onClick={() => void session.refetch()}>重试</ActionButton>}>
      暂时无法确认研究访问权限。
    </InlineNotice>;
  }
  return <Brief {...props} key={JSON.stringify([member, note.evaluation])} member={member}
    verifiedAt={session.dataUpdatedAt} verifying={session.isFetching}/>;
}

function Brief({ note, domain, member, verifiedAt, verifying, heading, lost, recheckOriginal, openSource, evidenceEscapeRef, target }:
  ReadProps & { member: string; verifiedAt: number; verifying: boolean }) {
  const id = useId();
  const scope = [member, domain] as const;
  const [selected, select] = useState<Selection | null>(null);
  const [autoEvidence, setAutoEvidence] = useState(!!target);
  const autoTrigger = useRef<HTMLButtonElement>(null);
  const [event, setEvent] = useState<string | null>(null);
  const query = useQuery({
    queryKey: ['insights', 'research-brief', ...scope, note.ref, note.evaluation],
    queryFn: ({ signal }) => readResearchBrief(note.ref, note.evaluation, note.domain, signal),
    gcTime: 0, retry: false, networkMode: 'always', refetchOnWindowFocus: false, refetchOnReconnect: false,
  });
  const { refetch } = query;
  const latestCheck = useRef(verifiedAt);
  useEffect(() => {
    if (verifiedAt === latestCheck.current) return;
    latestCheck.current = verifiedAt;
    void refetch({ cancelRefetch: false });
  }, [verifiedAt, refetch]);
  const brief = !query.isError ? query.data : undefined;
  const active = selected && selected.revision === brief?.revision && selected.readAt === query.dataUpdatedAt &&
    selected.verifiedAt === verifiedAt && !query.isFetching && !verifying ? selected : null;

  const expressionOnly = note.workSummary?.allowedUse === 'expression_only' || brief?.purpose === 'expression' ||
    note.domains?.some(item => item.ref === note.domain && item.role === 'reference');
  const visibleBlocks = expressionOnly ? brief?.blocks?.filter(block => block.slot === 'expression') : brief?.blocks;
  const preview = borrowPreview(note.workSummary);
  const requested = target ?? preview;
  const leadBlock = requested && visibleBlocks?.find(block => block.revision === requested.revision);
  const lead = requested && leadBlock?.fragments?.find(fragment => fragment.key === requested.fragment && canTake(leadBlock, fragment));
  const openedLead = autoEvidence && !query.isFetching && !verifying && !active &&
    brief?.actions.includes('view_evidence') && lead && lead.refs[0];

  const close = useCallback((toHeading = false) => {
    if (!selected && !autoEvidence) return false;
    select(null);
    setAutoEvidence(false);
    const trigger = selected?.trigger ?? autoTrigger.current;
    const target = !toHeading && trigger?.isConnected ? trigger : heading.current;
    target?.focus({ preventScroll: true });
    return true;
  }, [autoEvidence, selected, heading]);
  useLayoutEffect(() => {
    evidenceEscapeRef.current = () => (!!openedLead || active !== null) && close();
    return () => { evidenceEscapeRef.current = null; };
  }, [evidenceEscapeRef, active, openedLead, close]);
  useLayoutEffect(() => {
    if (!selected || active || document.activeElement !== document.body) return;
    const target = brief && selected.revision === brief.revision && !verifying && selected.trigger.isConnected
      ? selected.trigger : heading.current;
    target?.focus({ preventScroll: true });
  }, [selected, active, brief, verifying, heading]);

  const code = status(query.error);
  useLayoutEffect(() => {
    if (!query.error) return;
    if (code === 401) lost(query.error);
    else heading.current?.focus({ preventScroll: true });
  }, [query.error, code, lost, heading]);
  const recheck = useRef(recheckOriginal);
  useLayoutEffect(() => { recheck.current = recheckOriginal; }, [recheckOriginal]);
  useEffect(() => {
    if (code === 403 || code === 404) void recheck.current();
  }, [code, query.error]);

  function evidenceLost(error: Error) {
    if (status(error) === 401) { lost(error); return; }
    close(true);
    setEvent(status(error) === 409 ? '内容已更新。请从最新研究重新核对证据。' : '当前证据无法查看。请从最新研究核对可用依据。');
    void refetch({ cancelRefetch: false });
  }

  function renderEvidence(refs: string[], anchor: string, title: string, auto = false) {
    if (!brief?.revision || !brief.actions.includes('view_evidence') || !refs.length) return null;
    const revision = brief.revision;
    const evidenceRefs = [...new Set(refs)];
    return <div className={s.evidenceActions}>{evidenceRefs.map((ref, i) => {
      const evidenceId = id + '-' + anchor + '-' + i;
      const first = auto && i === 0;
      const isOpen = active?.id === evidenceId || (first && openedLead === ref);
      return <div key={ref}>
        <ActionButton size="compact" variant="quiet" ref={first ? autoTrigger : undefined}
          aria-expanded={isOpen} aria-controls={isOpen ? evidenceId : undefined}
          aria-disabled={query.isFetching || verifying} onClick={event => {
            if (isOpen) { close(); return; }
            if (query.isFetching || verifying) return;
            setEvent(null);
            setAutoEvidence(false);
            select({ revision, ref, id: evidenceId, readAt: query.dataUpdatedAt, verifiedAt, trigger: event.currentTarget });
          }}>
          {title}{evidenceRefs.length > 1 && ' ' + (i + 1)}
        </ActionButton>
        {isOpen && <ResearchEvidence key={evidenceId} id={evidenceId} evidence={ref} profile={note.ref}
          revision={revision} scope={scope} close={() => close()} unavailable={evidenceLost} openSource={openSource}/>}
      </div>;
    })}</div>;
  }

  if (query.isPending) return <p className={s.secondary} role="status">正在读取作品研究…</p>;
  if (query.isError) {
    if (code === 401) return null;
    if (code === 403 || code === 404) return <p className={s.secondary} role="status">
      当前无法查看这篇作品的研究。可继续查看有权访问的原作。
    </p>;
    if (code === 409) return <InlineNotice action={<ActionButton size="compact" onClick={async () => {
      const refreshed = await recheckOriginal();
      if (refreshed.data?.evaluation === note.evaluation) void refetch({ cancelRefetch: false });
    }}>刷新原作</ActionButton>}>内容已更新，请先刷新原作。</InlineNotice>;
    if (code === 422) return <p className={s.secondary} role="status">无法核对研究读取条件，请从作品列表重新打开原作。</p>;
    return <InlineNotice tone="warning" action={<ActionButton size="compact" onClick={() => void refetch()}>重试研究</ActionButton>}>
      暂时无法读取研究。
    </InlineNotice>;
  }
  if (!brief) return null;

  const { independentTasks, originalTask, progress } = brief;
  function renderTake(block: ResearchBlock, fragment: ResearchFragment) {
    if (!block.revision || query.isFetching || verifying || !brief?.actions.includes('view_evidence')) return null;
    return <PickBorrow summary={note.workSummary} title={note.title?.trim() || '标题待补'} domain={note.domain}
      pin={{ revision: block.revision, fragment: fragment.key, kind: fragment.asset?.kind ?? block.slot, slots: fragment.asset?.slots }}/>;
  }
  return <>
    <div className={s.line}>
      <p className={s.secondary} role="status">{brief.availability === 'disabled' ? '研究尚未开放'
        : query.isFetching || verifying ? '正在更新研究…'
          : brief.updatedAt ? <>研究更新于 <Moment at={brief.updatedAt}/></>
            : visibleBlocks?.every(block => block.state === 'not_run') ? '还没有研究结果' : '研究更新时间待核'}</p>
      {brief.actions.includes('refresh') && <ActionButton size="compact" aria-busy={query.isFetching}
        onClick={() => {
          void recheckOriginal();
          void refetch({ cancelRefetch: false });
        }}>{refreshLabel}</ActionButton>}
    </div>
    {event && <InlineNotice>{event}</InlineNotice>}
    {brief.availability === 'disabled' && <p className={s.secondary}>仍可查看原作。</p>}
    {brief.availability === 'enabled' && <>
      {expressionOnly && <p className={s.secondary}>只借表达</p>}
      {target && !lead && <p className={s.secondary} role="status">这条借法当前无法核对。可查看其余可用研究和原作。</p>}
      {lead && leadBlock && <section className={s.block}>
        <h4>{label(borrowKinds, lead.asset?.kind ?? leadBlock.slot, '借法')}</h4>
        <ExpressionDetail fragment={lead}/>
        {renderEvidence(lead.refs, 'lead', lead.asset?.origin === 'reuse_deep' ? '核对原作' : '核对依据', true)}
        {renderTake(leadBlock, lead)}
      </section>}
      {!expressionOnly && originalTask && <section className={s.originalTask}>
        <h4>{originalTask.disposition === 'hold' ? '原题暂缓' : '原题'}</h4>
        <p className={s.decision}>{originalTask.decision}</p>
        <TaskContent task={originalTask} evidence={renderEvidence(originalTask.refs, 'original', '核对依据')}/>
      </section>}
      <div className={s.blocks}>{visibleBlocks?.map(block => <section className={s.block} key={block.slot}>
        <h4>{blockTitles[block.slot]}</h4>
        {stateLabels[block.state] && <p className={s.secondary}>
          {block.slot === 'readers' && block.state === 'not_run' ? '暂无评论综述，原话与经历可在下方「读者补充材料」中查找' : stateLabels[block.state]}。
        </p>}
        {block.updatedAt && <p className={s.secondary}>更新于 <Moment at={block.updatedAt}/></p>}
        {block.gaps && <Gaps values={block.reason ? [block.reason, ...block.gaps] : block.gaps}/>}
        {block.state !== 'unavailable' && block.fragments?.map((fragment, i) => {
          if (fragment === lead) return null;
          const takeable = canTake(block, fragment);
          const proofLabel = takeable && fragment.asset?.origin === 'reuse_deep' ? '核对原作'
            : block.slot === 'readers' && fragment.kind === 'reader_report' ? '看读者原话' : '核对依据';
          return <div className={s.fragment} key={fragment.key}>
            {takeable && fragment.asset && <h5>{label(borrowKinds, fragment.asset.kind, '表达')}</h5>}
            {takeable ? <ExpressionDetail fragment={fragment}/> : <p>{fragment.text}</p>}
            <p className={s.secondary}>{label(claimLabels, fragment.kind, '研究表述')}{fragment.use && ' · ' + fragment.use}</p>
            {renderEvidence(fragment.refs, block.slot + '-' + i, proofLabel)}
            {takeable && renderTake(block, fragment)}
          </div>;
        })}
      </section>)}</div>
      {!verifying && !query.isFetching && (progress ? <ResearchProgress progress={progress} expressionOnly={expressionOnly}/>
        : brief.nomination && <p className={s.secondary}>已登记研究</p>)}
      {!expressionOnly && <section className={s.tasks}>
        <h4>评论中的独立选题</h4>
        {brief.taskCoverage === 'partial' && <p className={s.secondary}>已找到部分线索，其余材料待核。</p>}
        {independentTasks === null && <p className={s.secondary}>独立选题范围待核。</p>}
        {independentTasks?.length === 0 && brief.taskCoverage === 'complete' &&
          <p className={s.secondary}>这批材料已核对，暂未发现独立选题。</p>}
        {independentTasks?.map((task, i) => <details key={task.ref} className={s.task} open={i < 2}
          onToggle={event => { if (!event.currentTarget.open && active && event.currentTarget.contains(active.trigger)) close(true); }}>
          <summary>{task.disposition === 'hold' && '暂缓 · '}{task.decision}</summary>
          <TaskContent task={task} evidence={renderEvidence(task.refs, 'task-' + i, '核对原话')}/>
        </details>)}
      </section>}
      {!expressionOnly && brief.coverage && <Coverage coverage={brief.coverage}/>}
      <Changes brief={brief}/>
      {brief.revision && <p className={s.secondary}>研究版本 <span className={s.version}>{brief.revision}</span></p>}
    </>}
  </>;
}
