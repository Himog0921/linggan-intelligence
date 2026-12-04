import { useEffect,useState } from 'react';
import { ActionButton } from '../../../../shared/ActionButton';
import { InlineNotice } from '../../../../shared/InlineNotice';
import { array,flag,inspectionUrl,nullable,num,record,ref,str } from './inspectionApi';
import { DossierReadout } from './DossierReadout';
import { Cutoff,EvidenceLink,ReadFeedback,ResearchPanel } from './ResearchParts';
import { useTargetResearch } from './researchContext';
import { useInspectionRead } from './useInspectionRead';
import { moment } from './inspectionPresent';
import styles from './TargetResearch.module.css';

function decodeRelated(value:unknown){const r=record(value);return {workRef:ref(r.workRef),knowledgeCutoff:str(r.knowledgeCutoff),scannedCount:num(r.scannedCount),truncated:flag(r.truncated),retrievalBasis:str(r.retrievalBasis),candidates:array(r.candidates,value=>{const w=record(value);return {workRef:ref(w.workRef),title:nullable(w.title,str),publishedAt:nullable(w.publishedAt,str),temporalRelation:str(w.temporalRelation),selectionBasis:str(w.selectionBasis),materialAvailable:flag(w.materialAvailable)};})};}
export function RelatedWorksPanel({work}:{work:string}){
  const context=useTargetResearch();const [refs,setRefs]=useState<string[]>([]);const [message,setMessage]=useState<string|null>(null);
  const read=useInspectionRead(inspectionUrl(context.scope,`works/${work}/related`),decodeRelated);
  useEffect(()=>{if(read.data)context.pinCutoff(read.data.knowledgeCutoff);},[read.data,context]);
  const title=context.data.catalog?.find(item=>item.publicRef===work)?.title??'无标题';
  const select=(id:string)=>{if(refs.includes(id)){setRefs(refs.filter(value=>value!==id));setMessage(null);}else if(refs.length<2){setRefs([...refs,id]);setMessage(null);}else setMessage('最多选两篇，请先取消一篇。');};
  const open=()=>{if(refs.length===0)return;context.patch({inspect_works:[work,...refs].join(','),inspect_panel:'compare',inspect_work:null});};
  return <ResearchPanel title="相近旧作" actions={<EvidenceLink work={work}>查看原文</EvidenceLink>}>
    <div className={`${styles.facts} ${styles.subjectBlock}`}><h3 className={styles.panelSubject}>{title}</h3><DossierReadout work={work}/></div>
    <ReadFeedback read={read}/>{message&&<InlineNotice>{message}</InlineNotice>}
    {read.data&&<>
      <div className={styles.inlineSummary}><span>在该作者 <b>{read.data.scannedCount}</b> 篇作品中找到 <b>{read.data.candidates.length}</b> 篇相近内容</span><Cutoff value={read.data.knowledgeCutoff}/></div>
      {read.data.truncated&&<InlineNotice tone="warning">作品较多，只查找了其中一部分。</InlineNotice>}
      {read.data.candidates.length>0&&<div className={styles.tableScroll} tabIndex={0} aria-label="相近旧作"><table className={styles.table}>
        <colgroup><col className={styles.colPick}/><col/><col className={styles.colTime}/><col className={styles.colTag}/></colgroup>
        <thead><tr><th aria-label="选择"/><th>作品</th><th>发布时间</th><th>可读材料</th></tr></thead><tbody>
        {read.data.candidates.map(item=><tr key={item.workRef} data-selected={refs.includes(item.workRef)}>
          <td className={styles.pickCell}><input className={styles.check} type="checkbox" checked={refs.includes(item.workRef)} onChange={()=>select(item.workRef)} aria-label={`选择「${item.title??'无标题'}」`}/></td>
          <td><span className={styles.title}>{item.title??'无标题'}</span><div className={styles.subline}>{item.temporalRelation==='older'?'比当前作品早发布':'发布时间不确定'}<EvidenceLink work={item.workRef}/></div></td>
          <td className={styles.moment}>{moment(item.publishedAt)}</td>
          <td>{item.materialAvailable?'有':'暂无'}</td>
        </tr>)}
      </tbody></table></div>}
      {read.data.candidates.length===0&&<p className={styles.empty}>没有找到相近的旧作，可以返回作品列表手动挑选对比。</p>}
    </>}
    <div className={styles.footer}><span className={styles.meta}>选 1–2 篇与当前作品并排对比</span><ActionButton variant="primary" disabled={refs.length===0} onClick={open}>对比所选作品</ActionButton></div>
  </ResearchPanel>;
}
