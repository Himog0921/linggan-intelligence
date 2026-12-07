import { useState } from 'react';
import { ActionButton } from '../../../../shared/ActionButton';
import { ActionFeedback } from '../../../../shared/ActionFeedback';
import { InlineNotice } from '../../../../shared/InlineNotice';
import type { Drawer } from '../api';
import { returnFields, type Commands } from '../useWorkspace';
import { inspectionUrl,record,ref,flag,array,str } from './inspectionApi';
import { useInspectionRead } from './useInspectionRead';
import { ReadFeedback } from './ResearchParts';
import styles from './TargetResearch.module.css';

interface Preview {
  targetRef:string;domainRef:string;
  works:{workRef:string;externalId:string;status:string}[];
  eligibleRefs:string[];truncated:boolean;
}
function decode(value:unknown):Preview{
  const r=record(value);return {
    targetRef:ref(r.targetRef),domainRef:ref(r.domainRef),
    works:array(r.works,value=>{const w=record(value);return {workRef:ref(w.workRef),externalId:str(w.externalId),status:str(w.status)};}),
    eligibleRefs:array(r.eligibleRefs,ref),truncated:flag(r.truncated),
  };
}
const statusNames:Record<string,string>={requestable:'可补采',in_flight:'采集中',locator_unavailable:'链接不可用'};

export function ExactDetailGaps({data,params,commands,pending}:{data:Drawer;params:URLSearchParams;commands:Commands;pending:number}){
  const [open,setOpen]=useState(false);
  const [retiring,setRetiring]=useState<string[]>([]);
  const target=data.target.targetRef;
  const location=inspectionUrl({targetRef:target,domain:params.get('domain')??'all',cutoff:null},'detail-gaps');
  const read=useInspectionRead(open?location:null,decode);
  const result=read.data;
  const count=(status:string)=>result?.works.filter(w=>w.status===status).length??0;
  const feedback=commands.feedback?.action==='detail-gaps-exact'?commands.feedback:null;
  const selected=result?.works.filter(w=>w.status!=='in_flight'&&retiring.includes(w.workRef)).map(w=>w.workRef)??[];
  const eligible=result?.eligibleRefs.filter(workRef=>!selected.includes(workRef))??[];
  return <section className={styles.gapScope} aria-label="补采详情">
    <div className={styles.gapHead}>
      <p><b>{pending}</b> 篇作品还没有详情</p>
      <ActionButton variant={open?'quiet':'outline'} aria-expanded={open} onClick={()=>setOpen(value=>!value)}>{open?'收起':'补采详情'}</ActionButton>
    </div>
    {open&&<div className={styles.gapBody}><ReadFeedback read={read}/>
      {result&&<>
        <div className={styles.inlineSummary}>
          <span>可补采 <b>{eligible.length}</b></span>
          <span>采集中 <b>{count('in_flight')}</b></span>
          <span>链接不可用 <b>{count('locator_unavailable')}</b></span>
        </div>
        {result.truncated&&<InlineNotice tone="warning">只列出了前 200 篇，补采完成后可以再次补采剩下的。</InlineNotice>}
        {result.works.length>0&&<div className={styles.previewList}><ul>{result.works.map(row=>{
          const work=data.catalog?.find(item=>item.publicRef===row.workRef);
          const title=work?.title??'标题待采集';
          return <li key={row.workRef}>
            <div className={styles.gapWork}>
              <span title={title}>{title}</span>
              <span className={styles.meta}>{row.externalId}</span>
            </div>
            <span className={styles.rowActions}>
              <span className={styles.meta}>{statusNames[row.status]??'—'}</span>
              {row.status!=='in_flight'&&<input type="checkbox" className={styles.check} checked={selected.includes(row.workRef)}
                disabled={commands.busy} aria-label={`确认「${title}」已失效，作品 ID ${row.externalId}`}
                onChange={event=>setRetiring(event.target.checked?[...retiring,row.workRef]:retiring.filter(ref=>ref!==row.workRef))}/>}
            </span>
          </li>;
        })}</ul></div>}
        {feedback&&<ActionFeedback state={feedback.unknown?'unconfirmed':feedback.applied?'accepted':'rejected'}>
          {feedback.unknown?'提交结果还没确认，可以再点一次补采来确认，不会重复提交。':feedback.applied?'已提交，采集完成后详情会自动更新。':feedback.text}
        </ActionFeedback>}
        <div className={styles.footer}>
          <span className={styles.meta}>失效仅限已确认下架或转私密。补采含媒体和最多 30 条评论。</span>
          <div className={styles.rowActions}>
            <ActionButton disabled={!selected.length||commands.busy} onClick={()=>{
              void commands.run('retire-materials',{...returnFields(params),row_target_ref:target,content_public_ref:selected}).then(applied=>{
                if (applied) setRetiring([]);
                read.reload();
              });
            }}>确认失效{selected.length ? ` ${selected.length} 篇` : ''}</ActionButton>
            <ActionButton variant="primary" disabled={!eligible.length||commands.busy} onClick={()=>{
              void commands.run('detail-gaps-exact',{row_target_ref:target,domain_ref:result.domainRef,content_public_ref:eligible}).then(()=>{read.reload();});
            }}>补采 {eligible.length} 篇</ActionButton>
          </div>
        </div>
      </>}
    </div>}
  </section>;
}
