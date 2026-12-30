import { ActionButton } from '../../shared/ActionButton';
import { EvidenceCard } from './TopicEvidence';
import { PickWritingSource } from './WritingEntry';
import { WorkMark, BorrowLine } from './WorkSemantics';
import { borrowPreview, quantity } from './model';
import { PickBorrow } from './PickBorrow';
import { useScopedWorkSummaries } from './useWorkSummaries';
import { topicCanStart, type TopicDetail, type TopicEvidence } from './topicsApi';
import s from './TopicBrowser.module.css';

// Group the display only. Each evidence record keeps its own version, context and action.
function voices(rows: TopicEvidence[]) {
  const groups = new Map<string, TopicEvidence[]>();
  for (const item of rows) {
    const quote = (item.text?.quote || item.quote)?.trim();
    const key = quote && item.profile && !item.image ? JSON.stringify([item.profile, item.role, quote]) : item.ref;
    const group = groups.get(key);
    if (group) group.push(item);
    else groups.set(key, [item]);
  }
  return [...groups.values()];
}

export function TopicSamples({ items, openSource }: {
  items: TopicEvidence[]; openSource: (profile: string) => void;
}) {
  const excerpts = voices(items.filter(item => item.role === 'support' && item.profile &&
    (item.context || item.materialRef) && (item.text?.quote || item.quote))).slice(0, 2);
  if (!excerpts.length) return null;
  return <ul className={s.samples} aria-label="读者原话预览">
    {excerpts.map(([item]) => item && <li key={item.ref}>
      <q>{item.text?.quote || item.quote}</q>
      <ActionButton size="compact" variant="quiet" onClick={() => openSource(item.profile!)}>看出处</ActionButton>
    </li>)}
  </ul>;
}

export function TopicCount({ items }: { items: TopicEvidence[] }) {
  const sources = new Set(items.flatMap(item => item.role === 'support' && item.profile ? [item.profile] : []));
  const limits = voices(items.filter(item => item.role === 'limit')).length;
  const counters = voices(items.filter(item => item.role === 'counter')).length;
  return <p className={`${s.muted} ${s.evidenceCount}`}>
    {sources.size ? '独立支持作品 ' + quantity(String(sources.size), true) + ' 篇' : '独立支持来源待核'}
    {' · 适用限制 ' + quantity(String(limits), true) + ' 条'}
    {' · 反例 ' + quantity(String(counters), true) + ' 条'}
  </p>;
}

export function TopicMaterials({ items, topic, member, openSource }: {
  items: TopicEvidence[]; topic: TopicDetail; member: string; openSource: (profile: string) => void;
}) {
  const profiles = [...new Set(items.flatMap(item => item.profile ? [item.profile] : []))];
  const summaries = useScopedWorkSummaries(topic.domain, profiles.map(key => ({ key, source_kind: 'topic_source', subject_ref: key })), member);
  const methods = profiles.filter(profile => borrowPreview(summaries.data?.get(profile)));
  const canUse = topicCanStart(topic);
  function record(item: TopicEvidence) {
    return <>
      <EvidenceCard evidence={item}/>
      {canUse && item.materialRef && item.materialRevision && item.role !== 'expression' &&
        <PickWritingSource item={{
          source: { kind: 'reader_quote', material_ref: item.materialRef, revision_ref: item.materialRevision, evidence_ref: item.ref },
          label: item.text?.quote || item.quote || '读者原话', domain: topic.domain, slot: item.role === 'support' ? 'opening' : 'contrast',
          topicHints: [{ ref: topic.ref, decision: topic.decision }],
        }} label={item.role === 'support' ? '取这句作开头' : '取这句作对照'}/>}
    </>;
  }
  function group(label: string, entries: TopicEvidence[]) {
    if (!entries.length) return null;
    const groups = new Map<string, TopicEvidence[]>();
    for (const entry of entries) {
      const key = entry.profile || entry.ref;
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key)!.push(entry);
    }
    return <section className={s.sourceSection} aria-label={label}>
      <h4>{label}</h4>
      {[...groups].map(([key, rows]) => {
        const profile = rows[0]?.profile;
        const entries = voices(rows);
        return <div key={key}>
          {profile && <div className={s.toolbar}>
            <WorkMark summary={summaries.data?.get(profile)}/>
            <ActionButton size="compact" variant="quiet" title="查看来源原作" onClick={() => openSource(profile)}>
              {entries.length > 1 ? '同一作品 · ' + entries.length + ' 条' : '回到来源作品'}
            </ActionButton>
          </div>}
          <ul className={s.sourceSet}>
            {entries.map(group => <li key={group[0]!.ref + group[0]!.role}>
              {record(group[0]!)}
              {group.length > 1 && <details>
                <summary>同句另有 {group.length - 1} 条记录</summary>
                {group.slice(1).map((item, index) => <div key={item.ref + index}>{record(item)}</div>)}
              </details>}
            </li>)}
          </ul>
        </div>;
      })}
    </section>;
  }
  const expressions = items.filter(item => item.role === 'expression');
  return <>
    {group('读者怎么说', items.filter(item => item.role === 'support' && (item.context || item.materialRef)))}
    {group('作品依据', items.filter(item => item.role === 'support' && !item.context && !item.materialRef))}
    {group('适用限制', items.filter(item => item.role === 'limit'))}
    {group('反例', items.filter(item => item.role === 'counter'))}
    {group('补充语境', items.filter(item => item.role === 'context'))}
    {(expressions.length > 0 || methods.length > 0) && <section className={s.sourceSection} aria-label="可以借的写法">
      <h4>可以借的写法</h4>
      {expressions.map(item => <EvidenceCard key={item.ref} evidence={item} openSource={openSource}/>)}
      {methods.map(profile => {
        const summary = summaries.data?.get(profile);
        return <div key={profile} className={s.toolbar}>
          <WorkMark summary={summary}/>
          <BorrowLine summary={summary} onClick={() => openSource(profile)}/>
          {canUse && <PickBorrow summary={summary} title={summary?.studyPreview.shortAction || '表达参考'} domain={topic.domain}/>}
        </div>;
      })}
    </section>}
    {summaries.isError && <ActionButton size="compact" disabled={summaries.isFetching} onClick={() => void summaries.refetch()}>重试读取作品判定与借法</ActionButton>}
  </>;
}
