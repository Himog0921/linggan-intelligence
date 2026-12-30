import { ReaderUses } from './ReaderUses';
import { EvidenceCard } from './TopicEvidence';
import { useContext, useId, useRef, useState } from 'react';
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { ActionButton } from '../../shared/ActionButton';
import { bookmark, type WorkSummary } from './api';
import { borrowPreview } from './model';
import { PickBorrow } from './PickBorrow';
import { ResearchEvidence } from './ResearchEvidence';
import { readResearchBrief } from './researchApi';
import { readMaterialPage } from './materialsApi';
import { BorrowLine, WorkBasis } from './WorkSemantics';
import { WritingEntryContext } from './writingEntryContext';
import { CurrentWriting, PickWritingSource, TakeWritingGroup, WritingEntryScope } from './WritingEntry';
import s from './WorkActions.module.css';

function SaveOriginal({ summary }: { summary: WorkSummary }) {
  const client = useQueryClient();
  const saved = summary.myState?.bookmarked;
  const save = useMutation({
    mutationFn: () => bookmark(summary.profile!, !saved),
    onSuccess: () => Promise.all([['work-summaries'], ['feed'], ['detail', summary.profile]]
      .map(path => client.invalidateQueries({ queryKey: ['insights', ...path] }))),
  });
  if (saved == null) return null;
  return <>
    <ActionButton size="compact" aria-pressed={saved} disabled={save.isPending} onClick={() => save.mutate()}>
      {saved ? '取消收藏' : '收藏原作'}
    </ActionButton>
    {save.isError && <span role="alert">收藏未更新，请重试</span>}
  </>;
}

function OriginProof({ summary, domain, member }: { summary: WorkSummary; domain: string; member: string }) {
  const id = useId();
  const [ref, select] = useState<string>();
  const [changed, setChanged] = useState(false);
  const back = useRef<HTMLButtonElement | null>(null);
  const preview = borrowPreview(summary)!;
  const profile = summary.profile!;
  const origin = summary.originDomain || domain;
  const query = useQuery({
    queryKey: ['insights', 'research-brief', member, origin, profile, summary.evaluationRef],
    queryFn: ({ signal }) => readResearchBrief(profile, summary.evaluationRef!, origin, signal),
    retry: false, gcTime: 0,
  });
  const brief = query.data;
  const block = brief?.blocks?.find(b => b.revision === preview.revision && b.state !== 'unavailable'
    && b.fragments?.some(f => f.key === preview.fragment));
  const fragment = block?.fragments?.find(f => f.key === preview.fragment);
  if (query.isPending) return <span role="status">正在核对原件…</span>;
  if (query.isError) return <ActionButton size="compact" onClick={() => void query.refetch()}>重试读取原件</ActionButton>;
  if (changed || !brief?.revision || !brief.actions.includes('view_evidence') || !fragment?.refs.length) return <p>原件或版本已变化，请重新核对作品。</p>;
  return <>
    {fragment.text !== preview.shortAction && <p>{fragment.text}</p>}
    <div className={s.row}>{fragment.refs.map((value, index) => <ActionButton key={value} size="compact"
      aria-expanded={ref === value} onClick={event => { back.current = event.currentTarget; select(value === ref ? undefined : value); }}>
      看依据{fragment.refs.length > 1 ? ' ' + (index + 1) : ''}
    </ActionButton>)}
    {preview.method && <a target="_blank" rel="noreferrer" href={'/insights/discovery?' +
      new URLSearchParams({ domain_ref: domain, method_ref: preview.method, featured: 'false', view: 'all' })}>其他作品怎样用</a>}</div>
    {ref && fragment.refs.includes(ref) && <ResearchEvidence key={ref} id={id} scope={[member, origin]} profile={profile}
      revision={brief.revision} evidence={ref} close={() => { select(undefined); back.current?.focus(); }}
      unavailable={() => setChanged(true)} openSource={note => window.open('/insights/discovery?' +
        new URLSearchParams({ domain_ref: origin, note }), '_blank', 'noopener,noreferrer')}/>}
  </>;
}

function Sentences({ member, domain, profile }: { member: string; domain: string; profile: string }) {
  const query = useInfiniteQuery({
    queryKey: ['insights', 'materials', member, domain, 'quotes', profile],
    queryFn: ({ signal, pageParam }) => readMaterialPage({ domain, profile }, { q: '', field: '', bookmarked: false, counter: false }, pageParam, signal),
    initialPageParam: null as string | null, getNextPageParam: last => last.next, retry: false, gcTime: 0,
  });
  const items = query.data?.pages.flatMap(page => page.items) ?? [];
  return <>
    {!query.isError && !query.isRefetching && <ReaderUses profile={profile} items={items}/>}
    {items.map(item => item.quotes.map(quote => <div key={item.ref + quote.ref}>
      {quote.context && <p>{quote.context}</p>}
      <q>{quote.text}</q>{' '}
      <PickWritingSource item={{ domain, label: quote.text, expressionOnly: item.counter, source: { kind: 'reader_quote', material_ref: item.ref,
        revision_ref: item.revision, evidence_ref: quote.ref } }} label="取这一句"/>
      {quote.citation?.ref === quote.ref && quote.citation.profile === profile && <details>
        <summary>核对原发言</summary>
        <EvidenceCard evidence={quote.citation} openSource={note => window.open('/insights/discovery?' +
          new URLSearchParams({ domain_ref: domain, note }), '_blank', 'noopener,noreferrer')}/>
      </details>}
    </div>))}
    {query.isError ? <ActionButton size="compact" onClick={() => void (query.isFetchNextPageError ? query.fetchNextPage() : query.refetch())}>重试读取原话</ActionButton>
      : query.isPending ? <span role="status">读取原话…</span> : !items.length ? <span>暂无可核原话</span>
      : query.hasNextPage && <ActionButton size="compact" disabled={query.isFetching} onClick={() => void query.fetchNextPage()}>更多原话</ActionButton>}
  </>;
}

export function PendingPicks() {
  const writing = useContext(WritingEntryContext);
  return writing && <TakeWritingGroup items={writing.selection.items}/>;
}

export function WorkActions({ summary, member, domain, title, showBasisMarks = true }: {
  summary: WorkSummary; member: string; domain: string; title: string; showBasisMarks?: boolean;
}) {
  const [proof, showProof] = useState(false);
  const [quotes, showQuotes] = useState(false);
  const { profile, evaluationRef, allowedUse } = summary;
  const own = summary.identity === 'own';
  const preview = borrowPreview(summary);
  const available = profile && evaluationRef && ['content', 'review_only', 'expression_only'].includes(allowedUse);
  return <div className={s.stack}>
    <WorkBasis summary={summary} showMarks={showBasisMarks}/>
    {available && <WritingEntryScope member={member} domain={domain} origin={() => ({
      search: new URLSearchParams({ domain_ref: domain, note: profile }).toString(), contentTop: 0, documentTop: 0, originalTop: 0, pages: 0,
    })}>
      <CurrentWriting/>
      {preview && <BorrowLine summary={summary}/>}
      <div className={s.row}>
        <SaveOriginal summary={summary}/>
        <PickWritingSource item={{ source: { kind: 'work', profile_ref: profile, evaluation_ref: evaluationRef },
          label: title, domain, expressionOnly: own || allowedUse !== 'content' }} label="放入原作" referenceLabel={own ? '仅作参考' : '只借表达'}/>
        {preview && <>
          <ActionButton size="compact" aria-expanded={proof} onClick={() => showProof(!proof)}>核对借法</ActionButton>
          <PickBorrow summary={summary} title={title} domain={domain}/>
        </>}
        {!own && allowedUse === 'content' && <ActionButton size="compact" aria-expanded={quotes} onClick={() => showQuotes(!quotes)}>看读者原话</ActionButton>}
      </div>
      {proof && preview && <OriginProof key={preview.revision + preview.fragment} summary={summary} domain={domain} member={member}/>}
      {quotes && !own && allowedUse === 'content' && <Sentences member={member} domain={domain} profile={profile}/>}
      <PendingPicks/>
    </WritingEntryScope>}
  </div>;
}
