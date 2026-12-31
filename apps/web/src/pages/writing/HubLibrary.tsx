import { useHubReaders } from './hubData';
import { useEffect, useState } from 'react';
import { useInfiniteQuery, useMutation, useQueryClient } from '@tanstack/react-query';
import { bookmark, page, type Note } from '../insights/api';
import { bookmarkMaterial, type ReaderMaterial } from '../insights/materialsApi';
import { queryOf } from '../insights/model';
import { fromQuote, fromWork } from './library/candidate';
import { sourceKey, type Picked } from './api';
import { useHubPlans, useProfile, useWriteFrom, type Scope } from './hubData';
import { HubDialog, HubSearch, Thumb } from './HubShared';
import { HubSource } from './HubSource';
import { StudioIcon } from './StudioIcon';
import s from './WritingHub.module.css';

const filters = ['全部','读者原话','原作与表达','已收藏'] as const;
type Filter = typeof filters[number];
type Card = {
  id: string; text: string; title: string; label: string; profile: string; saved: boolean; context?: string | null;
  item: Picked | null; reader?: ReaderMaterial; work?: Note;
};

function useDelayedText(text: string) {
  const [query,setQuery] = useState(text);
  useEffect(() => {
    const timer = setTimeout(() => setQuery(text.trim()),250);
    return () => clearTimeout(timer);
  }, [text]);
  return query;
}

function workCard(work: Note, domain: string): Card {
  const pick = fromWork(work,domain);
  const title = work.title || '标题待补';
  return {
    id: work.ref, text: title, title, label:'原作参考', profile: work.ref, saved: work.bookmarked, work,
    item: pick ? { source: pick.material.source, label: title, domain: work.domain, pin: pick.pin,
      expressionOnly: pick.material.usage === 'reference_only' } : null,
  };
}

function readerCards(reader: ReaderMaterial): Card[] {
  return reader.quotes.map(quote => {
    const { material } = fromQuote(reader,quote);
    const label = reader.counter || quote.citation?.role === 'counter' ? '反例' :
      quote.citation?.role === 'limit' ? '边界' : quote.turn ? '转折' :
      quote.condition ? '条件' : quote.action ? '做法' : quote.scene ? '情境' : '读者原话';
    return {
      id: sourceKey(material.source), text: quote.text, label, title: reader.workTitle?.trim() || '',
      profile: reader.profile, saved: reader.bookmarked, context: quote.context || reader.statement, reader,
      item: { source: material.source, label: quote.text, expressionOnly: material.usage === 'reference_only', domain: reader.domain },
    };
  });
}

export function HubLibrary({ scope }: { scope: Scope }) {
  const [text, change] = useState('');
  const [filter, select] = useState<Filter>('全部');
  const saved = filter === '已收藏';
  const q = useDelayedText(text);
  const { domain, memberRef } = scope;
  const voices = useHubReaders(scope,q,saved,filter !== '原作与表达');
  const works = useInfiniteQuery({
    queryKey: ['writing',memberRef,'hub-work',domain,q,saved], retry: false,
    initialPageParam: null as string | null, gcTime: 0, enabled: filter !== '读者原话',
    queryFn: ({signal,pageParam}) => page(queryOf(new URLSearchParams({
      q, view: 'peers', featured: 'false', bookmarked: String(saved),
    }),domain),pageParam,signal),
    getNextPageParam: data => data.next,
  });
  const quotes = filter === '原作与表达' ? [] : voices.data?.pages.flatMap(p => p.items.flatMap(readerCards)) ?? [];
  const originals = filter === '读者原话' ? [] : works.data?.pages.flatMap(p => p.notes.map(note => workCard(note,domain))) ?? [];
  const cards: Card[] = [];
  for (let i = 0; i < Math.max(Math.ceil(quotes.length / 3), originals.length); i++) {
    cards.push(...quotes.slice(i * 3, i * 3 + 3));
    const work = originals[i];
    if (work) cards.push(work);
  }
  const pending = voices.isLoading || works.isLoading;
  return <><div className={s.head}><h1>素材库</h1><HubSearch label="搜索标题、原话和素材" value={text} change={change} /></div>
    <div className={s.tabs}>{filters.map(name =>
      <button key={name} className={name === filter ? s.sel : ''} aria-pressed={name === filter} onClick={() => select(name)}>{name}</button>)}</div>
    <div className={s.shelf}>
      {cards.map(card => <LibraryCard scope={scope} key={card.id} card={card} />)}
      {!cards.length && <p className={s.empty}>{pending ? '正在读取素材…' : voices.isError || works.isError ? '部分素材暂时不可用' : '没有匹配素材'}</p>}
    </div>
    <div className={s.end}>
      {filter !== '原作与表达' && (voices.hasNextPage || voices.isError) && <button className={s.btn} disabled={voices.isFetching}
        onClick={() => voices.isError ? void voices.refetch() : void voices.fetchNextPage()}>{voices.isError ? '重新读取原话' : '更多原话'}</button>}
      {filter !== '读者原话' && (works.hasNextPage || works.isError) && <button className={s.btn} disabled={works.isFetching}
        onClick={() => works.isError ? void works.refetch() : void works.fetchNextPage()}>{works.isError ? '重新读取原作' : '更多原作'}</button>}
    </div>
  </>;
}

function LibraryCard({ card, scope }: { card: Card; scope: Scope }) {
  const [dialog, show] = useState<'source'|'draft'>();
  const close = () => show(undefined);
  const client = useQueryClient();
  const source = useProfile(scope, card.reader ? card.profile : null);
  const save = useMutation({
    mutationFn: () => card.reader ? bookmarkMaterial(card.reader) : bookmark(card.profile,!card.saved),
    onSuccess: () => client.invalidateQueries({
      queryKey: ['writing',scope.memberRef,card.reader ? 'hub-reader' : 'hub-work',scope.domain],
    }),
  });
  const action = card.saved ? '取消收藏' : '收藏素材';
  const title = card.title || source.data?.title?.trim() || '';
  const excerpt = source.data?.body?.trim().split('\n')[0]?.slice(0,42);
  return <article className={s.mat}>
    <div className={s.between}>
      <small className={s.badge + (card.reader ? ' ' + s.red : '')}>{card.label}</small>
      <button className={s.icon + (card.saved ? ' ' + s.bookmarked : '')} disabled={save.isPending} aria-pressed={card.saved}
        aria-label={action} title={action} onClick={() => save.mutate()}><StudioIcon name="book" /></button>
    </div>
    <p>{card.reader ? '“' + card.text + '”' : card.text}</p>
    <button className={s.src} onClick={() => show('source')}>
      <Thumb src={card.work?.cover || source.data?.cover || source.data?.images[0]} />
      <span><small>{card.reader ? '来自评论' : '查看原作'} <StudioIcon name="link" /></small><strong>{title || (excerpt && '原文节选 · ' + excerpt) || '标题待补'}</strong></span>
    </button>
    <div className={s.between + ' ' + s.ops}>
      <button className={s.text} onClick={() => show('source')}>看出处</button>
      {card.item ? <button className={s.text} onClick={() => show('draft')}>用于写作 <StudioIcon name="arrow" /></button> : <small>仅可回看</small>}
    </div>
    {save.isError && <small role="alert">收藏未更新，请重试。</small>}
    {dialog === 'source' && <HubSource scope={scope} profile={card.profile} text={card.text} reader={!!card.reader} context={card.context} close={close}>
      <button disabled={save.isPending} className={s.btn} onClick={() => save.mutate()}><StudioIcon name="book" />{action}</button>
      {save.isError && <small role="alert">收藏未更新，请重试。</small>}
    </HubSource>}
    {dialog === 'draft' && card.item && <PickDraft scope={scope} item={card.item} title={title} close={close} />}
  </article>;
}

export function PickDraft({ scope, item, title, close }: { scope: Scope; item: Picked; title: string; close: () => void }) {
  const plans = useHubPlans(scope);
  const write = useWriteFrom(scope);
  return <HubDialog title="选一篇草稿" close={close} busy={write.busy}>
    <button className={s.btn + ' ' + s.full} disabled={write.busy}
      onClick={() => write.launch({ title, picks: [item] })}><StudioIcon name="plus" /> 从这份素材新建草稿</button>
    {item.expressionOnly && <p className={s.hint}>这份素材只借表达。</p>}
    {write.error && <p role="alert" className={s.error}>{write.error}</p>}
    {plans.data?.pages.flatMap(p => p.items).map(plan =>
      <button className={s.choose} key={plan.plan_ref} disabled={write.busy}
        onClick={() => write.launch({ title, target: plan.plan_ref, picks: [item] })}>
        <span>{plan.title || '未命名写案'}</span><StudioIcon name="arrow" />
      </button>)}
    {plans.isError && <button className={s.text} onClick={() => void plans.refetch()}>重新读取</button>}
    {plans.hasNextPage && <button className={s.quiet} onClick={() => void plans.fetchNextPage()}>更多写案</button>}
  </HubDialog>;
}
