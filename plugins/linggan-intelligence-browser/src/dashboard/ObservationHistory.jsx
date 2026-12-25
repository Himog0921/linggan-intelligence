import React, { useEffect, useRef, useState } from 'react';
import { readObservations } from '../db/observations.js';
import { downloadFile, generateCsv } from '../shared/utils.js';
import NeoSelect from '../shared/NeoSelect.jsx';

const metricLabels = { likes:'赞', collects:'藏', comments:'评', shares:'分享' };
const source = row => row.origin === 'scheduled' ? '平台派发' : '本机手动';
const site = row => row.platform === 'douyin' ? '抖音' : '小红书';
const at = timestamp => timestamp == null ? '—' : new Date(timestamp).toLocaleString('zh-CN',{hour12:false});
const show = n => n ?? '—';
const signed = n => n > 0 ? '+' + n : show(n);
const kind = row => row.kind === 'metrics' ? '作品互动' : '评论';
const reasonLabels = { risk_control:'访问受限', access_denied:'访问受限', manual_stop:'主动停止',
  explicit_empty_state:'明确空评论', confirmed_empty:'明确空评论', target_reached:'达到上限',
  visible_comments_only:'仅已加载', comment_page_failed:'翻页中断', reply_page_failed:'回复中断',
  reply_gap:'回复有缺口', reply_counts_unknown:'回复数未知', cursor_stalled:'翻页停滞',
  comment_area_end:'已到末页', comment_cap_reached:'达到上限', no_progress:'加载停滞',
  count_mismatch:'数量待核对', identity_uncertain:'评论标识待核对', total_unknown:'总数未知',
  pagination_unknown:'末页待确认', no_new_comments:'连续无新增' };

function scope(row) {
  if (row.kind === 'metrics') return ({api:'接口',dom:'页面',mixed:'混合',initial_state:'页面数据'})[row.scope] || '详情';
  const depth = Array.isArray(row.depth) ? row.depth[1] : row.depth;
  const sort = ({ hot:'热门', latest:'最新', visible:'页面已加载' })[row.sort] || '页面顺序';
  return [row.incremental ? '增量' : '', row.limit ? '上限 ' + row.limit : '不限量', sort,
    depth ? '每楼最多 ' + depth + ' 条回复' : '展开回复'].filter(Boolean).join(' · ');
}

function values(row) {
  if (row.kind === 'metrics') return Object.keys(metricLabels).map(k=>metricLabels[k]+' '+show(row.values[k])).join(' · ');
  if (!row.usable) return row.unknown ? row.unknown + ' 条编号待核对' : '未确认数量';
  return '主评 ' + row.parents + ' · 回复 ' + row.replies + (row.unknown ? ' · 待核对 ' + row.unknown : '');
}

function delta(row) {
  if (row.kind === 'comments' && !row.usable) return '暂不可比';
  if (row.previousAt == null) return '首次记录';
  if (row.kind === 'metrics') {
    const keys = Object.keys(metricLabels).filter(k=>row.delta[k] != null);
    return keys.length ? keys.map(k=>metricLabels[k]+' '+signed(row.delta[k])).join(' · ') : '暂不可比';
  }
  return '新增 '+show(row.added)+' · 更新 '+show(row.updated)+' · 未变 '+show(row.unchanged)+' · 未见 '+show(row.unseen);
}

function exportHistory(rows, format) {
  const csv = format === 'csv';
  const headers = ['作品ID','平台','来源','观察时间','上次可比时间','类型','范围','停止原因','部分采集',
    '本次主评','本次回复','标识待核对','新增','更新','未变','本次未见','点赞','收藏','评论数','分享',
    '点赞变化','收藏变化','评论数变化','分享变化'];
  const data = csv ? generateCsv(headers, rows.map(r=>[
    r.noteId,site(r),source(r),at(r.observedAt),r.previousAt ? at(r.previousAt) : '',kind(r),scope(r),
    reasonLabels[r.stopReason] || r.stopReason,r.partial == null ? '' : r.partial ? '是':'否',
    r.usable ? r.parents : null,r.usable ? r.replies : null,r.unknown,r.added,r.updated,r.unchanged,r.unseen,
    ...Object.keys(metricLabels).map(k=>r.values?.[k]),...Object.keys(metricLabels).map(k=>r.delta?.[k]),
  ].map(v=>String(v ?? '')))) : JSON.stringify(rows,null,2);
  downloadFile(data, '灵感_观察记录_'+Date.now()+'.'+format, csv ? 'text/csv;charset=utf-8;' : 'application/json');
}

export function ObservationHistory() {
  const dialog = useRef(null);
  const [rows,setRows] = useState([]);
  const [query,setQuery] = useState('');
  const [origin,setOrigin] = useState('');
  const [type,setType] = useState('');
  const [message,setMessage] = useState('');
  const [limit,setLimit] = useState(50);
  useEffect(()=>{setLimit(50);},[query,origin,type]);
  const filtered = rows.filter(r=>(!type || type === r.kind) && (!origin || origin === r.origin)
    && r.noteId.includes(query.trim()));
  async function open() {
    setRows([]); setMessage('读取中…');setQuery('');setType('');setOrigin('');setLimit(50);
    dialog.current.showModal();
    try { setRows(await readObservations()); setMessage(''); }
    catch { setMessage('未能读取观察记录，请刷新数据面板。'); }
  }
  return <>
    <button type="button" className="history-open" onClick={open}>观察记录</button>
    <dialog ref={dialog} className="history-dialog" aria-label="观察记录" onClose={()=>setRows([])}>
      <header><strong>观察记录</strong><span>共 {filtered.length} 次</span>
        <button className="toolbar-btn" onClick={()=>dialog.current.close()}>关闭</button></header>
      <section className="history-filters">
        <input className="history-search" placeholder="按作品 ID 筛选" value={query} onChange={e=>setQuery(e.target.value)}/>
        <NeoSelect
          ariaLabel="观察来源"
          compact
          value={origin}
          options={[
            { value: '', label: '全部来源' },
            { value: 'manual', label: '本机手动' },
            { value: 'scheduled', label: '平台派发' },
          ]}
          onChange={setOrigin}
        />
        <NeoSelect
          ariaLabel="观察类型"
          compact
          value={type}
          options={[
            { value: '', label: '全部类型' },
            { value: 'comments', label: '评论' },
            { value: 'metrics', label: '作品互动' },
          ]}
          onChange={setType}
        />
        {['csv','json'].map(f=><button key={f} disabled={!filtered.length} className="toolbar-btn"
          onClick={()=>exportHistory(filtered,f)}>导出 {f.toUpperCase()}</button>)}
      </section>
      <div className="history-tip">同作品同范围对比 · 未见不代表已删除 · — 表示未知</div>
      <section className="history-list">
        {!filtered.length && <p className="history-empty">{message || (rows.length ? '当前筛选没有记录' : '升级后采集作品或评论，会从首次记录开始对比。')}</p>}
        {filtered.slice(0,limit).map(row=><article key={row.id}>
          <div><b>{site(row)} · {kind(row)}</b><small>{row.noteId}</small></div>
          <div><b>{at(row.observedAt)}</b><small>{source(row)}</small></div>
          <div><b>{values(row)}</b><small>{scope(row)}</small></div>
          <div><b>{delta(row)}</b><small>{[row.partial?'部分采集':'',reasonLabels[row.stopReason],
            row.previousAt ? '上次 '+at(row.previousAt) : ''].filter(Boolean).join(' · ')}</small></div>
        </article>)}
        {filtered.length>limit && <button className="toolbar-btn" onClick={()=>setLimit(limit+50)}>再看 50 条</button>}
      </section>
    </dialog>
  </>;
}
