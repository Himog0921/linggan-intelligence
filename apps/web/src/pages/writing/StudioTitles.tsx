import { useState } from 'react';
import { useQueries, useQuery } from '@tanstack/react-query';
import { detail, page, type Note } from '../insights/api';
import { readSelection } from '../insights/selectionsApi';
import { quantity, queryOf } from '../insights/model';
import type { Plan } from './api';
import { HubSource } from './HubSource';
import { Thumb } from './HubShared';
import hub from './WritingHub.module.css';
import s from './StudioTitles.module.css';

type Props = {
  draft: Plan; memberRef: string; ideas: string[]; setIdeas: (value: string[]) => void; apply: (value: string) => void;
};

function useTitles(draft: Plan, memberRef: string) {
  const domain = draft.domain_ref;
  const source = draft.document.materials.find(m => m.source.kind === 'selection_fragment')?.source;
  const topic = source?.kind === 'selection_fragment' ? source.topic_ref : null;
  const selection = useQuery({
    queryKey: ['insights','selections',memberRef,domain,topic],
    queryFn: ({signal}) => readSelection(topic!,signal), enabled: !!topic, retry:false, gcTime:0,
  });
  const titles = selection.data?.options.flatMap(option => option.state === 'ready'
    ? option.fragments.filter(f => f.slot === 'title').map(f => f.text.trim()) : []) ?? [];

  const refs = [...new Set(draft.sources.flatMap(source =>
    source.state === 'available' && source.profile_ref ? [source.profile_ref] : []))].slice(0,6);
  const attached = useQueries({ queries:refs.map(ref => ({
    queryKey:['writing',memberRef,'hub-profile',domain,ref], gcTime:0, retry:false, staleTime:60000,
    queryFn: ({signal}: {signal:AbortSignal}) => detail(ref,undefined,signal,domain),
  })) });
  const peers = useQuery({
    queryKey:['writing',memberRef,'featured-titles',domain], gcTime:0, retry:false,
    queryFn: ({signal}) => page(queryOf(new URLSearchParams({view:'peers',sort:'like_count'}),domain),null,signal),
  });
  const notes = [...attached.flatMap(item => item.data ?? []), ...(peers.data?.notes ?? [])];
  const examples = notes.filter((note,index) => note.title && notes.findIndex(n => n.ref === note.ref) === index).slice(0,6);
  return { titles, examples, peers };
}

function angle(title: string) {
  if (/对比|反而|不是|却|明明|还是|对照|区别|差别/.test(title)) return '对照切入';
  if (/[?？]|为什么|怎么|如何/.test(title)) return '问题切入';
  return '具体情境';
}

export function StudioTitles({ draft, memberRef, ideas, setIdeas, apply }: Props) {
  const [proposal, change] = useState(draft.title);
  const [source, inspect] = useState<Note>();
  const { titles, examples, peers } = useTitles(draft,memberRef);
  const options = [...new Set([...titles,...ideas])].filter(text => text && text.length <= 200);
  const keep = (...values: string[]) => setIdeas([...new Set([...options,...values.map(text => text.trim())])].filter(Boolean));
  const applyTitle = (value: string) => {
    keep(draft.title, value);
    change(value);
    apply(value);
  };
  return <section className={hub.scope + ' ' + s.panel} aria-label="笔记标题打磨">
    <h3>笔记标题打磨</h3>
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
    {examples.map(note => <button key={note.ref} type="button" className={hub.src} onClick={() => inspect(note)}>
      <Thumb src={note.cover} />
      <span>{note.title}<small>赞 {quantity(note.likes)}&emsp;藏 {quantity(note.saves)}</small></span>
    </button>)}
    {!examples.length && (peers.isError ?
      <button type="button" className={hub.text} onClick={() => void peers.refetch()}>重新读取原作</button> :
      <p className={hub.hint}>{peers.isPending ? '正在读取原作…' : '当前领域还没有可用的原作标题。'}</p>)}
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
    {source && <HubSource scope={{memberRef,domain:draft.domain_ref}} profile={source.ref} text="" close={() => inspect(undefined)}
      item={{ source:{ kind:'work',profile_ref:source.ref,evaluation_ref:source.evaluation }, label:'原作参考' }}>
      <button type="button" className={hub.primary} onClick={() => inspect(undefined)}>返回</button>
    </HubSource>}
  </section>;
}
