import { useVectorQuery } from './evidence/useVectorQuery';
import { useQuery } from '@tanstack/react-query';
import { useEffect, useEffectEvent, useRef, useState } from 'react';
import { useNavigate } from 'react-router';
import { listPlans, writingUrl, type Summary } from './api';
import { readDraftAccount } from './library/draftAccount';
import { formatCountBoundary } from '../../shared/formatting';
import { useHandoffs } from './handoffHistory';
import { readWorkspace } from '../workbench/memberWorkbenchApi';
import { useHubNavigation, useHubTopics, useHubPreview, useTopic } from './hubData';
import { excludeDraftCopies, rankEvidence } from './evidence/model';
import type { LibraryItem } from './library';
import type { Library } from './library/useLibrary';
import { StudioIcon } from './StudioIcon';
import styles from './StudioSearch.module.css';

type Entry = {
  title: string; sub: React.ReactNode; tag: string;
  icon: Parameters<typeof StudioIcon>[0]['name'];
  run: (shift: boolean) => void;
};
function DraftSubtitle({ memberRef, summary, account }: {
  memberRef: string; summary: Summary; account?: string;
}) {
  const { count } = useHubPreview(memberRef, summary);
  return <>{account || '个人写案'}{count != null && ' · '+formatCountBoundary(count).exact+' 字'}</>;
}

function TopicSubtitle({ memberRef, domain, topic, fallback }: {
  memberRef: string; domain: string; topic: string; fallback: string;
}) {
  const { data } = useTopic({ memberRef, domain }, topic);
  const quotes = data?.evidence.filter(item => item.quote && item.materialRef);
  if (!quotes?.length) return <>{fallback}</>;
  const support = quotes.filter(item => item.role === 'support').length;
  return <>选题研究 · 支持 {formatCountBoundary(support).exact} / 共 {formatCountBoundary(quotes.length).exact} 条原话</>;
}

const tabs = ['全部','评论与积累','快捷指令','草稿与选题'];
export function StudioSearch({actions, library, domain, memberRef, text, choose, close, canInsert = true, initialQuery = '', draftLines = []}: {
  draftLines?: string[];
  initialQuery?: string; canInsert?: boolean; actions: Entry[];
  library: Pick<Library, 'items' | 'search' | 'loading'> & Partial<Pick<Library,'accounts'|'vectors'>>; domain: string; memberRef: string; text: string;
  choose: (item: LibraryItem, shift: boolean) => void; close: () => void;
}) {
  const [tab, setTab] = useState(0);
  const [query, setQuery] = useState(initialQuery);
  const [index, setIndex] = useState(0);
  const dialog = useRef<HTMLDialogElement>(null);
  const navigate = useNavigate();
  const go = useHubNavigation(domain);
  const { list, query: topics } = useHubTopics({domain, memberRef});
  const plans = useQuery({queryKey:['writing',memberRef,'switch',domain],gcTime:0,queryFn:({signal})=>listPlans(domain, null,signal)});
  const q = query.trim().toLowerCase();
  const showDocs = tab === 3;
  const { receipts } = useHandoffs(memberRef,domain,showDocs);
  const workspace = useQuery({
    queryKey:['writing',memberRef,'search-accounts',domain], gcTime:0, retry:false,
    enabled:showDocs && !library.accounts,
    queryFn:({signal})=>readWorkspace(domain,false,signal),
  });
  const accounts = library.accounts ?? workspace.data?.accounts;
  const semantic = useVectorQuery(library, tab < 2 ? q || text : '');
  const search = useEffectEvent((word: string) => library.search(word));
  useEffect(() => {
    const d = dialog.current!;
    d.showModal();
    const field = d.querySelector('input');
    field?.focus();
    field?.select();
    return () => d.close();
  }, []);
  useEffect(() => {
    if (tab && tab !== 1) return;
    if (q.length < 2) {
      if (!canInsert) search('');
      return;
    }
    const timer = setTimeout(() => search(q), 220);
    return () => clearTimeout(timer);
  }, [q, tab, canInsert]);

  const rows: (Entry & {heading?: string})[] = [];
  function group(heading: string, entries: Entry[]) {
    entries.forEach((entry,i) => rows.push(i ? entry : {...entry, heading}));
  }
  if (!tab || tab === 2) group(tabs[2]!,actions.filter(a=>[a.title,a.sub,a.tag].join(' ').toLowerCase().includes(q)).slice(0,tab ? undefined : q ? 6 : 5));
  if (!tab || tab === 1) {
    const personal = q ? library.items : excludeDraftCopies(library.items, draftLines);
    const hits = [...rankEvidence(personal, '积累', text, q,semantic.scores).slice(0,q ? 6 : 3),
      ...rankEvidence(library.items.filter(i=>i.kind==='reader'), q ? '相似':'下一段', text,q,semantic.scores).slice(0,q ? 16 : 4)];
    group(q ? '匹配的读者原话与积累' : '当前段落推荐素材', hits.filter((item,i)=>hits.findIndex(x=>x.id===item.id)===i).map(item=>({
      title:item.text,sub:item.title,tag:item.label,icon:item.kind==='reader'?'talk':'book',run:shift=>choose(item,shift),
    })));
  }
  if (!tab || tab === 3) {
    const drafts = (plans.data?.items ?? []).filter(p=>p.title.toLowerCase().includes(q));
    group('我的草稿', drafts.slice(0,5).map(p=>{
      const selected = readDraftAccount(memberRef,domain,p.plan_ref);
      const account = accounts?.find(a=>a.ref===selected)?.name;
      const delivered = receipts.some(row=>row.plan===p.plan_ref && row.revision===p.revision);
      return {
        title:p.title || '未命名写案',
        sub:showDocs ? <DraftSubtitle memberRef={memberRef} summary={p} account={account}/> : account || '个人写案',
        tag:delivered?'已交付':'草稿',icon:'write',run:()=>void navigate(writingUrl(domain,p.plan_ref)),
      };
    }));
    if(q || tab === 3) {
      const matches = list.filter(topic => [topic.decision,topic.scene,topic.reader,topic.scope].join(' ').toLowerCase().includes(q));
      group('选题研究', matches.slice(0,5).map(topic => ({
        title:topic.decision, tag:'选题', icon:'spark', run:() => go('pool',topic.ref),
        sub:showDocs ? <TopicSubtitle memberRef={memberRef} domain={domain} topic={topic.ref} fallback={topic.scene}/> : topic.scene,
      })));
    }
  }
  const current = Math.min(index,rows.length-1);
  function run(i: number, shift: boolean) {
    const row=rows[i];
    if (!row) return;
    close();
    row.run(shift);
  }
  return <dialog ref={dialog} className={styles.cmdk} aria-label="全局指令与语义搜索"
    onCancel={e=>{e.preventDefault();close();}}
    onClick={e=>{if(e.target===dialog.current)close();}}
    onKeyDown={e=>{
      if(e.nativeEvent.isComposing || e.keyCode===229) return;
      if (e.key==='Enter' && e.target instanceof HTMLInputElement) {e.preventDefault();run(current,e.shiftKey);}
      if ((e.key==='ArrowUp'||e.key==='ArrowDown') && rows.length) {
        e.preventDefault();
        const n=(current+(e.key==='ArrowUp'?-1:1)+rows.length)%rows.length;
        setIndex(n);
        dialog.current?.querySelectorAll('[data-result]')[n]?.scrollIntoView?.({block:'nearest'});
      }
    }}>
    <div className={styles.cmdkHead}><StudioIcon name="search"/><input type="search" autoComplete="off" aria-label="搜索原话、积累、草稿或快捷指令"
      placeholder="搜读者原话、我的积累、草稿，或执行快捷指令…" value={query} onChange={e=>{setIndex(0);setQuery(e.target.value);}}/>
      <button aria-label="关闭" onClick={close}><kbd>Esc</kbd></button></div>
    <div className={styles.cmdkTabs}>{tabs.map((name,i)=><button key={name} className={tab===i?styles.on:''}
      aria-pressed={tab===i} onClick={()=>{setTab(i);setIndex(0);dialog.current?.querySelector('input')?.focus();}}>{name}</button>)}</div>
    <div className={styles.cmdkList}>
      {!rows.length && <p className={styles.cmdkSec}>{semantic.state==='pending' || library.loading || plans.isFetching || topics.isFetching ? '正在查找…':'暂无匹配，请换个词试试'}</p>}
      {rows.map((r,i)=><div key={i}>{r.heading && <div className={styles.cmdkSec}>{r.heading}</div>}
        <button data-result="" onMouseMove={()=>setIndex(i)} onClick={e=>run(i,e.shiftKey)}
          className={styles.cmdkRow+(current===i?' '+styles.sel:'')}>
          <span className={styles.cmdkIcon}><StudioIcon name={r.icon}/></span>
          <span className={styles.cmdkMain}><b>{r.title}</b><small>{r.sub}</small></span><span className={styles.cmdkTag}>{r.tag}</span>
        </button></div>)}
    </div>
    <div className={styles.cmdkFoot}>
      <span><kbd>↑↓</kbd> 选择&emsp;<kbd>↵</kbd> {canInsert ? <>执行 / 摘录&emsp;<kbd>⇧↵</kbd> 直接插入正文</> : '打开'}</span>
      <span role="status">{{ ready:'本地语义引擎在线', pending:'正在本机匹配…', fallback:'本地词句匹配', idle:'本地速搜' }[semantic.state]}</span>
    </div>
  </dialog>;
}
