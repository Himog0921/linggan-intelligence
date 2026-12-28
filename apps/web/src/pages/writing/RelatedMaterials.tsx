import { useState } from 'react';
import { useInfiniteQuery } from '@tanstack/react-query';
import { ActionButton } from '../../shared/ActionButton';
import { InlineNotice } from '../../shared/InlineNotice';
import { page as readWorks, type Note } from '../insights/api';
import { borrowPreview, queryOf } from '../insights/model';
import { readMaterialPage, supportsQuote, type ReaderMaterial } from '../insights/materialsApi';
import { pickKey, type ExpressionRef, type Material, type Plan, type Resolved } from './api';
import { materialLabel, slotLabel } from './presentation';
import styles from './Writing.module.css';

export type Candidate = { material: Material; source?: Resolved; pin?: ExpressionRef; historical?: boolean };

function candidateLabel(candidate: Candidate) {
  return candidate.source?.title || materialLabel(candidate.material);
}

function fromQuote(item: ReaderMaterial, quote: ReaderMaterial['quotes'][number]): Candidate {
  const matches = item.uses.filter(use => supportsQuote(use, quote.ref));
  const use = matches.find(value => value.editorialUse);
  const material: Material = {
    id: quote.ref,
    usage: item.counter ? 'reference_only' : 'candidate',
    source: { kind: 'reader_quote', material_ref: item.ref, revision_ref: item.revision, evidence_ref: quote.ref },
  };
  return {
    material,
    source: {
      material_id: quote.ref, state: 'available', profile_ref: item.profile, title: item.workTitle,
      text: quote.text, context: quote.context, expression_only: item.counter,
      editorial_use: use?.editorialUse,
      limits: use ? use.limits : matches.find(value => value.limits)?.limits,
    },
  };
}

function fromWork(note: Note, domain: string): Candidate | null {
  const summary = note.workSummary;
  if (summary && summary.allowedUse !== 'content' && summary.allowedUse !== 'expression_only'
      && !(note.own && summary.allowedUse === 'review_only')) return null;
  const preview = borrowPreview(summary);
  const reference = note.own || note.domain !== domain || summary?.allowedUse === 'expression_only';
  return {
    material: { id: note.ref, usage: reference ? 'reference_only' : 'candidate',
      source: { kind: 'work', profile_ref: note.ref, evaluation_ref: note.evaluation } },
    source: { material_id: note.ref, state: 'available', profile_ref: note.ref, title: note.title, text: null, context: null,
      editorial_use: preview?.shortAction, expression_only: reference },
    pin: preview ? { revision_ref: preview.revision, fragment_key: preview.fragment } : undefined,
  };
}

export function CandidateSummary({ candidate }: { candidate: Candidate }) {
  const { material, source, historical } = candidate;
  if (source?.state === 'unavailable') return <p>关联内容已隐藏。</p>;
  const reference = material.usage === 'reference_only' || source?.expression_only;
  return <>
    <p><strong>{candidateLabel(candidate)}</strong>{material.slot && ' · ' + slotLabel[material.slot]}{reference && ' · 只作参考'}</p>
    {historical && <p>同一片段有新修订。确认替换后会核对该修订的内容及使用限制。</p>}
    {source?.text && !reference && <blockquote className={styles.quote}>{source.text}</blockquote>}
    {source?.editorial_use && <p>{source.editorial_use}</p>}
    {source?.limits && <p className={styles.status}>{source.limits}</p>}
  </>;
}

export function RelatedMaterials({ plan, onPick, replacing }: {
  plan: Plan; onPick: (candidate: Candidate) => void; replacing?: Material;
}) {
  const [mode, setMode] = useState<'bookmarks' | 'all' | null>(replacing ? 'bookmarks' : null);
  const [kind, setKind] = useState<'quotes' | 'works'>(replacing?.source.kind === 'work' ? 'works' : 'quotes');
  const bookmarks = mode === 'bookmarks';
  const query = useInfiniteQuery({
    queryKey: ['writing-related', plan.plan_ref, plan.domain_ref, mode, kind],
    queryFn: async ({ signal, pageParam }) => {
      if (kind === 'quotes') {
        const result = await readMaterialPage({ domain: plan.domain_ref },
          { field: '', q: '', counter: false, bookmarked: bookmarks }, pageParam, signal);
        return { next: result.next, items: result.items.flatMap(item => item.quotes.map(quote => fromQuote(item, quote))) };
      }
      const query = new URLSearchParams({ view: 'all', featured: 'false' });
      if (bookmarks) query.set('bookmarked', 'true');
      const result = await readWorks(queryOf(query, plan.domain_ref), pageParam, signal);
      return { next: result.next, items: result.notes.flatMap(note => fromWork(note, plan.domain_ref) ?? []) };
    },
    initialPageParam: null as string | null, getNextPageParam: page => page.next,
    enabled: mode !== null, gcTime: 0, retry: false,
  });
  if (!replacing && plan.document.materials.length >= 64) return null;
  const candidates = query.data?.pages.flatMap(page => page.items) ?? [];
  const slot = replacing?.slot ?? null;
  const available = candidates.filter(candidate => !plan.document.materials.some(material =>
    pickKey(material.source, plan.expression_pins?.find(pin => pin.material_id === material.id), material.slot)
      === pickKey(candidate.material.source, candidate.pin, slot)));
  return <section aria-label="浏览候选素材">
    <div className={styles.actions}>
      <ActionButton size="compact" aria-pressed={mode === 'bookmarks'} onClick={() => setMode('bookmarks')}>已收藏的材料</ActionButton>
      <ActionButton size="compact" aria-pressed={mode === 'all'} onClick={() => setMode('all')}>全部可用材料</ActionButton>
    </div>
    {mode && <>
      <div className={styles.actions}>
        <ActionButton size="compact" aria-pressed={kind === 'quotes'} onClick={() => setKind('quotes')}>读者材料</ActionButton>
        <ActionButton size="compact" aria-pressed={kind === 'works'} onClick={() => setKind('works')}>作品与写法</ActionButton>
      </div>
      {query.isPending && <p role="status">正在核对可用材料…</p>}
      {query.isError && <InlineNotice action={<ActionButton size="compact" onClick={() => {
        if (query.isFetchNextPageError) void query.fetchNextPage();
        else void query.refetch();
      }}>重试</ActionButton>}>暂时无法读取材料。</InlineNotice>}
      {query.isSuccess && available.length === 0 && !query.hasNextPage && (bookmarks
        ? <p>收藏中暂无可选{kind === 'quotes' ? '读者材料' : '作品与写法'}。
          <ActionButton size="compact" onClick={() => setMode('all')}>浏览全部{kind === 'quotes' ? '读者材料' : '作品与写法'}</ActionButton>
        </p>
        : <p>这里暂无可选材料。</p>)}
      <ul className={styles.materialList}>{available.map(candidate => <li className={styles.card} key={candidate.material.id}>
        <CandidateSummary candidate={candidate}/>
        <ActionButton size="compact" onClick={() => onPick(candidate)}>{replacing ? '比较这项材料' : '加入备选'}</ActionButton>
      </li>)}</ul>
      {query.hasNextPage && !query.isFetchNextPageError && <ActionButton size="compact" busy={query.isFetchingNextPage}
        onClick={() => void query.fetchNextPage()}>查看更多材料</ActionButton>}
    </>}
  </section>;
}
