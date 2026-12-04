import { useState } from 'react';
import { ActionButton } from '../../../../shared/ActionButton';
import { ActionFeedback } from '../../../../shared/ActionFeedback';
import { InlineNotice } from '../../../../shared/InlineNotice';
import type { Drawer } from '../api';
import type { Commands } from '../useWorkspace';
import { inspectionUrl,record,ref,flag,array,str } from './inspectionApi';
import { useInspectionRead } from './useInspectionRead';
import { ReadFeedback } from './ResearchParts';
import styles from './TargetResearch.module.css';

interface Preview {
  targetRef:string;domainRef:string;
  works:{workRef:string;status:string}[];
  eligibleRefs:string[];truncated:boolean;
}
function decode(value:unknown):Preview{
  const r=record(value);return {
    targetRef:ref(r.targetRef),domainRef:ref(r.domainRef),
    works:array(r.works,value=>{const w=record(value);return {workRef:ref(w.workRef),status:str(w.status)};}),
    eligibleRefs:array(r.eligibleRefs,ref),truncated:flag(r.truncated),
  };
}
const statusNames:Record<string,string>={requestable:'可补采',in_flight:'采集中',locator_unavailable:'缺少作品链接'};

export function ExactDetailGaps({data,params,commands,pending}:{data:Drawer;params:URLSearchParams;commands:Commands;pending:number}){
  const [open,setOpen]=useState(false);
  const target=data.target.targetRef;
  const location=inspectionUrl({targetRef:target,domain:params.get('domain')??'all',cutoff:null},'detail-gaps');
  const read=useInspectionRead(open?location:null,decode);
  const result=read.data;
  const count=(status:string)=>result?.works.filter(w=>w.status===status).length??0;
  const feedback=commands.feedback?.action==='detail-gaps-exact'?commands.feedback:null;
  return <section className={styles.gapScope} aria-label="补采详情">
    <div className={styles.gapHead}>
      <p><b>{pending}</b> 篇作品还没有详情</p>
      <ActionButton variant={open?'quiet':'outline'} aria-expanded={open} onClick={()=>setOpen(value=>!value)}>{open?'收起':'补采详情'}</ActionButton>
    </div>
    {open&&<div className={styles.gapBody}><ReadFeedback read={read}/>
      {result&&<>
        <div className={styles.inlineSummary}>
          <span>可补采 <b>{result.eligibleRefs.length}</b></span>
          <span>采集中 <b>{count('in_flight')}</b></span>
          <span>缺少作品链接 <b>{count('locator_unavailable')}</b></span>
        </div>
        {result.truncated&&<InlineNotice tone="warning">只列出了前 200 篇，补采完成后可以再次补采剩下的。</InlineNotice>}
        {result.works.length>0&&<div className={styles.previewList}><ul>{result.works.map(row=>{
          const work=data.catalog?.find(item=>item.publicRef===row.workRef);
          return <li key={row.workRef}><span>{work?.title??'标题待采集'}</span><span className={styles.meta}>{statusNames[row.status]??'—'}</span></li>;
        })}</ul></div>}
        {feedback&&<ActionFeedback state={feedback.unknown?'unconfirmed':feedback.applied?'accepted':'rejected'}>
          {feedback.unknown?'提交结果还没确认，可以再点一次补采来确认，不会重复提交。':feedback.applied?'已提交，采集完成后详情会自动更新。':feedback.text}
        </ActionFeedback>}
        <div className={styles.footer}>
          <span className={styles.meta}>按现有设置一并采集媒体和最多 30 条评论。</span>
          <ActionButton variant="primary" disabled={!result.eligibleRefs.length||commands.busy} onClick={()=>{
            void commands.run('detail-gaps-exact',{row_target_ref:target,domain_ref:result.domainRef,content_public_ref:result.eligibleRefs}).then(()=>{read.reload();});
          }}>补采 {result.eligibleRefs.length} 篇</ActionButton>
        </div>
      </>}
    </div>}
  </section>;
}
