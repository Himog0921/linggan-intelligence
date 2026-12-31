import { useEffect, useRef, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { formatCountBoundary, humanMoment } from '../../shared/formatting';
import { detail, type Detail } from '../insights/api';
import { inspectDraft } from '../workbench/review/inspectDraft';
import { fromWork } from './library/candidate';
import { issue, type Library } from './library/useLibrary';
import type { LibraryItem } from './library/model';
import { StudioIcon } from './StudioIcon';
import s from './StudioLab.module.css';

type Reply = { id:string; quote:string; occurred:string };
type Trial = { profile:string; title:string; replies:Reply[] };

// Require an instant with a time zone. observedAt measures collection, not speech.
function timestamp(raw?: string | null) {
  if (!raw || !/^\d{4}-\d\d-\d\d[T ]\d\d:\d\d.*(?:Z|[+-]\d\d(?::?\d\d)?)$/i.test(raw)) return NaN;
  return Date.parse(raw.replace(' ','T').replace(/([+-]\d\d)$/, '$1:00'));
}

function candidates(rows: LibraryItem[], domain: string) {
  const works = new Map<string,Trial>();
  for (const {reader, candidate} of rows) {
    const source = candidate?.material.source;
    if (!reader || reader.counter || reader.domain !== domain || source?.kind !== 'reader_quote') continue;
    const quote = reader.quotes.find(q => q.ref === source.evidence_ref);
    if (!quote) continue;
    const ref = quote.citation;
    if (ref && (ref.ref !== quote.ref || (ref.profile && ref.profile !== reader.profile))) continue;
    const occurred = ref ? ref.occurredAt : quote.occurredAt;
    if (!occurred || !Number.isFinite(timestamp(occurred))) continue;
    const item = works.get(reader.profile) ?? {profile:reader.profile, title:reader.workTitle || '标题待补', replies:[]};
    if (!item.replies.some(row => row.id === quote.ref)) {
      item.replies.push({id:quote.ref, quote:quote.text, occurred});
    }
    works.set(item.profile,item);
  }
  return [...works.values()];
}

function verify(note: Detail, trial: Trial, domain:string) {
  if (note.ref !== trial.profile || note.domain !== domain || note.own ||
      fromWork(note,domain)?.material.usage !== 'candidate') return '这篇作品不在可核对的同行范围内。';
  if (!note.body?.trim()) return '这篇作品暂无可核对的正文。';
  const published = timestamp(note.published);
  if (!Number.isFinite(published)) return '作品发布时间不完整，无法核对先后。';
  const replies = trial.replies.filter(row => timestamp(row.occurred) > published)
    .sort((a,b) => timestamp(a.occurred) - timestamp(b.occurred));
  if (!replies.length) return '已读留言里没有可确认在作品发布后发出的记录。';
  const findings = inspectDraft([
    {kind:'title',id:'title',text:note.title ?? ''},
    ...note.body.split(/\r?\n/).map((text,i) => ({kind:'body' as const,id:String(i),text})),
  ]);
  return { findings, replies };
}

function Case({note, trial, domain}: {note: Detail; trial: Trial; domain:string}) {
  const [open, reveal] = useState(false);
  const [index, choose] = useState(0);
  const checked = verify(note,trial,domain);
  if (typeof checked === 'string') return <p role="status">{checked} 请切换作品。</p>;
  const active = checked.findings[index];
  return <>
    <p><small>{active?.kind || '全文核对'} · {formatCountBoundary(checked.replies.length).display} 条核时留言 · 发布于 {humanMoment(note.published)}</small></p>
    {checked.findings.length > 1 && <div className={s.chips}>{checked.findings.map((finding,i) =>
      <button type="button" key={finding.code} aria-pressed={i === index} onClick={() => choose(i)}>{finding.kind}</button>)}</div>}
    {active ? <><h3>{active.question}</h3><blockquote>{active.quote}</blockquote></> :
      <h3>本地检查未提示缺口。真实留言中有遗漏的问题吗？</h3>}
    <details>
      <summary>查看标题与正文</summary>
      <p className={s.original}>{note.title}{'\n\n'}{note.body}</p>
    </details>
    <details onToggle={e => reveal(e.currentTarget.open)}>
      <summary>揭晓真实留言与判断</summary>
      {open && <>
        <p className={s.delta}>{active?.hint} 请按原话自行判断是否对应。留言来自已收录的评论材料，未覆盖完整评论区。</p>
        {checked.replies.map(row => <p key={row.id}>{row.quote}<br/>
          <small title={row.occurred}>{humanMoment(row.occurred)} · 证据编号 {row.id}</small></p>)}
      </>}
    </details>
  </>;
}

export function StudioLab({library,onClose}: {library:Library;onClose:()=>void}) {
  const modal = useRef<HTMLDialogElement>(null);
  const [selected,select] = useState('');
  const {domain, owner, role} = library.scope;
  const trials = candidates(library.items,domain);
  const trial = trials.find(t => t.profile === selected) || trials[0];
  const ref = trial?.profile;
  const query = useQuery({
    queryKey:['writing',owner,role,'lab',domain,ref], enabled:!!ref, gcTime:0, retry:false,
    queryFn:({signal}) => detail(ref!,undefined,signal,domain),
  });
  useEffect(() => {
    const dialog = modal.current!;
    dialog.showModal();
    return () => dialog.close();
  },[]);
  function change(profile:string) {
    select(profile);
    modal.current?.scrollTo?.({top:0});
  }
  return <dialog ref={modal} className={s.lab} aria-label="同行盲测 · 先看稿，再揭晓"
    onCancel={e => {e.preventDefault();onClose();}} onClick={e => {if (e.target === e.currentTarget) onClose();}}>
    <header><h2>同行盲测 · 先看稿，再揭晓</h2><button type="button" aria-label="关闭" onClick={onClose}><StudioIcon name="x"/></button></header>
    <section>
      <p>只用当前可见的标题和正文检查承诺、条件和关键信息。揭晓时只展示发稿后的同篇原话。作品若有修订，所见内容可能与首发不同。</p>
      {trial && <>
        <select aria-label="选择盲测作品" value={ref} onChange={e => change(e.target.value)}>
          {trials.map((entry,i) => <option key={entry.profile} value={entry.profile}>{i + 1} {entry.title}</option>)}
        </select>
        {query.isLoading && <p role="status">正在核对作品和发布时间…</p>}
        {query.isError && <p role="status">{issue(query.error)} <button type="button" onClick={() => void query.refetch()}>重试</button></p>}
        {query.isSuccess && <Case key={ref} note={query.data} trial={trial} domain={domain}/>}
      </>}
      {!trial && <p role="status">{library.readerLoading ? '正在读取评论材料…' : '已读原话里暂无可核对发生时间的记录。'}</p>}
      {library.readers.isError && <p>{issue(library.readers.error)}<button type="button" onClick={() => void library.readers.refetch()}>重试读取原话</button></p>}
      <footer>
        {library.readers.hasNextPage ? <button type="button" disabled={library.readers.isFetchingNextPage}
          onClick={() => void library.readers.fetchNextPage()}>{library.readers.isFetchingNextPage ? '正在读取…' : '继续读取原话'}</button> : <small>以当前已读材料为限</small>}
        {trial && trials.length > 1 && <button type="button" onClick={() => change(trials[(trials.indexOf(trial)+1)%trials.length]!.profile)}>
          下一篇 <StudioIcon name="arrow" size={13}/></button>}
      </footer>
    </section>
  </dialog>;
}
