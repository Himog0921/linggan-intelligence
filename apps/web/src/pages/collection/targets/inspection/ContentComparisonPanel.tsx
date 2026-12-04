import { useEffect,useRef,useState } from 'react';
import { comparisonIntent,setComparisonIntent,useComparisonIntent,type ComparisonPayload } from './comparisonCommand';
import { ApiError, requestJson, isRecord } from '../../../../shared/api';
import { ActionButton } from '../../../../shared/ActionButton';
import { DossierReadout } from './DossierReadout';
import { DossierBlocks } from '../../../corpus/evidence/DossierBlocks';
import { type DossierView,decodeDossier } from './dossierModel';
import { inspectionUrl, array, flag, nullable, num, record, ref, str } from './inspectionApi';
import { EvidenceLink, ReadFeedback } from './ResearchParts';
import { useTargetResearch } from './researchContext';
import { useInspectionRead } from './useInspectionRead';
import { InlineNotice } from '../../../../shared/InlineNotice';
import styles from './TargetResearch.module.css';

type Citation = {workRef:string;citationId:string};
type Claim = {kind:string;statement:string;targetCitations:Citation[];referenceCitations:Citation[]};
type Analysis = {relation:string;claims:Claim[];limitations:string[];partial:boolean;methodVersion:string};
type Preview = {
  targetRef:string;workRefs:string[];knowledgeCutoff:string;materialRevisions:string[];
  partial:boolean;taskConfigRef:string|null;taskRevision:number|null;
  canStart:boolean;reasons:string[];methodVersion:string;
};
type ContentRead = {
  requestRef:string;batchRef:string;knowledgeCutoff:string;
  state:string;waitReason:string|null;failureCode:string|null;
  result:Analysis|null;materials:DossierView[];outdated:boolean;methodVersion:string;
};
function decodePreview(v:unknown):Preview{
  const r=record(v);
  return {targetRef:ref(r.targetRef),workRefs:array(r.workRefs,ref),knowledgeCutoff:str(r.knowledgeCutoff),
    materialRevisions:array(r.materialRevisions,str),partial:flag(r.partial),
    taskConfigRef:nullable(r.taskConfigRef,ref),taskRevision:nullable(r.taskRevision,num),
    canStart:flag(r.canStart),reasons:array(r.reasons,str),methodVersion:str(r.methodVersion)};
}
function citation(v:unknown):Citation {const r=record(v);return {workRef:ref(r.workRef),citationId:str(r.citationId)};}
function claim(v:unknown):Claim {const r=record(v);return {kind:str(r.kind),statement:str(r.statement),
  targetCitations:array(r.targetCitations,citation),referenceCitations:array(r.referenceCitations,citation)};}
function decodeResult(v:unknown):ContentRead {
  const r=record(v);return {requestRef:ref(r.requestRef),batchRef:ref(r.batchRef),knowledgeCutoff:str(r.knowledgeCutoff),
    state:str(r.state),waitReason:nullable(r.waitReason,str),failureCode:nullable(r.failureCode,str),
    result:nullable(r.result,value=>{const a=record(value);return {relation:str(a.relation),claims:array(a.claims,claim),
      limitations:array(a.limitations,str),partial:flag(a.partial),methodVersion:str(a.methodVersion)};}),
    materials:array(r.materials,decodeDossier),outdated:flag(r.outdated),methodVersion:str(r.methodVersion)};
}
const kindNames:Record<string,string>={
  shared_point:'共同表达',added_step:'补充步骤',added_example:'补充例子',
  added_condition:'增加适用条件',added_counterexample:'补充反例',
  changed_scene:'换了场景',expression_only:'表达调整',different_problem:'讨论的问题不同',
};
const relationNames:Record<string,string>={
  mostly_repeated:'主要表达重复',supplemented:'有实质补充',changed_angle:'处理角度改变',
  different_problem:'问题并不相同',undetermined:'目前无法确定',
};
const help:Record<string,string>={
  daily_budget_unconfigured:'还没有设置每日 AI 额度',
  model_configuration_unqualified:'AI 模型还没有配置好',
  executor_off:'AI 执行未开启',
  global_off:'AI 功能未开启',
  task_work_comparison_off:'内容对比任务未开启',
  task_not_connected:'还没有配置内容对比任务',
  egress_not_approved:'这些作品的内容未被允许发送给 AI',
  comparison_source_unavailable:'所选作品缺少可读的正文',
  comparison_source_changed:'正文已更新，请重新开始对比',
  comparison_requires_single_attempt:'内容对比任务的重试设置不符合要求',
  comparison_not_admitted:'这次对比没有被受理',
};
function explanation(value:string):string{return help[value]??'暂时无法开始对比，请到 AI 设置检查';}

export function ContentComparisonPanel(){
  const context=useTargetResearch();
  return <Comparison key={context.selected.join(',')}/>;
}
function Comparison(){
  const context=useTargetResearch();
  const works=context.selected;
  const params=context.params;
  const key=JSON.stringify([context.scope.targetRef,context.scope.domain,works]);
  const intent=useComparisonIntent(key);
  const requestRef=intent?.requestRef??params.get('inspect_comparison_request');
  const pending=intent?.state==='pending';
  const unknown=intent?.state==='unknown';
  const [error,setError]=useState<string|null>(null);
  const mounted=useRef(false);
  useEffect(()=>{mounted.current=true;return()=>{mounted.current=false;};},[]);
  const previewPath=works.length>=2
    ?inspectionUrl(context.scope,'content-comparison/preview',{works:works.join(',')}):null;
  const preview=useInspectionRead(previewPath,decodePreview);
  const readPath=requestRef
    ?inspectionUrl(context.scope,'content-comparison/requests/'+requestRef):null;
  const read=useInspectionRead(readPath,decodeResult,true);
  const matched=read.data?.materials.map(material=>material.workRef).join(',')===works.join(',');
  const begin=async()=>{
    const previous=comparisonIntent(key);
    if(previous?.state==='pending')return;
    const input=preview.data;
    if(!previous){
      if(!input?.canStart||!input.taskConfigRef||input.taskRevision===null)return;
      if(input.workRefs.join(',')!==works.join(',')){setError('所选作品已变化，请稍后再试。');return;}
    }
    const payload:ComparisonPayload|null=previous?.payload??(input?.taskConfigRef&&input.taskRevision!==null?{
      commandRef:crypto.randomUUID(),targetRef:input.targetRef,domainRef:context.scope.domain==='all'?null:context.scope.domain,
      workRefs:[...input.workRefs],knowledgeCutoff:input.knowledgeCutoff,
      expectedMaterialRevisions:[...input.materialRevisions],taskConfigRef:input.taskConfigRef,
      expectedTaskRevision:input.taskRevision,
    }:null);
    if(!payload)return;
    setComparisonIntent(key,{payload,state:'pending'});setError(null);
    try{
      const output=await requestJson(
        inspectionUrl(context.scope,'content-comparison/requests',{as_of:payload.knowledgeCutoff}),
        {method:'POST',body:payload}
      );
      if(!isRecord(output)||typeof output.requestRef!=='string'
        ||!/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(output.requestRef))throw new Error('无法确认提交结果');
      const id=output.requestRef;
      setComparisonIntent(key,{payload,state:'applied',requestRef:id});
      if(mounted.current)context.patch({inspect_comparison_request:id,inspect_comparison_command:null});
    }catch(caught){
      if(caught instanceof ApiError&&caught.answered){
        const response=isRecord(caught.responseBody)?caught.responseBody:null;
        const reasons=response&&Array.isArray(response.reasons)?response.reasons.filter(v=>typeof v==='string') as string[]:[];
        setComparisonIntent(key,null);
        if(mounted.current)setError(reasons.length?`${[...new Set(reasons.map(explanation))].join('；')}。`:'这次对比没有被受理。');
      }else {
        // With an unknown response, keep the same command ID for an explicit retry.
        setComparisonIntent(key,{payload,state:'unknown'});
        if(mounted.current)setError('提交结果还没确认，可以重新提交，不会重复创建。');
      }
    }
  };
  const result=matched?read.data?.result:null;
  const blocked=!requestRef&&preview.data&&!preview.data.canStart;
  const stateName=(state:string)=>state==='succeeded'?'对比完成':state==='failed'?'对比失败':state==='cancelled'?'已取消':'已提交，等待执行';
  return <section className={styles.contentResearch} aria-label="内容异同">
    <div className={styles.contentResearchHead}>
      <div><h3>内容异同</h3><p className={styles.meta}>用 AI 对比所选作品的正文，找出重复和新增的内容。</p></div>
      <div className={styles.rowActions}>
        {!requestRef&&<ActionButton variant="outline" disabled={(!preview.data?.canStart&&!unknown)||pending||works.length<2} onClick={()=>{void begin();}}>
          {pending?'正在提交…':unknown?'重新提交':'开始对比'}</ActionButton>}
        {requestRef&&<><ActionButton variant="quiet" onClick={read.reload}>刷新结果</ActionButton>
          <ActionButton variant="quiet" onClick={()=>{setComparisonIntent(key,null);context.patch({inspect_comparison_request:null});}}>重新对比</ActionButton></>}
      </div>
    </div>
    {!requestRef&&<ReadFeedback read={preview}/>}
    {blocked&&<p className={styles.meta}>{`${[...new Set(preview.data!.reasons.map(explanation))].join('；')||'还没有可用的 AI 设置'}。`}</p>}
    {preview.data?.partial&&!blocked&&<p className={styles.meta}>部分作品正文不完整，结果只基于已有内容。</p>}
    {error&&<InlineNotice tone={unknown?'warning':'error'}>{error}</InlineNotice>}
    {requestRef&&<><ReadFeedback read={read}/>
      {matched&&read.data&&<>
        {read.data.outdated&&<InlineNotice tone="warning">正文已有更新，这份结果基于旧版本，可以重新对比。</InlineNotice>}
        <p className={styles.meta}>{stateName(read.data.state)}{read.data.failureCode?'，没有得出结果':''}</p>
        {result&&<><strong className={styles.relation}>{relationNames[result.relation]??'暂时无法判断'}</strong>
          {result.claims.length===0?<p className={styles.meta}>没有找到明确的内容差异。</p>:result.claims.map((item,index)=>
            <article className={styles.comparisonClaim} key={index}>
              <span className={styles.tag}>{kindNames[item.kind]??'内容差异'}</span>
              <p>{item.statement}</p>
              <div className={styles.claimSources}>
                <div><b>主作品原文</b>{item.targetCitations.map((citation,i)=><CitationExcerpt key={i} citation={citation} materials={read.data!.materials}/>)}</div>
                <div><b>对比作品原文</b>{item.referenceCitations.map((citation,i)=><CitationExcerpt key={i} citation={citation} materials={read.data!.materials}/>)}</div>
              </div>
            </article>)}
          {result.limitations.map((limitation,index)=><p key={index} className={styles.meta}>{limitation}</p>)}
        </>}
        {read.data.materials.map(material=><DossierReadout key={material.workRef} work={material.workRef} cutoff={read.data!.knowledgeCutoff}/>)}
      </>}
      {read.data&&!matched&&<InlineNotice tone="warning">所选作品已变化，这份结果不再适用，可以重新对比。</InlineNotice>}
    </>}
  </section>;
}
function CitationExcerpt({citation,materials}:{citation:Citation;materials:DossierView[]}){
  const source=materials.find(m=>m.workRef===citation.workRef)?.fragments.find(f=>f.citationId===citation.citationId);
  if(!source)return <InlineNotice tone="error">无法定位这段引用。</InlineNotice>;
  const page=source.sourceLocation?.page;
  return <div className={styles.claimExcerpt}><DossierBlocks blocks={[source.structure]} issues={source.issues}/><p className={styles.meta}>{page!==null&&page!==undefined?`第 ${page} 页 · `:''}<EvidenceLink work={citation.workRef}>查看原文</EvidenceLink></p>
    <details><summary>来源版本与截点</summary><p className={styles.meta}>{source.sourceRef} · {source.sourceVersion} · {source.unitRef??'原生材料'} · {source.readingRef??'原生版本'} · {source.knowledgeCutoff}</p></details>
  </div>;
}
