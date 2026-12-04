import { useEffect,useRef,useState } from 'react';
import { ActionButton } from '../../../../shared/ActionButton';
import { InlineNotice } from '../../../../shared/InlineNotice';
import { decodeObservationComparison,decodeTrace,inspectionUrl,METRICS,type MetricKey } from './inspectionApi';
import { metricLabels,metricValue,moment,ruleName,sourceName } from './inspectionPresent';
import { Cutoff,Delta,EvidenceLink,MetricPicker,ReadFeedback,ResearchPanel } from './ResearchParts';
import { useTargetResearch } from './researchContext';
import { useInspectionRead } from './useInspectionRead';
import styles from './TargetResearch.module.css';

export function ObservationTracePanel({work}:{work:string}){
  const context=useTargetResearch();const [message,setMessage]=useState<string|null>(null);
  const rawMetric=context.params.get('inspect_metric');const metric:MetricKey=METRICS.includes(rawMetric as MetricKey)?rawMetric as MetricKey:'likes';
  const offset=Math.max(0,Number(context.params.get('inspect_trace_offset')??'0')||0);
  const read=useInspectionRead(inspectionUrl(context.scope,`works/${work}/observations`,{offset}),decodeTrace);
  const left=context.params.get('inspect_left_observation');const right=context.params.get('inspect_right_observation');
  const compared=useInspectionRead(left&&right?inspectionUrl(context.scope,`works/${work}/observation-comparison`,{left,right}):null,decodeObservationComparison);
  useEffect(()=>{if(read.data)context.pinCutoff(read.data.knowledgeCutoff);},[read.data,context]);
  const selected=[left,right].filter((id):id is string=>id!==null);
  // Only the two selected identities/times survive pagination, never source bodies.
  const selectedTimes=useRef(new Map<string,number>());
  const clear=()=>{selectedTimes.current.clear();context.patch({inspect_left_observation:null,inspect_right_observation:null});setMessage(null);};
  const toggle=(id:string)=>{
    if(selected.includes(id)){const next=selected.filter(value=>value!==id);context.patch({inspect_left_observation:next[0]??null,inspect_right_observation:next[1]??null});setMessage(null);return;}
    if(selected.length===2){setMessage('最多选两条记录，请先取消一条。');return;}
    const times=new Map(selectedTimes.current);
    for(const observation of read.data?.observations??[])times.set(observation.observationRef,observation.observedEpochMs);
    if(selected.some(ref=>!times.has(ref))){setMessage('已选的记录不在这一页，请先清除选择再重选。');return;}
    const next=[...selected,id].sort((a,b)=>{const x=times.get(a),y=times.get(b);return x!==undefined&&y!==undefined?x-y:0;});
    selectedTimes.current=new Map(next.flatMap(ref=>{const epoch=times.get(ref);return epoch===undefined?[]:[[ref,epoch]];}));
    context.patch({inspect_left_observation:next[0]??null,inspect_right_observation:next[1]??null});setMessage(null);
  };
  const title=context.data.catalog?.find(item=>item.publicRef===work)?.title;
  const source=(item:{sourceKind:string;ruleSlot:string|null})=>{const kind=sourceName(item.sourceKind);const rule=item.ruleSlot?ruleName(item.ruleSlot):null;return rule&&rule!==kind?`${kind} · ${rule}`:kind;};
  return <ResearchPanel title="数据变化" actions={<EvidenceLink work={work}>查看原文</EvidenceLink>}>
    <h3 className={styles.panelSubject}>{title??'无标题'}</h3>
    <div className={styles.observationHead}>
      <div className={styles.toolbar}><MetricPicker value={metric} onChange={value=>context.patch({inspect_metric:value})}/></div>
      {read.data&&<Cutoff value={read.data.knowledgeCutoff}/>}
    </div>
    <ReadFeedback read={read}/>{message&&<InlineNotice>{message}</InlineNotice>}
    {compared.data&&<div className={styles.notice}>
      <p><span className={styles.meta}>{moment(compared.data.left.observedAt)} → {moment(compared.data.right.observedAt)}</span><br/>{metricLabels[metric]} <span className={styles.value}>{metricValue(compared.data.left.metrics[metric])} → {metricValue(compared.data.right.metrics[metric])}</span></p>
      <Delta value={compared.data.metrics[metric]}/>
    </div>}
    <ReadFeedback read={compared}/>
    {read.data&&<div className={styles.tableScroll} tabIndex={0} aria-label="这篇作品的历次记录"><table className={styles.table}>
      <colgroup><col className={styles.colPick}/><col className={styles.colTime}/><col/><col className={styles.colNumber}/><col className={styles.colRank}/></colgroup>
      <thead><tr><th aria-label="选择"/><th>时间</th><th>来源</th><th className={styles.alignEnd}>{metricLabels[metric]}</th><th className={styles.alignEnd}>排名</th></tr></thead>
      <tbody>{read.data.observations.map(item=><tr key={item.observationRef} data-selected={selected.includes(item.observationRef)}>
        <td className={styles.pickCell}><input className={styles.check} type="checkbox" aria-label={`选择 ${moment(item.observedAt)} 的记录`} checked={selected.includes(item.observationRef)} onChange={()=>toggle(item.observationRef)}/></td>
        <td><time className={styles.moment}>{moment(item.observedAt)}</time>{item.lateArrival&&<div className={styles.subline}>补录</div>}</td>
        <td><span className={styles.title}>{source(item)}</span>{item.targetName&&item.targetName!==context.data.target.name&&<div className={styles.subline}>来自「{item.targetName}」</div>}</td>
        <td className={`${styles.value} ${styles.alignEnd}`}>{metricValue(item.metrics[metric])}{item.metrics[metric].state==='known'&&item.metrics[metric].precision!=='exact'&&<div className={styles.meta}>约数</div>}</td>
        <td className={`${styles.value} ${styles.alignEnd}`}>{item.position??'—'}</td>
      </tr>)}</tbody>
    </table>{read.data.observations.length===0&&<p className={styles.empty}>还没有这篇作品的记录。</p>}</div>}
    <div className={styles.footer}><span className={styles.meta}>选两条记录可查看变化 · 已选 {selected.length} / 2</span><div className={styles.rowActions}>
      <ActionButton variant="quiet" disabled={selected.length===0} onClick={clear}>清除选择</ActionButton>
      <ActionButton variant="quiet" disabled={offset===0} onClick={()=>context.patch({inspect_trace_offset:String(Math.max(0,offset-50))})}>上一页</ActionButton>
      <ActionButton variant="quiet" disabled={read.data?.nextOffset==null} onClick={()=>{if(read.data?.nextOffset!=null)context.patch({inspect_trace_offset:String(read.data.nextOffset)});}}>下一页</ActionButton>
    </div></div>
  </ResearchPanel>;
}
