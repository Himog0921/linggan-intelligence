import { Chart } from './LifecycleChart';
import { WorkResearchActions } from './inspection/TargetResearchContext';
import styles from './inspection/TargetResearch.module.css';
import { Review } from './LifecycleReview';
import { Link,useNavigate } from 'react-router';
import { InspectorSelect } from './inspection/InspectorSelect';
import type { Drawer } from './api';
import { listHref } from './useWorkspace';

// These are display coordinates and summaries of the already-qualified Rust point set.
// No input work is admitted, omitted, or re-qualified by the chart.
import { bucketPoints, exact, metricLabel } from './chartMath';

function State({ title, body }: { title: string; body?: string }) {
  return <section className="c-dw-section life-panel"><div className="life-state"><b>{title}</b>{body&&<p>{body}</p>}</div></section>;
}
export function LifecyclePanel({
  lifecycle,
  params,
}: {
  lifecycle: Drawer['lifecycle'];
  params: URLSearchParams;
}) {
  const navigate=useNavigate();
  if (lifecycle.state === 'invalid') return <State title="筛选条件无效" body="请重新选择时间范围或指标。" />;
  const p = lifecycle.projection;
  if (!p) return <State title="作品表现暂时读不到" body="请稍后刷新。" />;
  if (p.status === 'NOT_APPLICABLE') return <State title="只有创作者目标才有作品表现图" />;
  const distribution = params.get('life_chart') === 'distribution',
    week = params.get('life_grain') === 'week',
    buckets = bucketPoints(p.points, week),
    selected = p.points.find((v) => v.publicRef === params.get('life_work')),
    selectedBucket = !distribution ? buckets.find(b=>b.label===params.get('life_bucket')) : undefined,
    metric = metricLabel(p.metric);
  const viewParams = new URLSearchParams(params);
  viewParams.set('life_chart', distribution ? 'distribution' : 'trend');
  viewParams.set('life_grain', week ? 'week' : 'month');
  if (!selected) viewParams.delete('life_work');
  const exclusions: [string, number][] = ([
    ['作者未确认', p.exclusions.authorNotVerified],
    ['作者不符', p.exclusions.authorMismatch],
    ['缺少发布时间', p.exclusions.publishedAtNotQualified],
    ['不在所选时间范围', p.exclusions.outsideWindow],
    [`缺少${metric}数据`, p.exclusions.metricUnknown],
  ] as [string, number][]).filter(([, count]) => count > 0);
  const excluded = exclusions.reduce((sum, [, count]) => sum + count, 0);
  const recent = p.points.slice(-4).reverse();
  const coverage = (
    <div className={styles.coverage} aria-label="图表覆盖">
      <span>{p.linked!==null&&p.linked>0&&p.eligible===p.linked?<>全部 <b>{p.eligible}</b> 篇作品都在图中</>:<>图中 <b>{p.eligible}</b> 篇作品 · 作品{p.linked===null?`至少 ${p.lowerBound}`:`共 ${p.linked}`} 篇</>}</span>
      {(excluded > 0 || p.receipt.truncated) && <details className={styles.inlineDetails}>
        <summary>{excluded > 0 ? `${excluded} 篇未计入` : '作品未读完'}</summary>
        <ul>{exclusions.map(([label, count]) => <li key={label}>{label} {count} 篇</li>)}{p.receipt.truncated && <li>还有作品没有读取</li>}</ul>
      </details>}
    </div>
  );
  return (
    <section className={`c-dw-section life-panel ${styles.lifecycle}`} id="creator-lifecycle">
      <div className={styles.observationHead}>
        <div className={styles.toolbar} aria-label="图表条件">
          <InspectorSelect label="时间范围" value={p.window} options={[{value:'recent_90_days',label:'近 90 天'},{value:'all',label:'全部时间'}]} onChange={value=>navigate(listHref(viewParams,{life_work:null,life_bucket:null,life_window:value,life_metric:p.metric}))}/>
          <InspectorSelect label="指标" value={p.metric} options={[{value:'likes',label:'点赞'},{value:'comments',label:'评论'},{value:'collects',label:'收藏'},{value:'shares',label:'分享'}]} onChange={value=>navigate(listHref(viewParams,{life_work:null,life_window:p.window,life_metric:value}))}/>
        </div>
        <span className={styles.cutoff}>数据截至 <time className={styles.moment}>{p.asOf}</time></span>
      </div>
      <article className={`life-trend-panel ${styles.card} ${styles.chartCard}`}>
        {p.points.length ? (
          <Chart p={p} params={viewParams} distribution={distribution} week={week} buckets={buckets} note={coverage} />
        ) : <><div className="life-trend-head"><div><h2>作品表现</h2>{coverage}</div></div>
          <div className="life-state"><b>数据不足，暂时画不出图</b><p>作品需要有发布时间和{metric}数据。</p></div></>}
        {p.points.length > 0 && (distribution && selected ? (
          <aside className={`${styles.facts} ${styles.selectedWork}`} aria-label="选中作品">
            <div className={styles.sectionHead}><h3>{selected.title??'无标题'}</h3><Link className={styles.link} to={listHref(viewParams,{life_work:null},'creator-lifecycle')}>取消选择</Link></div>
            <p className={styles.meta}><time className={styles.moment}>{selected.date}</time> · {metric} <span className={styles.value}>{exact(selected.value)}</span></p>
            <div className={styles.rowActions}><WorkResearchActions work={selected.publicRef}/><Link className={styles.link} to={`/corpus/evidence?work=${selected.publicRef}`}>在证据库查看</Link></div>
          </aside>
        ) : <Review p={p} week={week} distribution={distribution} buckets={buckets} />)}
      </article>
      {selectedBucket ? <section className={styles.lifeTable} aria-label={`${selectedBucket.label} 计入图表的作品`}>
        <div className={styles.sectionHead}><h3>{selectedBucket.label} 计入图表的作品</h3>
          <Link className={styles.link} to={listHref(viewParams,{life_bucket:null},'creator-lifecycle')}>返回近期图中作品</Link></div>
        <table className={styles.table}>
          <thead><tr><th>作品</th><th className={styles.colTime}>发布时间</th><th className={`${styles.colNumber} ${styles.alignEnd}`}>{metric}</th><th className={`${styles.colActions} ${styles.alignEnd}`}>操作</th></tr></thead>
          <tbody>{selectedBucket.points.map(work=><tr key={work.publicRef}>
            <td><Link className={styles.titleLink} to={listHref(viewParams,{life_work:work.publicRef},'creator-lifecycle')}>{work.title??'无标题'}</Link></td>
            <td className={styles.moment}>{work.date}</td><td className={`${styles.value} ${styles.alignEnd}`}>{exact(work.value)}</td><td className={styles.alignEnd}><WorkResearchActions work={work.publicRef} similar={false}/></td>
          </tr>)}</tbody>
        </table>
      </section> : p.points.length > 0 && <section className={styles.lifeTable} aria-label="近期图中作品">
        <div className={styles.sectionHead}><h3>近期图中作品</h3></div>
        <table className={styles.table}>
          <thead><tr><th>作品</th><th className={styles.colTime}>发布时间</th><th className={`${styles.colNumber} ${styles.alignEnd}`}>{metric}</th></tr></thead>
          <tbody>{recent.map((v) => <tr key={v.publicRef}>
            <td><Link className={styles.titleLink} to={listHref(viewParams, { life_work: v.publicRef }, 'creator-lifecycle')}>{v.title ?? '无标题'}</Link></td>
            <td className={styles.moment}>{v.date}</td>
            <td className={`${styles.value} ${styles.alignEnd}`}>{exact(v.value)}</td>
          </tr>)}</tbody>
        </table>
      </section>}
      {selected && !distribution && (
        <aside className={`${styles.facts} ${styles.selectedWork}`} aria-label="选中作品">
          <div className={styles.sectionHead}><h3>{selected.title ?? '无标题'}</h3><Link className={styles.link} to={listHref(viewParams,{life_work:null},'creator-lifecycle')}>取消选择</Link></div>
          <p className={styles.meta}><time className={styles.moment}>{selected.date}</time> · {metric} <span className={styles.value}>{exact(selected.value)}</span></p>
          <div className={styles.rowActions}><WorkResearchActions work={selected.publicRef}/><Link className={styles.link} to={`/corpus/evidence?work=${selected.publicRef}`}>在证据库查看</Link></div>
        </aside>
      )}
    </section>
  );
}
