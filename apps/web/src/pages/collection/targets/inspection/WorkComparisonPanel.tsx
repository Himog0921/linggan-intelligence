import { useEffect,useState,type CSSProperties } from 'react';
import { ActionButton } from '../../../../shared/ActionButton';
import { InlineNotice } from '../../../../shared/InlineNotice';
import { MediaImage } from '../../../corpus/evidence/Media';
import { limitationCopy } from '../../../corpus/evidence/evidencePresent';
import { InspectorSelect as TargetSelect } from './InspectorSelect';
import { decodeWorkComparison,inspectionUrl,METRICS,type MetricKey,type Snapshot } from './inspectionApi';
import { age,metricLabels,metricValue,moment,number,reason } from './inspectionPresent';
import { Cutoff,EvidenceLink,MetricPicker,ReadFeedback,ResearchPanel } from './ResearchParts';
import { DossierReadout } from './DossierReadout';
import { ContentComparisonPanel } from './ContentComparisonPanel';
import { useTargetResearch } from './researchContext';
import { useInspectionRead } from './useInspectionRead';
import styles from './TargetResearch.module.css';

export function WorkComparisonPanel(){
  const context=useTargetResearch();const [message,setMessage]=useState<string|null>(null);
  const mode=context.params.get('inspect_mode')==='age_24h'?'age_24h':'current';
  const rawMetric=context.params.get('inspect_metric');
  const metric:MetricKey=METRICS.includes(rawMetric as MetricKey)?rawMetric as MetricKey:'likes';
  const read=useInspectionRead(context.selected.length>=2?inspectionUrl(context.scope,'work-comparison',{works:context.selected.join(','),mode}):null,decodeWorkComparison);
  const data=read.data;
  useEffect(()=>{if(data)context.pinCutoff(data.knowledgeCutoff);},[data,context]);
  const replace=(index:number,value:string)=>{
    if(context.selected.some((id,at)=>id===value&&at!==index)){setMessage('这篇已经在对比中，请换一篇。');return;}
    const next=[...context.selected];next[index]=value;setMessage(null);context.patch({inspect_works:next.join(','),inspect_comparison_request:null});
  };
  const references=data?.referenceStatistics[metric];
  const name=(id:string,index:number)=>context.data.catalog?.find(work=>work.publicRef===id)?.title??`作品 ${index+1}`;
  return <ResearchPanel title="并排对比" actions={<div className={styles.segmented} role="group" aria-label="对比口径">
    <button type="button" aria-pressed={mode==='current'} onClick={()=>context.patch({inspect_mode:'current'})}>最新数据</button>
    <button type="button" aria-pressed={mode==='age_24h'} onClick={()=>context.patch({inspect_mode:'age_24h'})}>发布后 24 小时</button>
  </div>}>
    <div className={styles.observationHead}>
      <div className={styles.toolbar}>
        {context.selected.length>1&&<TargetSelect label="主作品" value={context.selected[0]??''} options={context.selected.map((id,index)=>({value:id,label:name(id,index)}))} onChange={id=>context.patch({inspect_works:[id,...context.selected.filter(work=>work!==id)].join(','),inspect_comparison_request:null})}/>}
        <MetricPicker value={metric} onChange={next=>context.patch({inspect_metric:next})}/>
      </div>
      {data&&<Cutoff value={data.knowledgeCutoff}/>}
    </div>
    {message&&<InlineNotice>{message}</InlineNotice>}
    <ReadFeedback read={read}/>
    {context.selected.length<2?<div className={styles.empty}><strong>至少选择两篇作品</strong><p>返回作品列表继续勾选，已选的会保留。</p><ActionButton onClick={context.back}>返回选择</ActionButton></div>:data&&<>
      <div className={styles.compareScroll} tabIndex={0} aria-label="作品并排对比">
        <div className={styles.compareGrid} style={{'--compare-columns':data.items.length} as CSSProperties}>
          <div className={styles.compareRow}>{data.items.map((item,index)=><div className={styles.compareCell} key={item.workRef}>
            <div className={styles.compareCellHead}><span className={styles.tag} data-new={index===0}>{index===0?'主作品':`对比 ${index}`}</span><ActionButton variant="quiet" onClick={()=>context.toggle(item.workRef)}>移出</ActionButton></div>
            <WorkIntroduction item={item}/>
            {context.data.catalog&&<TargetSelect name={`replace-${index}`} label="换一篇" value={item.workRef} onChange={value=>replace(index,value)}
              options={context.data.catalog.map(work=>({value:work.publicRef,label:work.title??'无标题'}))}/>}
          </div>)}</div>
          <div className={styles.compareLabel}>{metricLabels[metric]}</div>
          <div className={styles.compareRow}>{data.items.map((item,index)=><div className={styles.compareCell} key={item.workRef}>
            <div className={styles.metricValue} data-focus={index===0}>{metricValue(item.metrics[metric])}</div>
            <div className={styles.meta}><time className={styles.moment}>{moment(item.metrics[metric].observedAt)}</time>{age(item.metrics[metric],item.publishedEpochMs)&&<> · {age(item.metrics[metric],item.publishedEpochMs)}</>}</div>
            {item.reasons.map(code=><p className={styles.meta} key={code}>{reason(code)}</p>)}
          </div>)}</div>
          <div className={styles.compareLabel}>其他指标</div>
          <div className={styles.compareRow}>{data.items.map(item=><div className={styles.compareCell} key={item.workRef}><dl className={styles.metricList}>{METRICS.filter(key=>key!==metric).map(key=><div key={key}><dt>{metricLabels[key]}</dt><dd className={styles.value} title={moment(item.metrics[key].observedAt)}>{metricValue(item.metrics[key])}</dd></div>)}</dl></div>)}</div>
          <div className={styles.compareLabel}>正文</div>
          <div className={styles.compareRow}>{data.items.map(item=><div className={styles.compareCell} key={item.workRef}>
            {item.resource&&<DossierReadout work={item.workRef} cutoff={data.knowledgeCutoff}/>}<p><EvidenceLink work={item.workRef}>查看原文</EvidenceLink></p>
          </div>)}</div>
        </div>
      </div>
      {references&&references.count>0&&<div className={styles.inlineSummary}><span>对比作品{metricLabels[metric]}中位数 <b>{number(references.median)}</b></span><span>共 <b>{references.count}</b> 篇（不含主作品）</span></div>}
      {context.data.target.kind==='creator'&&<ContentComparisonPanel/>}
    </>}
  </ResearchPanel>;
}

export function WorkIntroduction({item}:{item:Snapshot}){
  const resource=item.resource;const title=resource?.display.title??'无标题';
  const limitation=resource?.primaryLimitation;
  return <div className={styles.intro}>
    <MediaImage className={styles.cover} url={resource?.media.coverUrl??null} showStatus fallback="暂无封面"
      names={{loaded:`${title}的封面`,loading:'封面加载中',failed:'封面加载失败',absent:'暂无封面'}}/>
    <div><h3>{title}</h3><p className={styles.meta}>{resource?.display.creatorName??'作者未知'}</p><time className={`${styles.meta} ${styles.moment}`}>{moment(resource?.display.publishedAt??null)}</time>
      {!resource&&<p className={styles.meta}>这篇作品当前读不到。</p>}
      {limitation&&limitation!=='NONE'&&limitation!=='OTHER_LANES_NOT_EVALUATED'&&<p className={styles.meta}>{limitationCopy(limitation)}</p>}
    </div>
  </div>;
}
