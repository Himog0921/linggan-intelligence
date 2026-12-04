import { previousRound } from './useObservationRounds';
import { useEffect } from 'react';
import { ActionButton } from '../../../../shared/ActionButton';
import { InlineNotice } from '../../../../shared/InlineNotice';
import { InspectorSelect as TargetSelect } from './InspectorSelect';
import { decodeRoundComparison,decodeRoundResult,decodeRounds,inspectionUrl,METRICS,type MetricKey,type Round,type RoundWork } from './inspectionApi';
import { discoveryLabels,metricLabels,metricValue,moment,number,reason,ruleLabels,ruleName } from './inspectionPresent';
import { Cutoff,Delta,MetricPicker,ReadFeedback } from './ResearchParts';
import { useTargetResearch } from './researchContext';
import { useInspectionRead } from './useInspectionRead';
import styles from './TargetResearch.module.css';

export function KeywordRounds(){
  const context=useTargetResearch();const rules=context.data.rules??[];
  const rule=context.params.get('inspect_rule')||null;
  const comparing=context.params.get('inspect_round_view')==='compare';
  const offset=Math.max(0,Number(context.params.get('inspect_round_offset')??'0')||0);
  const page=useInspectionRead(inspectionUrl(context.scope,'rounds',{rule,offset}),decodeRounds);
  const left=context.params.get('inspect_left_round');const right=context.params.get('inspect_right_round');
  const result=useInspectionRead(right&&!comparing?inspectionUrl(context.scope,`rounds/${right}`):null,decodeRoundResult);
  const compared=useInspectionRead(left&&right&&comparing?inspectionUrl(context.scope,'round-comparison',{left,right}):null,decodeRoundComparison);
  const rawMetric=context.params.get('inspect_metric');const metric:MetricKey=METRICS.includes(rawMetric as MetricKey)?rawMetric as MetricKey:'likes';
  useEffect(()=>{
    if(!page.data)return;
    const updates:Record<string,string|null>={};
    if(!context.params.has('inspect_as_of'))updates.inspect_as_of=page.data.knowledgeCutoff;
    if(rule&&!context.params.has('inspect_rule'))updates.inspect_rule=rule;
    if(!right&&page.data.rounds[0])updates.inspect_right_round=page.data.rounds[0].roundRef;
    if(comparing&&!left){const newest=page.data.rounds.find(item=>item.roundRef===(right??page.data?.rounds[0]?.roundRef));
      const previous=previousRound(page.data.rounds,newest);
      if(previous)updates.inspect_left_round=previous.roundRef;}
    if(Object.keys(updates).length)context.patch(updates,true);
  },[page.data,rule,right,left,comparing,context]);
  const known=new Map((page.data?.rounds??[]).map(item=>[item.roundRef,item]));
  for(const item of [result.data?.round,compared.data?.left,compared.data?.right])if(item)known.set(item.roundRef,item);
  const options=[...known.values()].sort((a,b)=>b.observedEpochMs-a.observedEpochMs).map(item=>({value:item.roundRef,label:`${moment(item.observedAt)}${item.coverage==='complete'?'':' · 未完成'}`}));
  const cutoff=comparing?compared.data?.knowledgeCutoff:result.data?.knowledgeCutoff;
  const refresh=()=>context.patch({inspect_as_of:null,inspect_left_round:null,inspect_right_round:null,inspect_round_offset:null});
  return <section className={styles.root} aria-label="历次巡查">
    <div className={styles.observationHead}>
      <div className={styles.segmented} role="group" aria-label="查看方式">
        <button type="button" aria-pressed={!comparing} onClick={()=>context.patch({inspect_round_view:'latest'})}>单次结果</button>
        <button type="button" aria-pressed={comparing} onClick={()=>context.patch({inspect_round_view:'compare'})}>与上次对比</button>
      </div>
      <div className={styles.toolbar}>
        {(rules.length>1||rule!==null||(page.data?.rounds??[]).some(item=>item.ruleRef!==rules[0]?.ruleRef))&&<TargetSelect name="inspection-rule" label="巡查规则" value={rule??''} onChange={value=>context.patch({inspect_rule:value||null,inspect_left_round:null,inspect_right_round:null,inspect_round_offset:null})} options={[{value:'',label:'全部规则'},...rules.map(item=>({value:item.ruleRef,label:ruleName(item.slot)}))]}/>}
        <ActionButton variant="quiet" onClick={refresh}>刷新</ActionButton>
      </div>
    </div>
    <ReadFeedback read={page}/>
    {options.length>0&&<div className={`${styles.toolbar} ${styles.toolbarRow}`}>
      {comparing&&<TargetSelect name="inspection-left-round" label="上次" value={left??''} onChange={value=>context.patch({inspect_left_round:value||null})} options={[{value:'',label:'选择上次巡查'},...options.map(option=>({...option,disabled:option.value===right||(known.get(option.value)?.observedEpochMs??Infinity)>(known.get(right??'')?.observedEpochMs??-Infinity)}))]}/>}
      {comparing&&<span className={styles.meta} aria-hidden="true">→</span>}
      <TargetSelect name="inspection-right-round" label="巡查时间" value={right??''} onChange={value=>context.patch({inspect_right_round:value||null,inspect_left_round:null})} options={[{value:'',label:'选择巡查'},...options]}/>
      <MetricPicker value={metric} onChange={value=>context.patch({inspect_metric:value})}/>
      {cutoff&&<span className={styles.toolbarEnd}><Cutoff value={cutoff}/></span>}
    </div>}
    {page.data?.rounds.length===0&&<p className={styles.empty}>还没有巡查记录。</p>}
    {comparing&&!left&&right&&<InlineNotice>这次巡查之前没有同一规则的记录，换一次巡查或查看单次结果。</InlineNotice>}
    {comparing?<><ReadFeedback read={compared}/>{compared.data&&<>
      {compared.data.reasons.length>0&&<InlineNotice tone="warning">{compared.data.reasons.map(reason).join('；')}。</InlineNotice>}
      {conditions(compared.data.left)!==conditions(compared.data.right)&&<InlineNotice tone="warning">两次巡查设置不同，结果差异可能来自设置：上次 {conditions(compared.data.left)}；本次 {conditions(compared.data.right)}。</InlineNotice>}
      <p className={styles.roundCaption}><span>两次都在 <b>{number(compared.data.commonCount)}</b> 篇</span><span>本次新出现 <b>{number(compared.data.enteredCount)}</b> 篇</span><span>本次未出现 <b>{number(compared.data.absentCount)}</b> 篇</span></p>
      <div className={styles.tableScroll} tabIndex={0} aria-label="两次巡查作品对比"><table className={styles.table}>
        <colgroup><col/><col className={styles.colTag}/><col className={styles.colNumber}/><col className={styles.colNumber}/><col className={styles.colDelta}/></colgroup>
        <thead><tr><th>作品</th><th>情况</th><th className={styles.alignEnd}>上次{metricLabels[metric]}</th><th className={styles.alignEnd}>本次{metricLabels[metric]}</th><th className={styles.alignEnd}>变化</th></tr></thead>
        <tbody>{compared.data.rows.map(row=><tr key={row.workRef} data-selected={context.selected.includes(row.workRef)}>
          <td><WorkCell work={row.workRef} title={row.right?.title??row.left?.title??null} creator={row.right?.creator??row.left?.creator??null}/></td>
          <td><span className={styles.tag} data-new={row.discoveryLabel==='new_in_library'}>{discoveryLabels[row.discoveryLabel]??'—'}</span>
            {(row.left?.position!=null||row.right?.position!=null)&&<div className={styles.meta}>排名 {row.left?.position??'—'} → {row.right?.position??'—'}</div>}</td>
          <td className={`${styles.value} ${styles.alignEnd}`}>{row.left?metricValue(row.left.metrics[metric]):'—'}</td>
          <td className={`${styles.value} ${styles.alignEnd}`}>{row.right?metricValue(row.right.metrics[metric]):'—'}</td>
          <td className={styles.alignEnd}><Delta value={row.metrics[metric]}/></td>
        </tr>)}</tbody>
      </table></div>
      {compared.data.rows.length===0&&<p className={styles.empty}>
        {compared.data.left.coverage === 'complete' && compared.data.right.coverage === 'complete' && !compared.data.truncated
          && compared.data.left.hits === 0 && compared.data.right.hits === 0
          ? '两次巡查都没有抓到作品。'
          : '当前对比没有可展示的作品。'}
      </p>}
    </>}</>:<><ReadFeedback read={result}/>{result.data&&<>
      <p className={styles.roundCaption}><span>抓到 <b>{number(result.data.round.hits)}</b> 篇</span>{conditions(result.data.round)&&<span>{conditions(result.data.round)}</span>}{result.data.round.coverage!=='complete'&&<span data-tone="warn">巡查未完成</span>}</p>
      {result.data.truncated&&<InlineNotice tone="warning">作品较多，只列出了一部分。</InlineNotice>}
      {result.data.works.length > 0
        ? <SingleRound rows={result.data.works} metric={metric}/>
        : <p className={styles.empty}>{result.data.round.coverage === 'complete' && result.data.round.hits === 0 && !result.data.truncated
          ? '这次巡查没有抓到作品。'
          : '当前结果没有可展示的作品。'}</p>}
    </>}</>}
    {page.data&&(offset>0||page.data.nextOffset!==null)&&<div className={styles.footer}><span/><div className={styles.rowActions}>
      <ActionButton variant="quiet" disabled={offset===0} onClick={()=>context.patch({inspect_round_offset:String(Math.max(0,offset-50)),inspect_right_round:null,inspect_left_round:null})}>较新的巡查</ActionButton>
      <ActionButton variant="quiet" disabled={page.data.nextOffset===null} onClick={()=>{if(page.data?.nextOffset!=null)context.patch({inspect_round_offset:String(page.data.nextOffset),inspect_right_round:null,inspect_left_round:null});}}>更早的巡查</ActionButton>
    </div></div>}
  </section>;
}

function WorkCell({work,title,creator}:{work:string;title:string|null;creator:string|null}){
  const context=useTargetResearch();const picked=context.selected.includes(work);
  return <div className={styles.workCell}>
    <input type="checkbox" className={styles.check} checked={picked} aria-label={`将「${title??'这篇作品'}」加入对比`} onChange={()=>context.toggle(work)}/>
    <div className={styles.workCellCopy}>
      <button id={`round-work-${work}-trace`} type="button" className={styles.titleButton} title={title??undefined} onClick={()=>context.open('trace',work)}>{title??'无标题'}</button>
      {creator&&<div className={styles.subline}>{creator}</div>}
    </div>
  </div>;
}
function presence(row:RoundWork){
  if(row.libraryPresence==='new')return '新入库';
  if(row.libraryPresence==='unknown')return '入库待核对';
  if(row.firstSeenInScope===true)return '首次被该规则抓到';
  if(row.firstSeenInScope===false)return '再次出现';
  return '首次发现待核对';
}
function SingleRound({rows,metric}:{rows:RoundWork[];metric:MetricKey}){
  return <div className={styles.tableScroll} tabIndex={0} aria-label="本次巡查抓到的作品"><table className={styles.table}>
    <colgroup><col/><col className={styles.colRank}/><col className={styles.colNumber}/><col className={styles.colTag}/></colgroup>
    <thead><tr><th>作品</th><th className={styles.alignEnd}>排名</th><th className={styles.alignEnd}>{metricLabels[metric]}</th><th>情况</th></tr></thead>
    <tbody>{rows.map(row=><tr key={row.workRef}>
      <td><WorkCell work={row.workRef} title={row.title} creator={row.creator}/></td>
      <td className={`${styles.value} ${styles.alignEnd}`}>{row.position??'—'}</td>
      <td className={`${styles.value} ${styles.alignEnd}`}>{metricValue(row.metrics[metric])}</td>
      <td><span className={styles.tag} data-new={row.libraryPresence==='new'}>{presence(row)}</span></td>
    </tr>)}</tbody>
  </table></div>;
}
/** The settings a round ran with, as one plain phrase (empty when none were recorded). */
function conditions(round:Round):string{
  const c=round.conditions;const val=(key:string)=>typeof c[key]==='number'||typeof c[key]==='string'?String(c[key]):null;
  return [typeof c.ranking==='string'&&c.ranking!=='primary'&&ruleLabels[c.ranking]?`按${ruleLabels[c.ranking]}`:null,val('scrollRounds')&&`下滑 ${val('scrollRounds')} 屏`,val('maximumQuota')&&`最多 ${val('maximumQuota')} 篇`,val('publishedWithinDays')&&`近 ${val('publishedWithinDays')} 天发布`].filter(Boolean).join(' · ');
}
