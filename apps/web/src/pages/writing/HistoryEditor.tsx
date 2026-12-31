import { useEffect, useRef, useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Link, useBeforeUnload, useBlocker, useLocation } from 'react-router';
import { ApiError } from '../../shared/api';
import { InlineNotice } from '../../shared/InlineNotice';
import { LoadingState } from '../../shared/LoadingState';
import { formatCountBoundary } from '../../shared/formatting';
import { save as saveMember } from '../workbench/memberWorkbenchApi';
import { save as saveAdmin, resetWithdrawn } from '../workbench/workbenchApi';
import { newDocument, type WorkDocument, type Revision } from '../workbench/workbenchModel';
import { SaveStructuralTemplate } from '../workbench/assets/SaveStructuralTemplate';
import type { CreateCommand } from '../workbench/assets/structuralTemplatesApi';
import { ReviewPanel } from '../workbench/review/ReviewPanel';
import { draftLines } from '../workbench/review/draftLines';
import { writingUrl } from './api';
import { rememberEditor } from './creationRows';
import { useHandoffs } from './handoffHistory';
import { HistoryContext } from './HistoryContext';
import { HistoryDelivery } from './HistoryDelivery';
import { anchoredParagraphs, loadAccounts, loadWork, type HistoryScope, type HistoricalWork } from './historyWork';
import { HistoryPicker } from './library';
import { changedRun, textRuns, type Run } from './paperRanges';
import { StudioDesk } from './StudioDesk';
import { StudioIcon } from './StudioIcon';
import { HubDialog } from './HubShared';
import css from './Studio.module.css';
import s from './HistoryEditor.module.css';

const count = (value:string) => formatCountBoundary(Array.from(value).length).exact;
const panels = {history:'找素材',review:'发布前审稿',delivery:'检查与交付'};
type Panel = keyof typeof panels;
type Command = { requestId:string; expectedRevision:string; document:WorkDocument };

export function HistoryEditor(scope:HistoryScope) {
  const {memberRef, domain, role, workId} = scope;
  const client=useQueryClient();
  const key = ['writing',memberRef,domain,role,'work',workId];
  const query = useQuery({queryKey:key, queryFn:({signal})=>loadWork(scope,signal),gcTime:0, retry:false});
  const [reset,setReset]=useState(false);
  const [message,setMessage]=useState('');
  useEffect(()=>{
    if(query.isSuccess) rememberEditor(memberRef,domain,'work:'+workId);
  },[query.isSuccess,memberRef,domain,workId]);
  const {refetch}=query;
  useEffect(()=>{
    if (typeof BroadcastChannel === 'undefined') return;
    const channel = new BroadcastChannel('linggan-creation-experience-events');
    channel.onmessage = () => {
      void refetch();
      void client.invalidateQueries({queryKey:['creation-assets','checks',workId]});
    };
    return ()=>channel.close();
  },[client,refetch,workId]);
  if(query.isPending) return <LoadingState phase="initial" subject="历史稿件" />;
  const back = <Link to={writingUrl(domain)+'&hub=history'}>回到历史稿件</Link>;
  if(query.isError) return <InlineNotice tone="error" action={<>{back}<button onClick={()=>void refetch()}>重试</button></>}>无法读取当前领域的稿件。</InlineNotice>;
  if(query.data.reset) return <InlineNotice tone="warning" action={<>{back}<button disabled={reset} onClick={async()=>{
    setReset(true);
    try {
      await resetWithdrawn(workId,{requestId:crypto.randomUUID(),expectedRevision:query.data.revisionId});
      await refetch();
    } catch { setMessage('未能清除已撤回内容，请重新读取稿件。'); }
    finally { setReset(false); }
  }}>清除已撤回内容</button></>}>{message || '本稿包含已撤回的经历，处理后才能继续。'}</InlineNotice>;
  return <main aria-label="历史稿件编辑"><WorkPaper {...scope} initial={query.data} refresh={()=>void refetch()}
    checking={query.isFetching} key={String(query.data.restricted)+String(query.data.editable)}/></main>;
}

function WorkPaper(scope: HistoryScope & {initial:HistoricalWork; refresh:()=>void; checking:boolean}) {
  const {workId,domain,role,memberRef,initial,refresh,checking}=scope;
  const admin=role==='admin';
  const accounts=useQuery({queryKey:['writing',memberRef,domain,role,'publication-accounts'],queryFn:({signal})=>loadAccounts(scope,signal),gcTime:0,retry:false});
  const {receipts}=useHandoffs(memberRef,domain);
  const {state}=useLocation();
  const origin=state?.originalWriting;
  const plan=receipts.find(entry=>entry.work===workId)?.plan ??
    (origin?.domain===domain && origin?.work===workId && origin?.owner===memberRef ? origin.plan : undefined);
  const [doc,setDoc]=useState(initial.document);
  const [saved,setSaved]=useState<Pick<Revision,'id'|'document'>>({id:initial.revisionId,document:initial.document});
  const [revision,setRevision]=useState(initial.revision);
  const [conflict,setConflict]=useState(false);
  const [tags,setTags]=useState(doc.tags.join(' '));
  const [panel,show]=useState<Panel|null>('delivery');
  const [message,setMessage]=useState('');
  const [busy,setBusy]=useState(false);
  const [retry,setRetry]=useState(false);
  const [publishing,setPublishing]=useState(false);
  const [template,saveTemplate]=useState<CreateCommand|null>(null);
  const [composing,compose]=useState(false);
  const [empty]=useState(()=>({id:crypto.randomUUID(),text:''}));
  const [spaces,setSpaces]=useState(new Map<string,string>());
  const request=useRef<Command|null>(null);
  const paper=useRef<HTMLDivElement>(null);
  const title=useRef<HTMLTextAreaElement>(null);
  const pen=useRef<HTMLTextAreaElement|null>(null);
  const dirty=doc!==saved.document;
  const pending=publishing||!!template;
  const locked=busy||retry||pending||checking||!initial.editable;
  const blocker=useBlocker(dirty||busy||pending||retry);
  useBeforeUnload(event=>{ if(dirty||busy||pending||retry) event.preventDefault(); });
  const current=accounts.data?.find(a=>a.ref===doc.accountRef);
  const canPublish=initial.own && !!current?.canPublish && !initial.restricted;
  const anchors=anchoredParagraphs(doc);
  const runs=textRuns((doc.paragraphs.length ? doc.paragraphs : [empty]).map(p=>({...p,material_id:anchors.has(p.id)?p.id:null})),spaces);
  const body=runs.map(run=>run.text).join('\n\n');
  function change(patch:Partial<WorkDocument>) {
    setDoc({...doc,...patch});
    setMessage('');
  }
  function updateRun(run:Run,value:string) {
    const first=run.paragraphs[0]!;
    const next=first.material_id ? {rows:[{id:first.id,text:value}],separators:new Map<string,string>()} : changedRun(run,value);
    const paragraphs=doc.paragraphs.slice();
    paragraphs.splice(run.index,run.paragraphs.length,...next.rows.map(({id,text})=>({id,text})));
    setSpaces(new Map([...spaces,...next.separators]));
    change({paragraphs});
  }
  function insert(text:string) {
    const field=pen.current?.isConnected ? pen.current : paper.current?.querySelector('textarea');
    if(locked||!field) return;
    const run=runs.find(r=>r.key===field.dataset.run);
    if (!run) return;
    const pos=field.selectionStart;
    updateRun(run,field.value.slice(0,pos)+text+field.value.slice(field.selectionEnd));
    requestAnimationFrame(()=>{field.focus();field.setSelectionRange(pos+text.length,pos+text.length);});
  }
  async function save():Promise<Revision> {
    if(busy||composing||!initial.editable||checking||!doc.title.trim()) throw new Error('暂时不能保存');
    if(!dirty && revision) return revision;
    // Member save accepts plain fields only, even if the previous receipt
    // returned an ideaRef that the server maintains on its own.
    const document=admin ? {...doc,title:doc.title.trim()} : {
      ...newDocument(doc.title.trim()), paragraphs:doc.paragraphs, accountRef:doc.accountRef, tags:doc.tags,
    };
    const command=request.current??{requestId:crypto.randomUUID(),expectedRevision:saved.id,document};
    request.current=command;
    setBusy(true);setMessage('');
    try {
      const receipt=await (admin?saveAdmin:saveMember)(workId,command);
      request.current=null;
      setRetry(false);
      setSaved(receipt.revision);
      setRevision(receipt.revision);
      setDoc(receipt.revision.document);
      setTags(receipt.revision.document.tags.join(' '));
      refresh();
      return receipt.revision;
    } catch(error) {
      const answered=error instanceof ApiError && error.answered;
      if(answered) request.current=null;
      setRetry(!answered);
      const stale=error instanceof ApiError && error.failure.kind==='http' && error.failure.status===409;
      setConflict(stale);
      setMessage(stale
        ? '版本冲突。服务器已有新版，请保留本地编辑并重新读取。' : answered?'稿件未保存，请核对内容后重试。':'保存结果还未确认，请沿用原请求重试。');
      throw error;
    } finally {setBusy(false);}
  }
  function submit(){void save().catch(()=>undefined);}
  async function publication() {
    const version=dirty ? await save() : saved;
    const account=accounts.data?.find(a=>a.canPublish && a.ref===version.document.accountRef);
    return {revisionId:version.id,title:version.document.title,account:account?{ref:account.ref,name:account.name,platform:'xhs' as const}:null};
  }
  function locate(id:string) {
    if(id==='title') return title.current?.focus();
    const target=id.replace(/^body:/,'');
    const run=runs.find(r=>r.spans.some(span=>span.id===target));
    const span=run?.spans.find(row=>row.id===target);
    const field=Array.from(paper.current?.querySelectorAll('textarea')??[]).find(el=>el.dataset.run===run?.key);
    if(field&&span){field.focus();field.setSelectionRange(span.start,span.end);}
  }
  const disabled=busy||checking||composing||retry||!doc.title.trim()||initial.restricted||conflict;
  const aside=panel && <>
    <div className={s.lid}><button className={css.small} disabled={pending} onClick={()=>show(null)}><StudioIcon name="back"/>回到写作</button>
      <span className={s.sideTitle}>{panels[panel]}</span></div>
    {panel==='delivery' && <HistoryDelivery workId={workId} domain={domain} title={doc.title} body={body} tags={doc.tags}
      accountName={current?.name} publications={initial.publications} canPublish={canPublish}
      disabled={disabled || !!template} existingVersion={!dirty} onRegistered={refresh} saveCurrent={publication}
      admin={admin&&!initial.restricted?{ document:doc, saveCurrent:save, onPending:setPublishing,
        onSkipBridge:()=>change({bridge:{skip:true,sentence:null,afterParagraph:null}}) }:undefined}/>}
    {panel==='history' && <HistoryPicker domain={domain} memberRef={memberRef} role={role} workId={workId}
      title={doc.title} context={body} onInsert={insert}/>}
    {panel==='review' && <div className={s.panel}><ReviewPanel textOnly lines={draftLines(doc).filter(l=>l.kind==='body'||l.kind==='title')} onLocate={locate} onClose={()=>show(null)}/></div>}
  </>;
  return <StudioDesk heading={<>
    <Link className={s.back} to={writingUrl(domain)}><StudioIcon name="back"/>我的创作</Link>
    <Link className={s.related} to={writingUrl(domain)+'&hub=history'}>历史稿件</Link>
    {plan && <Link className={s.related} to={writingUrl(domain,plan)}>回原写案</Link>}
  </>} tabs={<>
    <button disabled={pending} aria-pressed={!panel} onClick={()=>show(null)}>写作</button>
    {initial.editable && <button disabled={pending} aria-pressed={panel==='history'} onClick={()=>show('history')}>找素材</button>}
    {!initial.restricted && <button disabled={pending} aria-pressed={panel==='review'} onClick={()=>show('review')}>发布前审稿</button>}
  </>} actions={<>
    {initial.editable && <button className={css.saved} disabled={disabled&&!retry||busy||!dirty&&!retry||pending}
      aria-label={retry?'沿用原请求重试':'保存稿件'} onClick={submit}>{retry?'沿用原请求重试':busy?'保存中':dirty?'保存稿件':'✓ 已保存'}</button>}
    <button className={css.deliver} disabled={pending} onClick={()=>show('delivery')}>检查与交付 <StudioIcon name="arrow"/></button>
  </>} notices={<>
    {(message||conflict) && <InlineNotice tone="warning" action={conflict?
      <button onClick={()=>{if(window.confirm('放弃本地修改，重新读取最新版本？')) window.location.reload();}}>重新读取</button>:undefined}>
      {message || '服务器已有新版本。'}</InlineNotice>}
    {initial.restricted && <InlineNotice tone="warning">稿件有已撤回或受限来源，暂时无法编辑或交付。</InlineNotice>}
    {blocker.state==='blocked' && <HubDialog title="离开历史稿件？" close={()=>blocker.reset()}>
      <p>{busy||retry||pending?'请先确认当前操作的结果。':'当前修改还没有保存。'}</p>
      <button className={css.small} onClick={()=>blocker.reset()}>继续编辑</button>
      {!busy&&!retry&&!pending && <button className={css.deliver} onClick={()=>blocker.proceed()}>放弃修改并离开</button>}
    </HubDialog>}
  </>} aside={aside} panel asideLabel={panel?panels[panel]:'交付'} footer={<>
    <span className={css.stats}>{count(body.replace(/\s/g,''))} 字 · {initial.editable?'可编辑':'只读'}{plan?' · 独立交付副本':''}</span>
    {plan && <Link className={s.related} to={writingUrl(domain,plan)+'&delivery=1'}>回原写案看图文</Link>}
    {admin&&initial.editable && <SaveStructuralTemplate workId={workId} domainRef={domain} pending={template} onPending={saveTemplate}
      saveCurrent={save} disabled={disabled||publishing} blocked={false} onResetBlock={()=>{}}/>}
  </>}>
    <div className={css.paper} data-layout={panel?'panel':'focus'} onCompositionStart={()=>compose(true)} onCompositionEnd={()=>compose(false)}
      onKeyDown={e=>{if((e.metaKey||e.ctrlKey)&&e.key==='s'){e.preventDefault();if(!locked&&dirty&&!composing&&!conflict)submit();}}}>
      <div className={css.meta}><div className={css.identity}><span className={css.badge}>小红书图文</span><span className={css.sep}/>
        <select aria-label="发布账号" value={doc.accountRef??''} disabled={locked||!accounts.data} onChange={e=>change({accountRef:e.target.value||null})}>
          <option value="">未选账号</option>
          {doc.accountRef&&!current && <option value={doc.accountRef} disabled>{accounts.isPending?'读取账号中…':'账号待核对'}</option>}
          {accounts.data?.map(a=><option key={a.ref} value={a.ref} disabled={!a.canPublish}>{a.name}</option>)}
        </select>
        {accounts.isError && <button className={css.small} onClick={()=>void accounts.refetch()}>重新读取账号</button>}
      </div><span className={s.kind}>{plan?'交付副本':'历史稿件'}</span></div>
      <div className={css.titleRow}><h1><textarea ref={title} rows={Math.max(1,doc.title.split('\n').length)} style={{fieldSizing:'content'}} aria-label="历史稿件标题" value={doc.title} readOnly={locked}
        onChange={e=>change({title:e.target.value})}/></h1></div>
      <div className={css.metrics}><progress aria-label="标题字数" max={20} value={Array.from(doc.title).length}/>{count(doc.title)} / 20</div>
      {admin&&!initial.restricted&&<HistoryContext domain={domain} workId={workId} memberRef={memberRef} doc={doc}/>}
      <div ref={paper} className={css.bodyStage}>{runs.map((run,i)=><div className={css.paragraph} data-continuous={runs.length===1} key={run.key}>
        <textarea className={css.prose} aria-label={runs.length===1?'正文':'正文第 '+(i+1)+' 部分'} data-run={run.key} rows={1}
          placeholder="从这里开始写。" value={run.text} readOnly={locked} onFocus={e=>{pen.current=e.currentTarget;}}
          onChange={e=>updateRun(run,e.target.value)}/>
      </div>)}</div>
      <label className={s.tags}>话题<input value={tags} readOnly={locked} onChange={e=>{setTags(e.target.value); change({tags:e.target.value.split(/[\s，,]+/).filter(Boolean)});}} placeholder="添加话题"/></label>
    </div>
  </StudioDesk>;
}
