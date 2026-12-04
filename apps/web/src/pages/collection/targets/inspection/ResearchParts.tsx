import { useEffect,useRef,type ReactNode } from 'react';
import { Link } from 'react-router';
import { ActionButton } from '../../../../shared/ActionButton';
import { IntelligenceIcon } from '../../../../shared/IntelligenceIcon';
import { LoadingState } from '../../../../shared/LoadingState';
import { InspectorSelect as TargetSelect } from './InspectorSelect';
import type { InspectionRead } from './useInspectionRead';
import { METRICS,type MetricKey,type Difference } from './inspectionApi';
import { duration,metricLabels,moment,number,reason } from './inspectionPresent';
import { useTargetResearch } from './researchContext';
import styles from './TargetResearch.module.css';

export function ResearchPanel({title,actions,children}:{title:string;actions?:ReactNode;children:ReactNode}){
  const context=useTargetResearch();const heading=useRef<HTMLHeadingElement>(null);
  useEffect(()=>{heading.current?.focus();},[title]);
  return <section className={styles.root} aria-label={title} onKeyDown={event=>{if(event.key==='Escape'){event.preventDefault();event.stopPropagation();context.back();}}}>
    <header className={styles.panelHead}>
      <ActionButton variant="quiet" onClick={context.back}><IntelligenceIcon name="back" size={16}/>返回</ActionButton>
      <h2 tabIndex={-1} ref={heading}>{title}</h2>
      {actions&&<div className={styles.panelActions}>{actions}</div>}
    </header>
    {children}
  </section>;
}
export function ReadFeedback<T>({read}:{read:InspectionRead<T>}){
  if(read.error)return <LoadingState phase="stale_error" subject="数据" error={read.error} retainsOld={read.stale} action={<ActionButton variant="quiet" onClick={read.reload}>重试</ActionButton>}/>;
  if(!read.pending)return null;
  return <LoadingState phase={read.data?'refreshing':'initial'} subject="数据"/>;
}
export function MetricPicker({value,onChange}:{value:MetricKey;onChange:(value:MetricKey)=>void}){
  return <TargetSelect name="inspection-metric" label="指标" value={value} onChange={next=>{if(METRICS.includes(next as MetricKey))onChange(next as MetricKey);}} options={METRICS.map(key=>({value:key,label:metricLabels[key]}))}/>;
}
export function Delta({value}:{value:Difference}){
  const comparable=value.comparable&&value.delta!==null;
  return <div className={styles.deltaCell}><b className={styles.delta} data-positive={comparable&&value.delta!>0} data-negative={comparable&&value.delta!<0}>{comparable?`${value.delta!>0?'+':''}${number(value.delta)}`:'—'}</b>
    <div className={styles.meta}>{comparable?duration(value.elapsedSeconds):value.reason?reason(value.reason):''}</div></div>;
}
export function EvidenceLink({work,children='原文'}:{work:string;children?:ReactNode}){
  const {scope}=useTargetResearch();const query=new URLSearchParams({work});if(scope.domain!=='all')query.set('domain',scope.domain);
  return <Link className={styles.link} to={`/corpus/evidence?${query}`} target="_blank" rel="noopener noreferrer" aria-label="在新标签页打开证据库">{children}<IntelligenceIcon name="external" size={14}/></Link>;
}
export function Cutoff({value}:{value:string}){return <span className={styles.cutoff}>数据截至 <time className={styles.moment}>{moment(value)}</time></span>;}
