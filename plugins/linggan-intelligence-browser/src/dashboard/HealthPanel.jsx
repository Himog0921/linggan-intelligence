import React, { useEffect, useMemo, useState } from 'react';
import { COMMENT_STOP_REASONS } from '../platforms/douyin/commentTaskSupport.js';
import db from '../db/index.js';
import { PUBLIC_BROWSER_ORIGIN } from '../linggan/browserConfig.js';
import { LINGGAN_RUNTIME_ACTION } from '../linggan/runtimeActions.js';
import { selectorHealthForCheckIn, SELECTOR_HEALTH_STORAGE_KEY } from '../linggan/selectorHealthReport.js';
import { healthGroups, observationOutcome, runOutcome, site, source, outcomeLabels } from './libraryReview.js';
import NeoSelect from '../shared/NeoSelect.jsx';

const stamp = t => t ? new Date(t).toLocaleString('zh-CN',{hour12:false}) : '时间未知';
const names = {batchVideos:'批量作品',singleComments:'单篇评论',commentImageDownload:'评论配图下载',commentImages:'评论配图',batchNotes:'批量作品',batchComments:'批量评论',comments:'评论',metrics:'作品互动',
  note:'作品',author:'博主',comment_image:'评论配图',video:'视频',image:'图片',live_photo:'实况'};
const reasons = {...COMMENT_STOP_REASONS,comment_cap_reached:'达到评论上限',access_denied:'页面访问受限',risk_control:'平台验证',manual_stop:'手动停止',confirmed_empty:'已确认零评论',
  explicit_empty_state:'已确认零评论',cursor_stalled:'分页游标未前进',pagination_unknown:'分页状态未知',
  target_reached:'已达到采集目标',target_changed:'页面目标已变更',collection_error:'采集出错',
  comment_collection_failed:'评论读取失败',end_reached:'已读到末页',limit_reached:'达到本次上限',
  exhausted:'已读到末页',confirmed_zero:'确认零条',no_more:'已无更多内容',time_budget:'达到时间上限',
  api_unobserved:'未观察到接口数据',no_progress:'未取得新内容',comment_page_failed:'主评论读取失败',reply_page_failed:'回复读取失败'};
const categories = {unclassified:'其他检查项',profile_feed_container:'主页作品列表',comments_container:'评论区',
  author_profile_shell:'博主信息',note_detail_shell:'详情页',note_detail_ssr_state:'详情页数据',feed_container:'作品列表',comment_list:'评论列表',comment_item:'单条评论',note_detail:'作品详情',user_info:'博主信息'};
const origin = r => r.externalTaskId || r.triggerSource === 'scheduled' ? 'scheduled' : r.triggerSource || r.manualScope ? 'manual' : '';
const version = r => r.collectorVersion || '版本未知';

async function readHealth() {
  const records = [];
  await db.observations.each(r=>records.push({
    platform:r.platform,version:version(r),origin:r.origin,entry:names[r.kind],at:r.observedAt,
    outcome:observationOutcome(r),sample:r.noteId,reason:r.stopReason,
  }));
  await db.collectionRuns.each(r=>records.push({
    platform:r.platform,version:version(r),origin:origin(r),entry:'流程 · '+(names[r.taskType] || '其他采集'),
    outcome:runOutcome(r),at:r.startedAt,sample:r.collectionRunId,reason:r.stopReason || r.commentObservation?.stopReason,
    unattempted:r.unattempted,failed:r.itemsFailed,
  }));
  await db.mediaAssets.each(r=>records.push({
    platform:r.platform || (r.contentId?.startsWith('dy_') ? 'douyin' : r.contentId?.startsWith('xhs_') ? 'xhs' : ''),
    version:version(r),origin:r.origin,entry:'媒体 · '+(names[r.assetType] || '其他'),
    at:r.lastResolvedAt,sample:r.filename || r.contentId,reason:r.downloadStatus,
    outcome:({'失败':'failed','未执行':'skipped','下载中':'active','已提交':'submitted'})[r.downloadStatus] || 'unknown',
  }));
  const storage = chrome.storage.local;
  const checks = await selectorHealthForCheckIn({storage});
  const raw = (await storage.get(SELECTOR_HEALTH_STORAGE_KEY))[SELECTOR_HEALTH_STORAGE_KEY];
  const queue = PUBLIC_BROWSER_ORIGIN ? (await chrome.runtime.sendMessage({
    action: LINGGAN_RUNTIME_ACTION.GET_EXECUTION_STATION_STATUS,
  }).catch(()=>null))?.deliverySummary : null;
  return { records:records.sort((a,b)=>(b.at||0)-(a.at||0)), queue,
    checks:Object.entries(checks).map(([p,r])=>({p,at:raw?.[p]?.recordedAt,stale:r.staleCategories,missing:r.missingCategories,counts:r.failureCounts})) };
}

function Group({group:g,filter}) {
  const [limit,setLimit] = useState(20);
  const rows = g.samples.filter(r=>!filter || r.outcome===filter);
  if (!rows.length) return null;
  return <details className="library-thread">
    <summary>{site(g.platform)} · {g.entry} · {source(g.origin)} · {g.version}
      <small>{Object.entries(g.counts).filter(([k,n])=>n && (!filter || filter===k)).map(([k,n])=>outcomeLabels[k]+' '+n).join(' · ')}</small>
    </summary>
    {rows.slice(0,limit).map((r,index)=><div className="library-comment" key={index}>
      <b>{outcomeLabels[r.outcome]}</b> · {stamp(r.at)} · {r.sample}
      {r.reason && <small>{reasons[r.reason] || (/[一-龥]/.test(r.reason) ? r.reason : '原因待核对')}</small>}
      {r.unattempted != null && <small>未执行 {r.unattempted} 篇</small>}
      {r.failed != null && <small>失败 {r.failed} 篇</small>}
    </div>)}
    {rows.length>limit && <button className="toolbar-btn" onClick={()=>setLimit(limit+20)}>查看更多记录</button>}
  </details>;
}

export function HealthPanel() {
  const [health,setHealth] = useState(null);
  const [message,setMessage] = useState('读取中…');
  const [platform,setPlatform] = useState('');
  const [origin,setOrigin] = useState('');
  const [filter,setFilter] = useState('');
  const [since,setSince] = useState('');
  useEffect(()=>{readHealth().then(setHealth).catch(()=>setMessage('未能读取运行情况，请重新打开面板。'));},[]);
  const groups = useMemo(()=>healthGroups((health?.records || []).filter(r=>
    (!platform || r.platform===platform) && (!origin || r.origin===origin)
    && (!since || r.at>=new Date(since+'T00:00:00').getTime()))),[health,platform,origin,since]);
  if (!health) return <p className="library-body">{message}</p>;
  const q = health.queue;
  const oldest = q?.oldestPendingAt;
  return <section className="library-body">
    <h3>交付与页面检查</h3>
    <p>{!PUBLIC_BROWSER_ORIGIN ? '本机版 · 不使用正式工位队列' : !q ? '本工位队列暂不可读，请核对配对状态。'
      : '本工位待交付 '+q.pending+' 包 · 停止重试 '+q.terminal+' 包'+(q.pending ? ' · 最久等待 '+(oldest ? Math.max(0,Math.floor((Date.now()-oldest)/60000))+' 分钟' : '未知') : '')}</p>
    {health.checks.length ? health.checks.map(c=><p key={c.p}>{site(c.p)} · {stamp(c.at)} · {c.missing.length ?
      '未找到 '+c.missing.map(k=>(categories[k] || '其他检查项')+'（连续 '+(c.counts[k] ?? '未知')+' 次）').join('、') : '已检查的页面元素均可见'}
      {c.stale.length>0 && ' · 页面结构校验已超过 30 天，请核对采集结果。'}</p>) : <p>尚无页面结构检查记录</p>}
    <h3>采集与下载记录</h3>
    <div className="library-bar">
      <NeoSelect
        ariaLabel="平台范围"
        compact
        value={platform}
        options={[{ value: '', label: '全部平台' }, { value: 'douyin', label: '抖音' }, { value: 'xhs', label: '小红书' }]}
        onChange={setPlatform}
      />
      <NeoSelect
        ariaLabel="运行来源"
        compact
        value={origin}
        options={[{ value: '', label: '全部来源' }, { value: 'manual', label: '本机手动' }, { value: 'scheduled', label: '平台派发' }]}
        onChange={setOrigin}
      />
      <NeoSelect
        ariaLabel="结果筛选"
        compact
        value={filter}
        options={[{ value: '', label: '全部结果' }, ...Object.entries(outcomeLabels).map(([k, label]) => ({ value: k, label }))]}
        onChange={setFilter}
      />
      <label>起始日期 <input type="date" value={since} onChange={e=>setSince(e.target.value)}/></label>
    </div>
    <p>观察按读取次数，流程按批次，媒体按文件最新记录分别统计。已提交表示发起下载，文件是否保存需在浏览器中核对。</p>
    {groups.map(g=><Group key={g.key} group={g} filter={filter}/>)}
    {!groups.some(g=>!filter || g.counts[filter]) && <p>当前范围没有记录</p>}
  </section>;
}
