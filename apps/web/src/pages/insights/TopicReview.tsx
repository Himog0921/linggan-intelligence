import { useId, useLayoutEffect, useRef, useState } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { ActionButton } from '../../shared/ActionButton';
import { ActionFeedback } from '../../shared/ActionFeedback';
import { InlineNotice } from '../../shared/InlineNotice';
import { SelectField } from '../../shared/SelectField';
import { failure, status } from './api';
import { label, quantity } from './model';
import { Moment } from './Notes';
import { TopicCount, TopicMaterials, TopicSamples } from './TopicMaterials';
import { TopicQuestions } from './TopicQuestions';
import { TopicSelection } from './TopicSelection';
import { feedbackKinds, readTopic, sendTopicFeedback, topicCanStart, type FeedbackKind, type TopicDetail, type TopicSummary } from './topicsApi';
import s from './TopicBrowser.module.css';

type EvidenceFilter = 'all' | 'counter' | 'multi' | 'discussion';

const states = { candidate: '候选选题', formal: '正式选题', archived: '已归档' };
const dispositions = { attach: '归入现有讲法', add_angle: '增加讲法', propose: '另立候选', hold: '暂缓' };
const pathGaps = {
  two_eligible_works: '至少两篇符合条件的外部价值作品',
  two_distinct_authors: '至少两位不同作者',
  three_direct_statements: '至少三条直接相关的读者发言',
  high_discussion_required: '作品主档需为平台高评',
  review_required: '需完成评论抽检',
  hundred_verified_comments: '单篇已核有效评论需满 100 条',
  five_same_pain_statements: '同篇同痛点需至少五条合格发言',
  duplicate_text_needs_review: '不同人发布的相同文字有待核对',
};

export function TopicStatus({ topic }: { topic: TopicSummary }) {
  return <div className={s.toolbar}>
    <span className={s.badge} data-state={topic.status}>{states[topic.status]}</span>
    {topic.leadSource && <span className={s.muted}>{topic.leadSource === 'reader' ? '评论独立发现' : '原作选题'}</span>}
    {topic.status !== 'archived' && <strong className={s.muted}>
      {topic.onHold ? '证据待补 · 暂缓动笔' : topic.status === 'candidate' ? '可选讲法起笔 · 证据仍待补充' : '可选讲法起笔'}
    </strong>}
  </div>;
}

type TopicReviewProps = {
  topic: TopicDetail; member: string; focused: boolean;
  mark: () => void; marking: boolean; notice: string | null;
  openSource: (profile: string) => void; openTopic: (topic: string) => void;
  onLost: (error: Error) => void; refresh: () => void;
};

export function TopicReview({ topic, member, focused, mark, marking, notice, openSource, openTopic, onLost, refresh }: TopicReviewProps) {
  const title = useRef<HTMLHeadingElement>(null);
  const counter = topic.evidence.find(item => item.role === 'counter' && item.quote);
  const sources = useRef<HTMLHeadingElement>(null);
  const [filter, setFilter] = useState<EvidenceFilter>('all');
  const [expanded, setExpanded] = useState(false);
  function filterEvidence(value: EvidenceFilter) {
    setFilter(value);
    setExpanded(true);
    sources.current?.focus();
  }
  const id = useId();
  useLayoutEffect(() => { if (focused) title.current?.focus(); }, [focused]);
  return <article className={s.detail}>
    <header className={s.hero}>
      <TopicStatus topic={topic}/>
      <div className={s.heroTitle}>
        <h2 ref={title} tabIndex={-1}>{topic.decision}</h2>
        <ActionButton variant="outline" aria-pressed={topic.bookmarked} busy={marking} onClick={mark}>
          {topic.bookmarked ? '取消收藏选题' : '收藏选题'}
        </ActionButton>
      </div>
      {!expanded && counter?.quote && <p>反例 · <q>{counter.quote}</q></p>}
      <dl className={s.facts}>
        <div><dt>读者</dt><dd>{topic.reader}</dd></div>
        <div><dt>情境</dt><dd>{topic.scene}</dd></div>
        <div><dt>可回答范围</dt><dd>{topic.scope}</dd></div>
        {topic.themes.length > 0 && <div><dt>关联主题</dt><dd>{topic.themes.map(theme => theme.name).join('、')}</dd></div>}
      </dl>
      {notice && <InlineNotice>{notice}</InlineNotice>}
    </header>
    <TopicSelection topic={topic} member={member} openSource={openSource} onLost={onLost}/>
    <TopicSources preview={!focused} topic={topic} member={member} openSource={openSource} onLost={onLost} refresh={refresh}
      expanded={expanded} setExpanded={setExpanded} filter={filter} setFilter={setFilter} heading={sources}/>
    {!!topic.changes.length && <section className={s.panel}>
      <h3>选题依据变化</h3>
      <ul className={s.stackList}>{topic.changes.map(change => <li key={change.task}>
        {change.before && <p><strong>原来</strong> · {change.before}</p>}
        {change.after && <p><strong>现在</strong> · {change.after}</p>}
        <p><strong>原因</strong> · {change.reason}</p>
        {change.kept && <p>仍可用的依据可继续回查。</p>}
        {change.gap === 'source_unavailable' && <p className={s.muted}>缺口 · 部分来源已不可用</p>}
        {change.actions.includes('refresh') && <ActionButton size="compact" onClick={refresh}>刷新选题依据</ActionButton>}
      </li>)}</ul>
    </section>}
    <div className={s.reviewGrid}>
      <section className={s.panel} aria-labelledby={id + '-angles'}>
        <h3 id={id + '-angles'}>讲法与归题</h3>
        {!topic.angles.length ? <p className={s.muted}>暂无可查看的讲法。</p> : <ul className={s.stackList}>
          {topic.angles.map(angle => {
            const title = angle.action || angle.editorialUse ||
              (angle.decision !== topic.decision ? angle.decision : angle.reason);
            return <li key={angle.ref}>
              <span className={s.badge}>{dispositions[angle.disposition]}</span>
              {title ? <h4 className={s.angleTitle}>{title}</h4> : <p className={s.muted}>讲法细节待核。</p>}
              {angle.reason && angle.reason !== title && <p className={s.muted}>{angle.reason}</p>}
              {angle.editorialUse && angle.editorialUse !== title && <p>可用在 · {angle.editorialUse}</p>}
              {angle.limits?.map((limit, index) => <p key={index}>使用限制 · {limit}</p>)}
              {angle.nextCheck && <p>复看条件 · {angle.nextCheck}</p>}
              {angle.recordedAt && <p className={s.muted}>记录 <Moment at={angle.recordedAt}/></p>}
              {angle.profile && <ActionButton size="compact" variant="quiet"
                onClick={() => openSource(angle.profile!)}>查看讲法来源</ActionButton>}
            </li>;
          })}
        </ul>}
      </section>
      <section className={s.panel} aria-labelledby={id + '-paths'}>
        <h3 id={id + '-paths'}>升格依据</h3>
        <p className={s.muted}>满足任一路径可升为正式选题。{topicCanStart(topic) && '候选也可先写。'}发言数与人数分别统计。</p>
        <div className={s.pathStack}>
          {topic.paths.map(path => <Path key={path.kind} path={path}
            showEvidence={() => filterEvidence(path.kind)} openSource={openSource}/>)}
          {!topic.paths.length && <p className={s.muted}>升格条件有待核对。</p>}
        </div>
      </section>
    </div>
    <TopicQuestions member={member} topic={topic} openSource={openSource} openTopic={openTopic} onLost={onLost} refresh={refresh}/>
    <TopicFeedback topic={topic} onLost={onLost} refresh={refresh}/>
  </article>;
}

function Path({ path, showEvidence, openSource }: {
  path: TopicDetail['paths'][number]; showEvidence: () => void; openSource: (profile: string) => void;
}) {
  const discussion = path.kind === 'discussion';
  const points: [string, number | null, number?][] = discussion
    ? [['单篇已核有效评论', path.verifiedComments, 100], ['合格读者发言', path.statements, 5], ['可辨人数', path.people]]
    : [['合规作品', path.works, 2], ['不同作者', path.authors, 2], ['相关读者发言', path.statements, 3], ['可辨人数', path.people]];
  return <article className={s.path}>
    <div className={s.pathHeading}>
      <h4>{discussion ? '单篇高讨论' : '多作品验证'}</h4>
      <span className={s.badge} data-state={path.qualified ? 'formal' : 'candidate'}>
        {path.qualified ? '达标' : '未达标'}
      </span>
    </div>
    <dl className={s.pathMetrics}>
      {points.map(([name, value, target]) => <div key={name}>
        <dt>{name}</dt><dd>{value === null ? '待核' : quantity(String(value), true)}{target && <small> / {target}</small>}</dd>
      </div>)}
    </dl>
    <Gaps gaps={path.gaps}/>
    {path.evidenceRefs.length > 0 && <ActionButton size="compact" variant="quiet" onClick={showEvidence}>
      {discussion ? '回查高讨论依据' : '回查多作品依据'}
    </ActionButton>}
    {discussion && path.samples.length > 1 && <details className={s.subsection}>
      <summary>比较高讨论样本</summary>
      <ul className={s.stackList}>{path.samples.map((sample, i) => <li key={sample.profile ?? i}>
        <p>已核有效评论 {sample.verifiedComments === null ? '待核' : quantity(String(sample.verifiedComments), true)}
          {' · '}合格读者发言 {sample.statements === null ? '待核' : quantity(String(sample.statements), true)}</p>
        <Gaps gaps={sample.gaps}/>
        {sample.profile && <ActionButton size="compact" variant="quiet" onClick={() => openSource(sample.profile!)}>
          查看样本原作
        </ActionButton>}
      </li>)}</ul>
    </details>}
  </article>;
}

function Gaps({ gaps }: { gaps: string[] }) {
  return gaps.length > 0 && <ul className={s.gaps}>
    {[...new Set(gaps.map(gap => label(pathGaps, gap, '有条件待核对')))].map(gap => <li key={gap}>{gap}</li>)}
  </ul>;
}

type SourceProps = Pick<TopicReviewProps, 'topic' | 'member' | 'openSource' | 'onLost' | 'refresh'> & {
  preview: boolean; expanded: boolean; setExpanded: (value: boolean) => void;
  filter: EvidenceFilter; setFilter: (filter: EvidenceFilter) => void;
  heading: React.RefObject<HTMLHeadingElement | null>;
};

function TopicSources({ preview, topic, member, openSource, onLost, refresh, expanded, setExpanded, filter, setFilter, heading }: SourceProps) {
  const id = useId();
  const query = useQuery({
    queryKey: ['insights', 'topics', member, topic.domain, 'evidence', topic.ref, topic.revision],
    queryFn: ({ signal }) => readTopic(topic.ref, topic.domain, signal, true),
    enabled: expanded, retry: false, gcTime: 0, networkMode: 'always', refetchInterval: expanded ? 60000 : false,
  });
  const { data, error } = query;
  const mismatch = data && data.revision !== topic.revision;
  useLayoutEffect(() => { if (error && status(error) === 401) onLost(error); }, [error, onLost]);
  useLayoutEffect(() => { if (mismatch) refresh(); }, [mismatch, refresh]);
  const checking = query.isFetching || mismatch;
  const evidence = query.isSuccess && !checking ? data?.evidence ?? null : null;
  const hasCounter = evidence?.some(item => item.role === 'counter') ?? false;
  const activeFilter = evidence && !hasCounter && filter === 'counter' ? 'all' : filter;
  useLayoutEffect(() => {
    if (activeFilter !== filter) setFilter(activeFilter);
  }, [activeFilter, filter, setFilter]);
  const included = data?.paths.find(path => path.kind === activeFilter)?.evidenceRefs;
  const items = evidence?.filter(item => {
    if (activeFilter === 'counter') return item.role === 'counter';
    return activeFilter === 'all' || included?.includes(item.ref);
  });

  return <section className={s.panel} aria-labelledby={id + '-label'}>
    <div className={s.sectionHeading}>
      <h3 ref={heading} tabIndex={-1} id={id + '-label'}>证据与反例</h3>
      <ActionButton size="compact" aria-expanded={expanded} aria-controls={id}
        onClick={() => setExpanded(!expanded)}>{expanded ? '收起证据' : '回查证据'}</ActionButton>
    </div>
    {expanded ? evidence && <TopicCount items={evidence}/> :
      !error && !mismatch && <>
        <TopicCount items={data?.evidence ?? topic.evidence}/>
        {preview && <TopicSamples items={data?.evidence ?? topic.evidence} openSource={openSource}/>}
      </>}
    <div id={id} hidden={!expanded}>
      {expanded && <>
        {(query.isPending || checking) && <p className={s.muted} role="status">正在核对当前可用证据…</p>}
        {query.isError && <InlineNotice action={<ActionButton size="compact" onClick={() => void query.refetch()}>
          重新核对证据
        </ActionButton>}>{failure(query.error)}</InlineNotice>}
        {items && <>
          <div className={s.toolbar}>
            {activeFilter !== 'all' && <ActionButton size="compact" onClick={() => setFilter('all')}>查看全部证据</ActionButton>}
            {hasCounter && <ActionButton size="compact" variant={activeFilter === 'counter' ? 'ink' : 'outline'} aria-pressed={activeFilter === 'counter'}
              onClick={() => setFilter(activeFilter === 'counter' ? 'all' : 'counter')}>只看反例</ActionButton>}
          </div>
          {activeFilter === 'multi' && <p className={s.muted}>当前查看多作品验证依据。</p>}
          {activeFilter === 'discussion' && <p className={s.muted}>当前查看单篇高讨论依据。</p>}
          {items.length ? <TopicMaterials items={items} topic={topic} member={member} openSource={openSource}/> : <p className={s.muted}>当前没有可回查的证据。</p>}
        </>}
      </>}
    </div>
  </section>;
}

function TopicFeedback({ topic, onLost, refresh }: Pick<TopicReviewProps, 'topic' | 'onLost' | 'refresh'>) {
  const [kind, setKind] = useState<FeedbackKind>('misassigned');
  const [reason, setReason] = useState('');
  const id = useId();
  const feedback = useMutation({
    mutationFn: (input: { topic: TopicDetail; kind: FeedbackKind; reason: string }) =>
      sendTopicFeedback(input.topic, input.kind, input.reason),
    networkMode: 'always',
    onSuccess: () => { setReason(''); refresh(); },
    onError: error => {
      const code = status(error);
      if (code === 401 || code === 403 || code === 404) onLost(error);
      else if (code === 409) refresh();
    },
  });
  const code = status(feedback.error);
  const blocked = code === 409 && feedback.variables?.topic.revision === topic.revision;
  return <details className={s.panel}>
    <summary>反馈选题问题</summary>
    <form className={s.form} onSubmit={event => {
      event.preventDefault();
      if (reason.trim() && !feedback.isPending && !blocked) feedback.mutate({ topic, kind, reason: reason.trim() });
    }}>
      <div className={s.formField}>
        <label>问题类型
          <SelectField label="问题类型" options={feedbackKinds} value={kind}
            disabled={feedback.isPending} onChange={setKind}/>
        </label>
      </div>
      <div className={s.formField}><label htmlFor={id}>具体说明</label>
        <textarea id={id} value={reason} required maxLength={1000} disabled={feedback.isPending}
          onChange={event => setReason(event.target.value)} placeholder="指出需要核对的人物、情境或讲法"/>
      </div>
      <ActionButton variant="ink" type="submit" busy={feedback.isPending} disabled={!reason.trim() || blocked}>提交反馈</ActionButton>
      {feedback.isSuccess && <ActionFeedback state="applied" requestRef={feedback.data}>已记录选题反馈。</ActionFeedback>}
      {feedback.isError && <ActionFeedback state={code ? 'rejected' : 'unconfirmed'}>
        {code ? failure(feedback.error) : '提交结果未确认。保留原说明再次提交可核对回执。'}
      </ActionFeedback>}
    </form>
    {!!topic.feedback?.length && <section>
      <h4>当前版本收到的反馈</h4>
      <ul className={s.stackList}>{topic.feedback.map((item, index) => <li key={index}>
        <strong>{feedbackKinds.find(kind => kind.value === item.kind)?.label}</strong>
        <p>{item.reason}</p>
        <p className={s.muted}><Moment at={item.at}/></p>
      </li>)}</ul>
    </section>}
  </details>;
}
