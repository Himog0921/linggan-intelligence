import { useEffect, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { readTitleExamples, type Note } from '../insights/api';
import { readSelection } from '../insights/selectionsApi';
import { quantity } from '../insights/model';
import type { Material, Plan } from './api';
import type { Candidate } from './RelatedMaterials';
import { useVectorQuery, type LocalVectors } from './evidence/useVectorQuery';
import { fromWork } from './library/candidate';
import { useProfile, useTopic } from './hubData';
import { rankTitles, titleCandidates, titleContext } from './titleExamples';
import { HubSource } from './HubSource';
import { Thumb } from './HubShared';
import hub from './WritingHub.module.css';
import s from './StudioTitles.module.css';

type Props = {
  draft: Plan; memberRef: string; ideas: string[]; setIdeas: (value: string[]) => void; apply: (value: string) => void;
  vectors?: LocalVectors; onPick?: (candidate: Candidate) => void; onRemove?: (material: Material) => void;
};

function useTitles(draft: Plan, memberRef: string, vectors?: LocalVectors) {
  const domain = draft.domain_ref;
  const source = draft.document.materials.find(m => m.source.kind === 'selection_fragment')?.source;
  const topic = source?.kind === 'selection_fragment' ? source.topic_ref : null;
  const research = useTopic({memberRef,domain},topic);
  const selection = useQuery({
    queryKey: ['insights','selections',memberRef,domain,topic],
    queryFn: ({signal}) => readSelection(topic!,signal), enabled: !!topic, retry:false, gcTime:0,
  });
  const ready = selection.data?.options.filter(option => option.state === 'ready') ?? [];
  const titles = ready.flatMap(option => option.fragments.filter(f => f.slot === 'title').map(f => f.text.trim()));

  const related = new Set([
    ...ready.map(option => option.profile),
    ...(research.data?.evidence ?? []).map(e => e.profile),
  ].filter((ref):ref is string => !!ref));
  // A comment can be useful even when its original post is about a different topic.
  const profiles = new Set([...related,
    ...draft.sources.flatMap(row => row.state === 'available' ? [row.profile_ref, ...(row.evidence ?? []).map(e => e.profile)] : []),
  ].filter((ref):ref is string => !!ref));
  const context = titleContext(draft,research.data);
  const terms = context.searches.join(',');
  const [stable, setStable] = useState(terms);
  useEffect(() => {
    if (stable === terms) return;
    const timer = setTimeout(() => setStable(terms), 180);
    return () => clearTimeout(timer);
  }, [stable,terms]);

  // Resolve selection references first so the initial lookup can include
  // attached originals and all long-tail terms in the same database read.
  const preparing = terms !== stable || research.isLoading || selection.isLoading;
  const refs = [...profiles].slice(0,16);
  const peers = useQuery({
    queryKey:['writing',memberRef,'title-examples',domain,stable,refs], gcTime:0, retry:false,
    enabled:!preparing,
    queryFn: ({signal}) => readTitleExamples(domain,context.searches,refs,signal),
  });
  const notes = titleCandidates(peers.data ?? [],draft);
  const loading = preparing || peers.isFetching || research.isFetching || selection.isFetching;
  const initial = rankTitles(notes,related,context.words,undefined,context.motifs,context.adjacent);
  // Direct matches are usable immediately. Only sparse scenes need the local
  // encoder to find extra examples or refine the weaker alternatives.
  const expand = initial.length < 4 || initial.some(note => note.matchKind === 'adjacent');
  const shortlist = vectors && expand && !loading && notes.length > initial.length
    ? rankTitles(notes,related,context.words,undefined,context.motifs,context.adjacent,18) : [];
  const semantic = useVectorQuery({vectors,items:shortlist.map(note => ({
    id:note.ref, kind:'work', text:note.title, title:note.title, label:'原作标题',
  }))},shortlist.length > initial.length ? context.query : '');
  const examples = semantic.scores
    ? rankTitles(notes,related,context.words,semantic.scores,context.motifs,context.adjacent) : initial;
  const failed = [peers,research,selection].filter(item => item.isError);
  return { titles, initial, examples, loading:loading || semantic.state === 'pending', failed };
}

function angle(title: string) {
  if (/对比|反而|不是|却|明明|还是|对照|区别|差别/.test(title)) return '对照切入';
  if (/[?？]|为什么|怎么|如何/.test(title)) return '问题切入';
  return '具体情境';
}

function OriginalAction({ draft, memberRef, onPick, onRemove, source, close }: Pick<Props,'draft'|'memberRef'|'onPick'|'onRemove'> & {
  source: Note; close: () => void;
}) {
  const query = useProfile({memberRef,domain:draft.domain_ref},source.ref);
  const attached = draft.document.materials.find(m => m.source.kind === 'work' && m.source.profile_ref === source.ref);
  const candidate = query.data && fromWork(query.data,draft.domain_ref);
  if (!candidate || !onPick || !onRemove) return <button type="button" className={hub.primary} onClick={close}>返回</button>;
  const used = attached && draft.document.paragraphs.some(p => p.material_id === attached.id);
  const unavailable = used ? '正文已引用' : !attached && draft.document.materials.length >= 64 ? '本篇材料已满' : null;
  return <button type="button" className={hub.primary} disabled={!!unavailable} onClick={() => {
    if (attached) onRemove(attached);
    else onPick(candidate);
    close();
  }}>{unavailable || (attached ? '移出本篇' : '加入本篇')}</button>;
}

export function StudioTitles({ draft, memberRef, ideas, setIdeas, apply, vectors, onPick, onRemove }: Props) {
  const [proposal, change] = useState(draft.title);
  const [source, inspect] = useState<Note>();
  const [reading, setReading] = useState(false);
  const { titles, initial, examples, loading, failed } = useTitles(draft,memberRef,vectors);
  const options = [...new Set([...titles,...ideas])].filter(text => text && text.length <= 200);
  const keep = (...values: string[]) => setIdeas([...new Set([...options,...values.map(text => text.trim())])].filter(Boolean));
  const applyTitle = (value: string) => {
    keep(draft.title, value);
    change(value);
    apply(value);
  };
  return <section className={hub.scope + ' ' + s.panel} aria-label="笔记标题打磨" aria-busy={loading}>
    <div className={s.intro}>
      <h3>笔记标题打磨</h3>
      <details className={s.custom}>
        <summary>自拟备选标题</summary>
        <input className={hub.control} aria-label="本次写作的标题草案" maxLength={200} value={proposal}
          onChange={e => change(e.target.value)} />
        <div className={hub.between}>
          <button type="button" className={hub.text} disabled={!proposal.trim()} onClick={() => applyTitle(proposal.trim())}>用作标题</button>
          <button type="button" className={hub.btn + ' ' + hub.sm} disabled={!proposal.trim()} onClick={() => {
            keep(proposal);
            change('');
          }}>留作备选</button>
        </div>
      </details>
    </div>
    <p className={hub.hint}>封面负责在信息流「抓眼」，标题补充「点开能看到什么」。建议控制在 12–20 字内。</p>
    {options.map(text => <div key={text} className={s.option}>
      <div className={hub.between}>
        <span className={hub.badge + ' ' + hub.green}>{titles.includes(text) ? angle(text) : '我的备选'}</span>
        <button type="button" className={hub.text} aria-pressed={draft.title === text} onClick={() => applyTitle(text)}>
          {draft.title === text ? '✓ 正在使用' : '一键应用'}
        </button>
      </div>
      <p>{text}</p>
    </div>)}
    <h3 className={hub.sectiontitle}>爆款原作标题参考</h3>
    <div onMouseEnter={() => loading && setReading(true)} onMouseLeave={() => setReading(false)}
      onFocus={() => loading && setReading(true)}
      onBlur={e => { if (!e.currentTarget.contains(e.relatedTarget)) setReading(false); }}>
      {(reading && initial.length ? initial : examples).map(note => <button key={note.ref} type="button" className={hub.src}
        title={note.matchKind === 'adjacent' ? '相近场景' : note.matchKind === 'linked' ? '选题关联原作' : '同题参考'}
        onClick={() => inspect(note)}>
        <Thumb src={note.cover} />
        <span>{note.title}<small>赞 {quantity(note.likes)}&emsp;藏 {quantity(note.saves)}
          {note.matchKind === 'adjacent' && <>&emsp;相近场景</>}</small></span>
      </button>)}
    </div>
    {!examples.length && (loading ?
      <p className={hub.hint}>正在读取原作…</p> : failed.length ?
      <button type="button" className={hub.text} onClick={() => failed.forEach(item => void item.refetch())}>重新读取原作</button> :
      <p className={hub.hint}>暂无与本篇贴合的原作标题。</p>)}
    {source && <HubSource scope={{memberRef,domain:draft.domain_ref}} profile={source.ref} text="" close={() => inspect(undefined)}
      item={{ source:{ kind:'work',profile_ref:source.ref,evaluation_ref:source.evaluation }, label:'原作参考' }}>
      <OriginalAction draft={draft} memberRef={memberRef} source={source} onPick={onPick} onRemove={onRemove}
        close={() => inspect(undefined)} />
    </HubSource>}
  </section>;
}
