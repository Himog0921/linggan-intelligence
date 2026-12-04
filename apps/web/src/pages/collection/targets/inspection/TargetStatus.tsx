import { Link } from 'react-router';
import type { Drawer } from '../api';
import { listHref } from '../useWorkspace';
import { number } from './inspectionPresent';
import styles from './TargetResearch.module.css';

type Tone='ok'|'busy'|'warn'|'idle';
const patrolStates:Record<string,[string,Tone]>={
  disabled:['未开启','idle'],waiting:['等待首次巡查','busy'],queued:['排队中','busy'],awaiting_producer:['等待采集工位','busy'],
  running:['巡查中','busy'],normal:['运行正常','ok'],partial:['上次巡查未完成','warn'],blocked:['巡查受阻','warn'],
};
const executionStates:Record<string,[string,Tone]>={
  queued:['有任务排队中','busy'],awaiting_producer:['任务等待采集工位','busy'],running:['任务执行中','busy'],blocked:['任务受阻','warn'],
};

/** One line answering “how is this target doing now”, from the inspector fields the drawer already reads. */
export function TargetStatus({data,params}:{data:Drawer;params:URLSearchParams}){
  const i=data.inspector;
  if(!i)return null;
  const [patrol,patrolTone]=patrolStates[i.patrol]??['状态未知','idle'];
  const execution=executionStates[i.execution];
  const pendingHref=listHref(params,{dtab:'works',wview:'list',catalog_filter:'pending',catalog_query:null,catalog_page:null,inspect_panel:null,inspect_work:null});
  const detailsKnown=i.works!==null&&i.details!==null;
  return <dl className={`${styles.facts} ${styles.status}`} aria-label="目标状态">
    <div><dt>巡查</dt><dd><span className={styles.statusDot} data-tone={patrolTone}/>{patrol}{execution&&<span className={styles.statusSub} data-tone={execution[1]}>{execution[0]}</span>}</dd></div>
    <div><dt>上次成功</dt><dd className={styles.moment}>{i.last??'暂无'}</dd></div>
    <div><dt>下次巡查</dt><dd className={styles.moment}>{i.next??(i.patrol==='disabled'?'—':'未排定')}</dd></div>
    <div><dt>上次结果</dt><dd>{i.hits===null?'—':<>抓到 <b>{number(i.hits)}</b> 篇{i.latestNew!==null&&i.latestNew>0?<>，新 <b>{number(i.latestNew)}</b> 篇</>:''}</>}</dd></div>
    <div><dt>作品详情</dt><dd>{detailsKnown?<><b>{number(i.details)}</b> / {number(i.works)} 篇已取得</>:'—'}
      {i.missing!==null&&i.missing>0&&<Link className={styles.statusLink} to={pendingHref}>{number(i.missing)} 篇待补</Link>}
      {i.blocked!==null&&i.blocked>0&&<span className={styles.statusSub} data-tone="warn">{number(i.blocked)} 篇无法采集</span>}
      {i.quarantined!==null&&i.quarantined>0&&<span className={styles.statusSub} data-tone="warn">{number(i.quarantined)} 条待人工核对</span>}
    </dd></div>
  </dl>;
}
