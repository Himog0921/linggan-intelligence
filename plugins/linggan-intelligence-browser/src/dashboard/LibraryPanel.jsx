import React, { useEffect, useMemo, useRef, useState } from 'react';
import db from '../db/index.js';
import { commentStore } from '../db/commentStore.js';
import { createBackup, parseBackup, restoreLibrary } from '../db/libraryBackup.js';
import { downloadFile } from '../shared/utils.js';
import { commentThreads, site } from './libraryReview.js';
import { HealthPanel } from './HealthPanel.jsx';
import NeoSelect from '../shared/NeoSelect.jsx';

const labels = {notes:'作品',comments:'评论',authors:'博主',observations:'观察',mediaAssets:'媒体索引',observationHeads:'对比基线'};
const size = n => Number.isFinite(n) ? (n / 1048576).toLocaleString('zh-CN',{maximumFractionDigits:2})+' MB' : '未知';
function StoragePanel({ reload }) {
  const [stats,setStats] = useState(null);
  const [preview,setPreview] = useState(null);
  const [msg,setMsg] = useState('');
  const [busy,setBusy] = useState(false);
  async function refresh() {
    const counts = await Promise.all(Object.keys(labels).map(k=>db.table(k).count()));
    const estimate = await navigator.storage.estimate().catch(()=>({}));
    setStats({ counts,...estimate });
  }
  useEffect(()=>{refresh().catch(()=>setMsg('无法读取本机容量'));},[]);
  async function perform(action) {
    setBusy(true);
    setMsg('');
    try { await action(); }
    catch (e) {
      setMsg(e.name === 'QuotaExceededError' ? '本机空间不足，已取消写入。'
        : e.name === 'SyntaxError' ? '无法读取 JSON，请选择完整的备份。' : e.message || '操作未完成');
    } finally { setBusy(false); }
  }
  function exportBackup() {
    return perform(async()=>{
      const backup = await createBackup();
      const blob = new Blob([JSON.stringify(backup)]);
      downloadFile(blob,'灵感_资料备份_'+backup.exportedAt+'.json','application/json');
      setMsg('已提交备份下载 · '+size(blob.size));
    });
  }
  function inspect(file) {
    if (!file) return;
    setPreview(null);
    return perform(async()=>{
      const data = parseBackup(JSON.parse(await file.text()));
      setPreview({ data, name:file.name, plan:await restoreLibrary(data) });
    });
  }
  function confirm() {
    return perform(async()=>{
      const result = await restoreLibrary(preview.data,true);
      setPreview(null);
      setMsg('恢复完成，新增 '+Object.values(result).reduce((n,r)=>n+r.added,0)+' 条。已有记录已保留。');
      await Promise.all([refresh(),reload()]);
    });
  }
  const total = preview && Object.values(preview.plan).reduce((n,r)=>n+r.added,0);
  return <section className="library-body">
    <h3>存储概览</h3>
    {stats && <>
      <div className="library-facts">{Object.values(labels).map((label,i)=>
        <div key={label}>{label}<strong>{stats.counts[i].toLocaleString('zh-CN')}</strong></div>)}</div>
      <p>此扩展已用约 {size(stats.usage)} · 浏览器估计配额 {size(stats.quota)}</p>
    </>}
    <h3>备份与恢复</h3>
    <p>包含文字、评论、博主与观察记录，不含音视频原件与登录状态。</p>
    <div className="library-bar">
      <button className="toolbar-btn" disabled={busy} onClick={exportBackup}>下载资料备份</button>
      <label className="toolbar-btn">选择备份文件<input type="file" hidden accept=".json,application/json" disabled={busy}
        onChange={e=>{inspect(e.target.files[0]);e.target.value='';}}/></label>
    </div>
    {preview && <>
      <h3>恢复预览 · {preview.name}</h3>
      <p>{preview.data.quick ? '快速导出只恢复文件内已有资料，缺少的对比基线从下次采集开始。' : ''}
        仅添加缺失记录。相同编号或同一次观察保留本机内容。</p>
      <div className="library-facts">{Object.entries(preview.plan).map(([k,r])=>
        <div key={k}>{labels[k]}<strong>新增 {r.added}</strong>跳过 {r.skipped}</div>)}</div>
      <div className="library-bar">
        <button className="toolbar-btn" disabled={busy} onClick={()=>setPreview(null)}>取消</button>
        <button className="toolbar-btn primary" disabled={busy || total === 0} onClick={confirm}>确认恢复 {total} 条</button>
      </div>
    </>}
    <p role="status">{busy ? '处理中…' : msg}</p>
  </section>;
}

const commentClock = new Intl.DateTimeFormat('sv-SE', {
  timeZone: 'Asia/Shanghai', dateStyle: 'short', timeStyle: 'medium',
});

function Comment({row, thread}) {
  const stamp = row.publishedAt ? new Date(row.publishedAt) : null;
  const time = stamp && Number.isFinite(stamp.getTime()) ? stamp : null;
  const targetId = row.replyToCommentId;
  const target = targetId && thread.get(targetId);
  return <article id={'comment-' + row.commentId} className="library-comment">
    <b>{row.author || row.authorName || '作者未知'}</b>
    <small>点赞 {row.likes ?? '未知'}</small>
    <div>{row.text || '未记录文字'}</div>
    <div className="library-comment-meta">
      {time ? <time dateTime={time.toISOString()} title={row.publishedAtText || undefined}>{commentClock.format(time)}</time>
        : <span>{row.publishedAtText ? '平台显示 ' + row.publishedAtText : '发布时间未获取'}</span>}
      {row.level > 1 && (!targetId
        ? <span>直接回复对象未确认{row.replyToUserName && ' · 平台显示 ' + row.replyToUserName}</span>
        : target ? <a href={'#comment-' + targetId}>回复 {target.author || target.authorName || '该评论'}</a>
          : <span>直接回复对象未采到{row.replyToUserName && ' · 平台显示 ' + row.replyToUserName}</span>)}
    </div>
  </article>;
}

function CommentTree() {
  const [notes,setNotes] = useState([]);
  const [id,setId] = useState('');
  const [rows,setRows] = useState([]);
  const [mode,setMode] = useState('');
  const [search,setSearch] = useState('');
  const [limit,setLimit] = useState(30);
  const [message,setMessage] = useState('读取中…');
  useEffect(()=>{
    (async()=>{
      const ids = await db.comments.orderBy('noteId').uniqueKeys();
      const works = await db.notes.bulkGet(ids);
      setNotes(ids.map((key,i)=>({key,title:works[i]?.title,platform:works[i]?.platform})));
      setId(ids[0] || '');
      if (!ids.length) setMessage('暂无本机评论');
    })().catch(()=>setMessage('评论目录读取失败'));
  },[]);
  useEffect(()=>{
    if (!id) return;
    let current = true;
    setRows([]);setMessage('读取中…');
    commentStore.getByNoteId(id).then(list=>{
      if (current) {setRows(list);setMessage('');}
    }).catch(()=>{if(current)setMessage('本篇评论读取失败');});
    return ()=>{current=false;};
  },[id]);
  const threads = useMemo(()=>commentThreads(rows),[rows]);
  const visible = threads.filter(t=>!mode || (mode==='missing' ? t.coverage?.missing>0 : t.coverage?.expected==null));
  const options = notes.filter(n=>(n.key+' '+(n.title || '')).toLowerCase().includes(search.toLowerCase()));
  const firstKey = options[0]?.key;
  const selected = options.some(n=>n.key===id);
  useEffect(()=>{ if (!selected && firstKey) setId(firstKey); },[firstKey,selected]);
  return <section className="library-body">
    <div className="library-bar">
      <input className="history-search" placeholder="搜索作品标题或编号" value={search} onChange={e=>{setSearch(e.target.value);setLimit(30);}}/>
      <NeoSelect
        ariaLabel="选择评论作品"
        compact
        value={id}
        options={options.map((n) => ({ value: n.key, label: `${n.title || '作品'} · ${n.key}` }))}
        style={{ flex: 1, minWidth: '180px' }}
        onChange={(val) => { setId(val); setLimit(30); }}
      />
      <NeoSelect
        ariaLabel="回复缺口"
        compact
        value={mode}
        options={[
          { value: '', label: '全部楼层' },
          { value: 'missing', label: '有回复缺口' },
          { value: 'unknown', label: '回复数未知' },
        ]}
        onChange={(val) => { setMode(val); setLimit(30); }}
      />
    </div>
    {message ? <p>{message}</p> : !options.length ? <p>未找到作品</p> : <>
      <p>{site(rows[0]?.platform)} · {id} · 本机 {rows.length} 条评论 · 符合 {visible.length} 楼</p>
      {visible.slice(0,limit).map(t=>{
        const thread = new Map([t.parent, ...t.children].filter(Boolean).map(row => [row.commentId, row]));
        return <details className="library-thread" key={t.root}>
        <summary>{t.parent?.author || (t.parent ? '作者未知' : '主评论未采到')} · {t.parent?.text?.slice(0,68) || t.root}
          <small>已存回复 {t.children.length} · {t.coverage?.missing == null ? '应有数量未知' : '缺 '+t.coverage.missing+' 条'}</small></summary>
        {t.parent && <Comment row={t.parent} thread={thread}/>}
        <div className="library-replies">{t.children.map(r=><Comment key={r.id} row={r} thread={thread}/>)}</div>
      </details>;})}
      {visible.length>limit && <button className="toolbar-btn" onClick={()=>setLimit(limit+30)}>查看更多楼层</button>}
    </>}
  </section>;
}

export function LibraryPanel({reload}) {
  const ref = useRef(null);
  const [tab,setTab] = useState('');
  return <>
    <button className="history-open" onClick={()=>{setTab('资料备份');ref.current.showModal();}}>本机资料</button>
    <dialog className="history-dialog library-dialog" ref={ref} aria-label="本机资料" onClose={()=>setTab('')}>
      <header><strong>本机资料</strong><button className="toolbar-btn" onClick={()=>ref.current.close()}>关闭</button></header>
      <nav className="library-bar">{['资料备份','评论树','运行情况'].map(t=>
        <button key={t} aria-pressed={tab===t} className="toolbar-btn" onClick={()=>setTab(t)}>{t}</button>)}</nav>
      {tab==='资料备份' && <StoragePanel reload={reload}/>}
      {tab==='评论树' && <CommentTree/>}
      {tab==='运行情况' && <HealthPanel/>}
    </dialog>
  </>;
}
