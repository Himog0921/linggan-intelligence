import { useEffect, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { readTitleExamples, type Note } from '../insights/api';
import { readSelection } from '../insights/selectionsApi';
import { useScopedWorkSummaries } from '../insights/useWorkSummaries';
import { quantity } from '../insights/model';
import type { Material, Plan } from './api';
import type { Candidate } from './RelatedMaterials';
import { useVectorQuery, type LocalVectors } from './evidence/useVectorQuery';
import { fromWork } from './library/candidate';
import { useProfile, useTopic } from './hubData';
import { rankTitleLanes, titleLookup } from './titleLanes';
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
  const pendingContext = research.isLoading || selection.isLoading;
  const ready = pendingContext ? [] : selection.data?.options.filter(option => option.state === 'ready') ?? [];
  const titles = ready.flatMap(option => option.fragments.filter(f => f.slot === 'title').map(f => f.text.trim()));

  const related = new Set([
    ...ready.map(option => option.profile),
    ...(pendingContext ? [] : research.data?.evidence ?? []).map(e => e.profile),
  ].filter((ref):ref is string => !!ref));
  // A comment can be useful even when its original post is about a different topic.
  const profiles = new Set([...related,
    ...draft.sources.flatMap(row => row.state === 'available' ? [row.profile_ref, ...(row.evidence ?? []).map(e => e.profile)] : []),
  ].filter((ref):ref is string => !!ref));
  const context = titleContext(draft,pendingContext ? undefined : research.data);
  const lookup = titleLookup(context);
  const terms = lookup.join(',');
  const [stable, setStable] = useState(terms);
  useEffect(() => {
    if (stable === terms) return;
    const timer = setTimeout(() => setStable(terms), 180);
    return () => clearTimeout(timer);
  }, [stable,terms]);

  // A linked topic can take much longer than the title lookup. Start with the
  // manuscript and its sources, then batch in the research once both reads settle.
  const preparing = terms !== stable;
  const refs = [...profiles].slice(0,16);
  const scope = ['writing',memberRef,'title-examples',domain,draft.plan_ref,topic] as const;
  const peers = useQuery<Note[]>({
    queryKey:[...scope,stable,refs], gcTime:0, retry:false,
    enabled:!preparing,
    placeholderData:(previous,query) => scope.every((key,i)=>query?.queryKey[i]===key) ? previous : undefined,
    queryFn: ({signal}) => readTitleExamples(domain,lookup,refs,signal),
  });
  const notes = titleCandidates(peers.data ?? [],draft);
  const loading = preparing || peers.isFetching || research.isFetching || selection.isFetching;
  const initial = rankTitleLanes(notes,related,context);
  // Direct matches are usable immediately. Only sparse scenes need the local
  // encoder to find extra examples or refine the weaker alternatives.
  const expand = initial.filter(n=>n.lane === 'topic').length < 4;
  const study = context.adjacent.intent.primary.length > 0 && initial.length > 1;
  const shortlist = (study || (vectors && expand)) && !loading
    ? rankTitles(notes,related,context.words,undefined,context.motifs,context.adjacent,18) : [];
  // Use the existing member-scoped, verified summaries in one background
  // batch. The first paint never waits on research or the local encoder.
  const studyRefs = [...new Set([...initial,...shortlist].map(n=>n.ref))].slice(0,18);
  const summaries = useScopedWorkSummaries(domain,study ? studyRefs.map(ref => ({
    key:ref,source_kind:'discovery' as const,subject_ref:ref,
  })) : [],memberRef);
  const semantic = useVectorQuery({vectors,items:shortlist.map(note => ({
    id:note.ref, kind:'work', text:note.title, title:note.title, label:'原作标题',
  }))},expand && shortlist.length > initial.filter(n=>n.lane === 'topic').length ? context.query : '');
  const enriched = summaries.data ? titleCandidates(notes.map(note=>{
    const summary = summaries.data?.get(note.ref);
    return summary ? {...note,workSummary:summary} : note;
  }),draft) : notes;
  const allowed = new Set(enriched.map(note=>note.ref));
  const examples = semantic.scores || summaries.data
    ? rankTitleLanes(enriched,related,context,semantic.scores) : initial;
  const failed = [peers,research,selection].filter(item => item.isError);
  return { titles, initial:initial.filter(note=>allowed.has(note.ref)), examples, loading:loading || summaries.isFetching || semantic.state === 'pending', failed };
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
  const candidate = query.data && fromWork(
    source.titleUse === 'expression_only' ? {...query.data,titleUse:source.titleUse} : query.data,draft.domain_ref,
  );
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
  const [hovering, hover] = useState(false);
  const [focused, focus] = useState(false);
  const { titles, initial, examples, loading, failed } = useTitles(draft,memberRef,vectors);
  const rows = (hovering || focused) && initial.length ? initial : examples;
  // Preserve a partially written headline when linked research replaces the first suggestions.
  const [editing, setEditing] = useState<(typeof rows)[number]>();
  const topics = rows.filter(note => note.lane === 'topic' && note.ref !== editing?.ref);
  const structures = rows.filter(note => note.lane === 'structure');
  if (editing && !structures.some(n=>n.ref === editing.ref)) structures.unshift(editing);
  const adjacent = rows.filter(note => note.lane === 'adjacent');
  const original = (note: typeof rows[number]) => <button key={note.ref} type="button" className={hub.src}
    title={'查看原作 · ' + note.title} onClick={() => inspect(note)}>
    <Thumb src={note.cover} />
    <span className={s.caption}>{note.title}<small>
      <span>赞 {quantity(note.likes)}</span><span>藏 {quantity(note.saves)}</span>
    </small></span>
    <span className={s.reason}>{note.lane === 'structure' ? '看原作' : note.lane === 'adjacent' ? '相近场景' :
      note.reason || (note.matchKind === 'linked' ? '选题关联' : '看原作')}</span>
  </button>;
  const options = [...new Set([...titles,...ideas])].filter(text => text && text.length <= 200);
  const keep = (...values: string[]) => setIdeas([...new Set([...options,...values.map(text => text.trim())])].filter(Boolean));
  const applyTitle = (value: string) => {
    keep(draft.title, value);
    if (proposal===draft.title || !proposal.trim()) change(value);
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
    <p className={hub.hint}>封面吸引注意，标题说清点开能看到什么。建议 12–20 字。</p>
    <div className={s.originals} role="group" aria-label="爆款原作标题参考"
      onMouseEnter={() => loading && hover(true)} onMouseLeave={() => hover(false)}
      onFocus={() => loading && focus(true)}
      onBlur={e => { if (!e.currentTarget.contains(e.relatedTarget)) focus(false); }}>
      {loading && !rows.length && !editing ? <p className={hub.hint}>正在读取原作…</p> : <>
        <section aria-label="同题参考">
          <div className={s.heading}><h3>同题参考</h3><small>按选题和场景初筛，点开核对原作</small></div>
          {topics.map(original)}
          {!topics.length && !failed.length && <p className={s.empty}>{loading ? '正在核对同题原作…' :
            '暂无同题原作。试着在标题或开头补充具体场景。'}</p>}
        </section>
        {structures.length > 0 && <section aria-label="可借结构">
          <div className={s.heading}><h3>可借结构</h3><small>只借句式，换成本篇的事实</small></div>
          {structures.map(note => <div key={note.ref} className={s.structure}>
            {note.template && <StructureDraft pattern={note.pattern} template={note.template}
              hint={note.hint} editing={editing?.ref === note.ref} toggle={open => setEditing(open ? note : undefined)} keep={keep} apply={applyTitle} />}
            {original(note)}
          </div>)}
        </section>}
        {adjacent.length > 0 && <section aria-label="相近场景">
          <div className={s.heading}><h3>相近场景</h3><small>仅供拓展思路</small></div>
          {adjacent.map(original)}
        </section>}
        {failed.length > 0 && <button type="button" className={hub.text}
          onClick={() => failed.forEach(item => void item.refetch())}>重新读取原作</button>}
      </>}
    </div>
    {options.length > 0 && <h3 className={hub.sectiontitle}>备选标题</h3>}
    {options.map(text => <div key={text} className={s.option}>
      <div className={hub.between}>
        <span className={hub.badge + ' ' + hub.green}>{titles.includes(text) ? angle(text) : '我的备选'}</span>
        <button type="button" className={hub.text} aria-pressed={draft.title === text} onClick={() => applyTitle(text)}>
          {draft.title === text ? '✓ 正在使用' : '一键应用'}
        </button>
      </div>
      <p>{text}</p>
    </div>)}
    {source && <HubSource scope={{memberRef,domain:draft.domain_ref}} profile={source.ref} text="" close={() => inspect(undefined)}
      item={{ source:{ kind:'work',profile_ref:source.ref,evaluation_ref:source.evaluation }, label:'原作参考' }}>
      <OriginalAction draft={draft} memberRef={memberRef} source={source} onPick={onPick} onRemove={onRemove}
        close={() => inspect(undefined)} />
    </HubSource>}
  </section>;
}

// Keep template edits separate from the author’s own draft and the manuscript.
function StructureDraft({pattern,template,hint,keep,apply,editing,toggle}:{
  editing:boolean; toggle:(open:boolean)=>void;
  pattern?:string; template:string; hint?:string; keep:(text:string)=>void; apply:(text:string)=>void;
}) {
  const [text, edit] = useState<string>();
  const [saved, confirmSave] = useState(false);
  const value = text?.trim();
  const ready = !!value && !/【|】/.test(value);
  const finish = (action:typeof keep) => {
    if (!value || !ready) return;
    action(value);
    confirmSave(action === keep);
    toggle(false);
  };
  return <>
    <div className={hub.between}>
      <span className={hub.badge + ' ' + hub.green}>{pattern || '标题结构'}</span>
      {!editing ? <button type="button" className={hub.text}
        onClick={() => { confirmSave(false); edit(template); toggle(true); }}>套用结构</button> :
        <button type="button" className={hub.quiet} onClick={() => toggle(false)}>取消</button>}
    </div>
    {!editing ? <>
      <p className={s.template}>{template}</p>
      {saved ? <small role="status">已留在下方「备选标题」</small> : hint && <small>{hint}</small>}
    </> : <>
      <input autoFocus className={hub.control} aria-label="按结构改写标题" maxLength={200} value={text}
        onChange={e => edit(e.target.value)}
        onFocus={e => { if (text === template) selectSlot(e.currentTarget,0); }}
        onKeyDown={e => {
          if (e.nativeEvent.isComposing) return;
          const field = e.currentTarget;
          if (e.key === 'Tab' && !e.shiftKey && selectSlot(field,field.selectionEnd ?? 0)) e.preventDefault();
          if (e.key === 'Enter') {
            e.preventDefault();
            if (ready) finish(keep);
            else selectSlot(field,0);
          }
        }} />
      <div className={s.editActions}>
        <small>{ready ? '回车留作备选' : '替换【】内容，Tab 跳到下一处'}</small>
        <button type="button" className={hub.text} disabled={!ready} onClick={() => finish(keep)}>留作备选</button>
        <button type="button" className={hub.btn + ' ' + hub.sm} disabled={!ready}
          onClick={() => finish(apply)}>用作标题</button>
      </div>
    </>}
  </>;
}

function selectSlot(input: HTMLInputElement, from:number) {
  const match = /【[^】]+】/.exec(input.value.slice(from));
  if (!match) return false;
  const start = from + match.index;
  input.setSelectionRange(start,start + match[0].length);
  return true;
}
