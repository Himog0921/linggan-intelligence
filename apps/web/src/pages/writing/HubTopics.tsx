import { useState, type ReactNode } from 'react';
import { useMutation, useQueries, useQuery, useQueryClient } from '@tanstack/react-query';
import { useSearchParams } from 'react-router';
import { formatCountBoundary } from '../../shared/formatting';
import { bookmarkTopic, topicCanStart, type TopicDetail, type TopicSummary } from '../insights/topicsApi';
import { readSelection } from '../insights/selectionsApi';
import { topicQuery, useTopic, useHubTopics, angleEntries } from './hubData';
import { StudioIcon } from './StudioIcon';
import { useHubNavigation, useProfile, useWriteFrom, type Scope } from './hubData';
import { HubDialog, HubSearch, Thumb } from './HubShared';
import { HubSource } from './HubSource';
import { StartPlanAction } from './StartPlanAction';
import s from './WritingHub.module.css';

function TopicRow({ topic, info, scope, children, active, select }: {
  topic: TopicSummary; scope: Scope; info?: TopicDetail; children?: ReactNode; active?: boolean; select: () => void;
}) {
  const profile = info?.evidence.find(e => e.profile)?.profile || info?.angles.find(a => a.profile)?.profile;
  const original = useProfile(scope, profile ?? null);
  const voices = info?.evidence.filter(e => e.quote && e.materialRef);
  const profiles = new Set([...(info?.evidence ?? []), ...(info?.angles ?? [])].map(e => e.profile).filter(Boolean));
  return <button className={s.topic + (active ? ' ' + s.chosen : '')} aria-pressed={active} aria-busy={original.isFetching} onClick={select}>
    <Thumb src={original.data?.cover || original.data?.images[0]} />
    <span><small title={topic.scene}>{topic.scene || topic.reader}{topic.bookmarked && ' ★'}</small><strong>{topic.decision}</strong>
      {(active !== undefined || (info && (voices?.length || profiles.size) && !children)) ? <small>{voices?.length ? formatCountBoundary(voices.length).exact + ' 条原话　·　' : ''}
        {profiles.size ? formatCountBoundary(profiles.size).exact + ' 篇原作' : topic.reader}</small> : null}
    </span>{children}
  </button>;
}

function Recommendations({ scope, quick }: { scope: Scope; quick?: boolean }) {
  const { list, query } = useHubTopics(scope);
  const go = useHubNavigation(scope.domain);
  const subjects = list.slice(0, 4);
  const details = useQueries({ queries: subjects.map(row => topicQuery(scope, row.ref)) });
  const write = useWriteFrom(scope);
  const client = useQueryClient();
  const start = useMutation({
    mutationFn: async (ref: string) => {
      const [topic, selection] = await Promise.all([
        client.fetchQuery(topicQuery(scope, ref)),
        client.fetchQuery({ queryKey: ['insights','selections',scope.memberRef,scope.domain,ref], queryFn: ({ signal }) => readSelection(ref,signal), gcTime: 0 }),
      ]);
      if (!topicCanStart(topic)) throw new Error('topic');
      const picks = angleEntries(topic,selection.options.find(option => option.state === 'ready')).slice(0,2).map(e => e.item);
      write.launch({ title: topic.decision, picks });
    },
  });
  return <>
    <div className={quick ? s.newQs : s.shelf + ' ' + s.home} aria-busy={query.isFetching || details.some(d => d.isFetching)}>
      {subjects.map((row,i) => <TopicRow key={row.ref} scope={scope} topic={row} info={details[i]?.data}
        select={() => {
          if (!quick) go('pool',row.ref);
          else if (!start.isPending && !write.busy) start.mutate(row.ref);
        }}>{quick && <StudioIcon name="arrow" />}</TopicRow>)}
      {query.isPending ? <small>正在读取选题…</small> : query.isError ?
        <button className={s.text} onClick={() => void query.refetch()}>重新读取选题</button> :
        !subjects.length && <small>暂无可用选题，可以先写空白稿。</small>}
    </div>
    {start.isError && <p role="alert">暂时不能带入材料，请从完整选题池核对。</p>}
    {(start.isPending || write.busy) && <p role="status">正在带入选题与素材…</p>}
    {write.error && <p role="alert" className={s.error}>{write.error}</p>}
  </>;
}

export function QuickTopics({ scope, close }: { scope: Scope; close: () => void }) {
  const go = useHubNavigation(scope.domain);
  const write = useWriteFrom(scope);
  return <HubDialog title="快速起稿" close={close} busy={write.busy}>
    <Recommendations scope={scope} quick />
    <div className={s.between}><button className={s.text} onClick={() => go('pool')}>完整选题池</button>
      <button className={s.btn} disabled={write.busy} onClick={() => write.launch({ title: '', picks: [] })}>
        <StudioIcon name="plus" /> 空白稿
      </button></div>{write.error && <p role="alert" className={s.error}>{write.error}</p>}
  </HubDialog>;
}

export function HomeTopics({ scope }: { scope: Scope }) {
  return <><h2>从选题开始</h2><Recommendations scope={scope} /></>;
}

export function HubTopics({ scope }: { scope: Scope }) {
  const [params] = useSearchParams();
  const [saved, setSaved] = useState(false);
  const [choice, select] = useState(params.get('topic'));
  const [q,setQ] = useState('');
  const { list,query } = useHubTopics(scope,saved);
  const details = useQueries({ queries: list.map(row => topicQuery(scope, row.ref)) });
  const term = q.trim().toLowerCase();
  const visible = list.map((row,i) => ({ row, info: details[i]?.data })).filter(({row,info}) =>
    !term || [row.reader,row.scene,row.scope,row.decision,...(info?.evidence.map(e => e.quote) ?? [])]
      .some(v => v?.toLowerCase().includes(term)));
  const active = choice || visible[0]?.row.ref || null;
  const topic = useTopic(scope,active);
  return <main className={s.pool}>
    <aside className={s.list}>
      <div className={s.head}><h1>选题池 {query.isSuccess && <sup>{String(list.length).padStart(2,'0')}{query.hasNextPage && '+'}</sup>}</h1>
        <StartPlanAction domain={scope.domain} variant="topic" /></div>
      <HubSearch label="搜索选题或读者原话" value={q} change={value => { setQ(value); select(null); }} />
      <div className={s.tabs}>{['全部选题','我的收藏'].map((label,i) =>
        <button key={label} className={saved === !!i ? s.sel : ''} aria-pressed={saved === !!i}
          onClick={() => { setSaved(!!i); select(null); }}>{label}</button>)}</div>
      {visible.map(({row,info}) => <TopicRow key={row.ref} topic={row} scope={scope} info={info}
        active={row.ref === active} select={() => select(row.ref)} />)}
      {query.isPending ? <p className={s.empty}>正在读取选题…</p> : query.isError ?
        <button className={s.text} onClick={() => void query.refetch()}>重新读取选题</button> :
        !visible.length && term && details.some(row => row.isFetching) ? <p role="status" className={s.empty}>正在核对读者原话…</p> :
        !visible.length && term && details.some(row => row.isError) ?
          <button className={s.text} onClick={() => details.filter(row => row.isError).forEach(row => void row.refetch())}>重新读取选题原话</button> :
        !visible.length && <p className={s.empty}>暂无匹配选题</p>}
      {query.hasNextPage && <button className={s.btn + ' ' + s.full} disabled={query.isFetchingNextPage}
        onClick={() => void query.fetchNextPage()}>更多选题</button>}
    </aside>
    <section key={active} className={s.brief + (choice ? ' ' + s.visible : '')}>
      {topic.data ? <TopicBrief scope={scope} topic={topic.data} back={() => select(null)} removed={() => {
        if (saved) { select(null); setSaved(false); }
      }} /> : active && (topic.isError ? <button className={s.text}
        onClick={() => void topic.refetch()}>重新读取选题详情</button> : <p className={s.empty}>正在读取材料…</p>)}
    </section>
  </main>;
}

function TopicBrief({ scope, topic, back, removed }: { scope: Scope; topic: TopicDetail; back: () => void; removed: () => void }) {
  const client = useQueryClient();
  const [which, angle] = useState(0);
  const [all, showAll] = useState(false);
  const [chosen, choose] = useState<number[]>();
  const [sourceIndex, inspect] = useState<number>();
  const selection = useQuery({
    queryKey: ['insights','selections',scope.memberRef,scope.domain,topic.ref],
    queryFn: ({signal}) => readSelection(topic.ref,signal), retry: false, gcTime: 0,
  });
  const mark = useMutation({
    mutationFn: () => bookmarkTopic(topic),
    onSuccess: marked => {
      client.setQueryData(topicQuery(scope, topic.ref).queryKey, { ...topic, bookmarked: marked });
      void client.invalidateQueries({ queryKey: ['insights','topics',scope.memberRef,scope.domain,'hub'] });
      if (!marked) removed();
    },
  });
  const write = useWriteFrom(scope);
  const options = (selection.data?.options ?? [])
    .filter(option => option.state !== 'pending_verification' && option.fragments.some(f => f.text.trim()))
    .sort((a,b) => Number(b.state === 'ready') - Number(a.state === 'ready'));
  const current = options[which];
  const cards = angleEntries(topic,current);
  const source = sourceIndex == null ? null : cards[sourceIndex];
  const marked = chosen ?? cards.slice(0,2).map((_,i) => i);
  const toggle = (index: number) => choose(marked.includes(index) ? marked.filter(id => id !== index) : [...marked,index]);
  const canStart = topicCanStart(topic);
  return <>
    <div className={s.briefbody}>
      <button className={s.mobile + ' ' + s.text} onClick={back}><StudioIcon name="back" />全部选题</button>
      <div className={s.between}>
        <small className={s.badge + ' ' + s.red}>{topic.leadSource === 'original' ? '原作成题' : topic.leadSource === 'reader' ? '读者原话成题' : '选题'}&emsp;/&emsp;{topic.scene}</small>
        <button aria-pressed={topic.bookmarked} disabled={mark.isPending} onClick={() => mark.mutate()}
          className={topic.bookmarked ? s.bookmarked : s.quiet}>
          <StudioIcon name="book" />{topic.bookmarked ? '已收藏' : '收藏选题'}
        </button>
      </div>
      {mark.isError && <p role="alert">收藏未更新，请重试。</p>}
      <h1>{topic.decision}</h1><p className={s.intro}>{topic.scope}</p>
      {selection.isPending ? <p role="status">正在读取讲法…</p> : selection.isError ?
        <button className={s.text} onClick={() => void selection.refetch()}>重新读取讲法</button> : <>
        <div className={s.between}><h3>这篇怎么讲</h3>{options.length > 2 &&
          <button className={s.text} onClick={() => showAll(!all)}>{all ? '收起' : '全部讲法'}</button>}</div>
        {options.length ? <div className={s.angles}>
          {options.map((option,i) => {
            if (!all && i > 1 && i !== which) return null;
            const task = topic.angles.find(a => a.ref === option.task);
            const intro = [task?.editorialUse, task?.reason, task?.nextCheck].find(value =>
              value?.trim() && value.trim() !== option.angle.trim() && value.trim() !== topic.scope.trim());
            return <button key={option.ref} aria-pressed={which === i} className={s.angle + (which === i ? ' ' + s.selected : '')}
              onClick={() => { if (which !== i) { angle(i); choose(undefined); } }}>
              <span className={s.radio} /><span><strong>{option.angle}</strong>{option.state === 'partial' && <small>部分可用</small>}{intro && <small title={intro}>{intro}</small>}</span>
            </button>;
          })}
        </div> : <p className={s.hint}>还没有可用讲法，可从选题原话开始写。</p>}
        <div className={s.between + ' ' + s.sectiontitle}><h3>带进稿件的素材</h3>
          {!!cards.length && <button className={s.text} onClick={() => choose(marked.length === cards.length ? [] : cards.map((_,i) => i))}>
            {marked.length === cards.length ? '取消全选' : '全部选中'}
          </button>}</div>
        {cards.map((entry,i) => {
          const voice = entry.item.source.kind === 'reader_quote';
          return <div className={s.pick} key={i}>
            <button className={s.pickline} aria-pressed={marked.includes(i)} onClick={() => toggle(i)}>
              <span className={s.tick}>{marked.includes(i) && <StudioIcon name="check" />}</span>
              <span><small>{entry.item.label}&emsp;·&emsp;{voice ? '读者原话' : entry.item.expressionOnly ? '只借表达' : '讲法参考'}</small>
                {voice ? '“' + entry.text + '”' : entry.text}</span></button>
            <button className={s.quiet} onClick={() => inspect(i)}>出处<StudioIcon name="link" /></button>
          </div>;
        })}
        <p className={s.hint}>同篇原作下的不同留言分别署明。素材留在参考栏，交付内容由你编写。</p>
      </>}
      {write.error && <p role="alert" className={s.error}>{write.error}</p>}
    </div>
    <footer className={s.actions}><span>已选 <b>{formatCountBoundary(marked.length).exact}</b> 份素材</span>
      <button className={s.primary} disabled={!canStart || !selection.isSuccess || write.busy || marked.length > 64}
        onClick={() => write.launch({ title: current?.state === 'ready'
          ? current.fragments.find(f => f.slot === 'title')?.text || current.angle || topic.decision : topic.decision,
          picks: cards.filter((_,i) => marked.includes(i)).map(e => e.item) })}>
        {!canStart ? '选题暂不可用' : marked.length > 64 ? '最多选择 64 份' : write.busy ? '正在带入…' : '用这个选题写一篇'} <StudioIcon name="arrow" />
      </button></footer>
    {source && <HubSource scope={scope} profile={source.profile} text={source.text} item={source.item} context={source.context} close={() => inspect(undefined)}>
      <button className={s.primary} onClick={() => { toggle(sourceIndex!); inspect(undefined); }}>
        {marked.includes(sourceIndex!) ? '移出本篇' : '加入本篇'}
      </button>
    </HubSource>}
  </>;
}
