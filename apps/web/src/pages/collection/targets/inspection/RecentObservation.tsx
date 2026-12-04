import { ActionButton } from '../../../../shared/ActionButton';
import { InspectorSelect } from './InspectorSelect';
import { METRICS,type MetricKey } from './inspectionApi';
import { metricLabels,metricValue,moment,number,reason } from './inspectionPresent';
import { MetricPicker,ReadFeedback } from './ResearchParts';
import { useTargetResearch } from './researchContext';
import { useObservationRounds } from './useObservationRounds';
import styles from './TargetResearch.module.css';

const LIST_LIMIT=5;
const pad=(value:number)=>String(value).padStart(2,'0');

export function RecentObservation(){
  const context=useTargetResearch();
  const {page,result,compared,previous,options,right}=useObservationRounds();
  const rawMetric=context.params.get('inspect_metric');
  const metric:MetricKey=METRICS.includes(rawMetric as MetricKey)?rawMetric as MetricKey:'likes';
  const round=result.data?.round;
  const discoveries=result.data?.works.filter(work=>work.firstSeenInScope===true)??[];
  const discoveryUnknown=result.data?.works.some(work=>work.firstSeenInScope===null)??false;
  const discoveryLimited=round?.coverage!=='complete'||result.data?.truncated||discoveryUnknown;
  const changes=(compared.data?.rows??[]).filter(row=>row.metrics[metric].comparable&&row.metrics[metric].delta!==null&&row.metrics[metric].delta!==0)
    .sort((a,b)=>Math.abs(b.metrics[metric].delta??0)-Math.abs(a.metrics[metric].delta??0));
  const hasComparable=compared.data?.rows.some(row=>row.metrics[metric].comparable)??false;
  const comparison=compared.data;
  const allComparable=comparison!==null&&comparison.comparisonState==='comparable'&&!comparison.truncated
    &&comparison.left.coverage==='complete'&&comparison.right.coverage==='complete'
    &&comparison.rows.every(row=>row.metrics[metric].comparable);
  const openRounds=(view:'latest'|'compare')=>context.open('rounds',undefined,view==='compare'?{inspect_round_view:'compare',inspect_left_round:previous?.roundRef??null}:{inspect_round_view:'latest'});
  const notes=[
    round&&round.coverage!=='complete'?'这次巡查没有完成，下面只是已取得的部分':null,
    result.data?.truncated?'作品较多，只列出了一部分':null,
    ...(compared.data?.reasons.map(reason)??[]),
  ].filter((note):note is string=>note!==null);
  return <section className={styles.root} aria-label="最近观察">
    <div className={styles.observationHead}>
      <div className={styles.toolbar}>
        {options.length>0&&<InspectorSelect label="巡查时间" value={right??''} options={options} onChange={value=>context.patch({inspect_right_round:value,inspect_left_round:null})}/>}
        {previous&&<span className={styles.meta}>对比上次 <time className={styles.moment}>{moment(previous.observedAt)}</time></span>}
      </div>
      <div className={styles.toolbar}>
        <MetricPicker value={metric} onChange={value=>context.patch({inspect_metric:value})}/>
        <ActionButton variant="quiet" onClick={()=>context.patch({inspect_as_of:null,inspect_right_round:null,inspect_left_round:null,inspect_round_offset:null})}>刷新</ActionButton>
      </div>
    </div>
    <ReadFeedback read={page}/><ReadFeedback read={result}/><ReadFeedback read={compared}/>
    {page.data?.rounds.length===0&&<p className={styles.empty}>还没有巡查记录。开启巡查或立即采一次后，这里会显示每次巡查的变化。</p>}
    {round&&<dl className={styles.readout} aria-label="本次巡查概况">
      <div><dt>本次抓到</dt><dd>{number(round.hits)}</dd></div>
      <div><dt>两次都在</dt><dd>{compared.data?number(compared.data.commonCount):'—'}</dd></div>
      <div><dt>本次新出现</dt><dd>{compared.data?number(compared.data.enteredCount):'—'}</dd></div>
      <div><dt>本次未出现</dt><dd>{compared.data?number(compared.data.absentCount):'—'}</dd></div>
    </dl>}
    {notes.length>0&&<p className={styles.notes} role="status">{notes.join('；')}。</p>}
    {round&&<div className={styles.recentColumns}>
      <section className={styles.card} aria-labelledby="recent-new-title">
        <div className={styles.cardHead}><span className={styles.identifier} aria-hidden="true">{pad(discoveries.length)}</span><h3 id="recent-new-title" className={styles.cardTitle}>首次发现</h3></div>
        {discoveries.length>0&&<ol className={styles.cardList}>{discoveries.slice(0,LIST_LIMIT).map(work=><li className={styles.recentWork} key={work.workRef}>
          <button id={`recent-${work.workRef}-trace`} type="button" className={styles.recentTitle} onClick={()=>context.open('trace',work.workRef)}>{work.title??'无标题'}</button>
          <div className={styles.recentMeta}>
            <span>{[work.libraryPresence==='new'?'新入库':work.libraryPresence==='existing'?'库里已有':'入库待核对',work.creator].filter(Boolean).join(' · ')}</span>
            <span className={styles.value}>{metricLabels[metric]} {metricValue(work.metrics[metric])}</span>
          </div>
        </li>)}</ol>}
        {discoveries.length>LIST_LIMIT&&<p className={styles.more}>另有 {discoveries.length-LIST_LIMIT} 篇</p>}
        {!result.pending&&result.data&&discoveries.length===0&&<p className={styles.recentEmpty}>{discoveryLimited?'已列出的作品中没有确认的首次发现':'这次巡查没有首次发现的作品'}</p>}
        <button id="recent-rounds-latest" type="button" className={styles.cardFoot} onClick={()=>openRounds('latest')}>本次全部作品<i aria-hidden="true">↗</i></button>
      </section>
      <section className={styles.card} aria-labelledby="recent-change-title">
        <div className={styles.cardHead}><span className={styles.identifier} aria-hidden="true">{pad(changes.length)}</span><h3 id="recent-change-title" className={styles.cardTitle}>{metricLabels[metric]}变化最大</h3></div>
        {changes.length>0&&<ol className={styles.cardList}>{changes.slice(0,LIST_LIMIT).map(row=>{const difference=row.metrics[metric];return <li className={styles.changeWork} key={row.workRef}>
          <div className={styles.changeCopy}>
            <button id={`recent-change-${row.workRef}-trace`} type="button" className={styles.recentTitle} onClick={()=>context.open('trace',row.workRef)}>{row.right?.title??row.left?.title??'无标题'}</button>
            <div className={styles.recentMeta}><span className={styles.value}>{metricValue(difference.left)} → {metricValue(difference.right)}</span></div>
          </div>
          <b className={styles.delta} data-positive={(difference.delta??0)>0} data-negative={(difference.delta??0)<0}>{(difference.delta??0)>0?'+':''}{number(difference.delta)}</b>
        </li>;})}</ol>}
        {changes.length>LIST_LIMIT&&<p className={styles.more}>另有 {changes.length-LIST_LIMIT} 篇有变化</p>}
        {!compared.pending&&changes.length===0&&<p className={styles.recentEmpty}>{!previous?'还没有可对比的上一次巡查':!compared.data?'—':hasComparable?(allComparable?'两次之间没有变化':'可对比的作品都没有变化'):'这项指标暂无可比数据'}</p>}
        {compared.data&&<button id="recent-rounds-compare" type="button" className={styles.cardFoot} onClick={()=>openRounds('compare')}>逐篇对比<i aria-hidden="true">↗</i></button>}
      </section>
    </div>}
  </section>;
}
