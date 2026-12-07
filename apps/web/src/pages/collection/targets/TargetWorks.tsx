import { useState } from 'react';
import { Link,useNavigate } from 'react-router';
import { ActionButton } from '../../../shared/ActionButton';
import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import type { CatalogWork,Drawer } from './api';
import { InspectorSelect as TargetSelect } from './inspection/InspectorSelect';
import { useOptionalTargetResearch } from './inspection/researchContext';
import { ExactDetailGaps } from './inspection/ExactDetailGaps';
import { listHref,type Commands } from './useWorkspace';
import styles from './inspection/TargetResearch.module.css';

const PAGE_SIZE=25;
const detailStates:Record<string,string>={complete:'已取得',pending:'待采集',retry_pending:'稍后重试',input_blocked:'链接受阻',budget_exhausted:'已停重试',retired:'已失效'};
const filters=[{value:'all',label:'全部作品'},{value:'pending',label:'详情未取得'},{value:'complete',label:'详情已取得'},{value:'patrol_new',label:'巡查新发现'}];

function needsDetail(work:CatalogWork) { return !work.complete && work.detailState !== 'retired'; }

function matches(work:CatalogWork,filter:string,needle:string){
  const kept=filter==='pending'?needsDetail(work):filter==='complete'?work.complete:filter==='patrol_new'?work.source==='patrol':true;
  return kept&&(!needle||work.externalId.toLowerCase().includes(needle)||(work.title?.toLowerCase().includes(needle)??false));
}

export function Works({data,params,commands}:{data:Drawer;params:URLSearchParams;commands:Commands}){
  const creator=data.target.kind==='creator';
  const navigate=useNavigate();
  const [query,setQuery]=useState(params.get('catalog_query')??'');
  const research=useOptionalTargetResearch();
  const works=data.catalog;
  if(!works)return <section className={`c-dw-section ${styles.works}`}><p className={styles.empty}>作品列表暂时读不到，请稍后刷新。</p></section>;
  const filter=params.get('catalog_filter')??'all';
  const needle=(params.get('catalog_query')??'').trim().toLowerCase();
  const matching=works.filter(work=>matches(work,filter,needle));
  const pages=Math.max(1,Math.ceil(matching.length/PAGE_SIZE));
  const page=Math.min(Math.max(0,Math.floor(Number(params.get('catalog_page'))||0)),pages-1);
  const visible=matching.slice(page*PAGE_SIZE,(page+1)*PAGE_SIZE);
  const pending=works.filter(needsDetail).length;
  const domain=params.get('domain');
  const evidenceHref=(work:string)=>`/corpus/evidence?${domain&&domain!=='all'?`domain=${encodeURIComponent(domain)}&`:''}work=${work}`;
  const filtered=filter!=='all'||needle!=='';
  return <section className={`c-dw-section ${styles.works}`} id="target-works" aria-label="作品列表">
    <form className={styles.catalogFilter} role="search" onSubmit={event=>{event.preventDefault();navigate(listHref(params,{catalog_query:query.trim()||null,catalog_page:null}));}}>
      <input type="search" name="catalog_query" value={query} onChange={event=>setQuery(event.target.value)} placeholder="搜索标题或作品 ID" aria-label="搜索标题或作品 ID"/>
      <ActionButton type="submit"><IntelligenceIcon name="search" size={16}/>搜索</ActionButton>
      <TargetSelect name="catalog_filter" label="筛选作品" value={filter} options={filters} onChange={value=>navigate(listHref(params,{catalog_filter:value==='all'?null:value,catalog_page:null}))}/>
    </form>
    <div className={styles.catalogSummary}>
      <span>{filtered?<>筛选出 <b>{matching.length}</b> 篇 · 共 {works.length} 篇</>:<>共 <b>{works.length}</b> 篇</>}</span>
      {filtered&&<Link className={styles.link} to={listHref(params,{catalog_query:null,catalog_filter:null,catalog_page:null})} onClick={()=>setQuery('')}>清除筛选</Link>}
    </div>
    {creator&&pending>0&&<ExactDetailGaps data={data} params={params} commands={commands} pending={pending}/>}
    <div className={styles.tableScroll} tabIndex={0} aria-label="作品列表"><table className={styles.catalogTable}>
      <colgroup>{research&&<col className={styles.colPick}/>}<col/><col className={styles.colTime}/><col className={styles.colSource}/><col className={styles.colState}/><col className={styles.colActions}/></colgroup>
      <thead><tr>{research&&<th aria-label="选择"/>}<th>作品</th><th>发布时间</th><th>{creator?'来源':'作者'}</th><th>详情</th><th className={styles.alignEnd}>操作</th></tr></thead>
      <tbody>{visible.map(work=>{const picked=research?.selected.includes(work.publicRef)??false;return <tr key={work.publicRef} data-selected={picked}>
        {research&&<td className={styles.pickCell}><input type="checkbox" className={styles.check} checked={picked} aria-label={`将「${work.title??'这篇作品'}」加入对比`} onChange={()=>research.toggle(work.publicRef)}/></td>}
        <td>
          {research?<button id={`catalog-${work.publicRef}-trace`} type="button" className={styles.recentTitle} title={work.title??undefined} onClick={()=>research.open('trace',work.publicRef)}>{work.title??(work.complete?'无标题':'标题待采集')}</button>
            :<span className={styles.recentTitle}>{work.title??(work.complete?'无标题':'标题待采集')}</span>}
          {(work.kind==='视频'||work.kind==='图文')&&<div className={styles.recentMeta}><span>{work.kind}</span></div>}
        </td>
        <td><time className={styles.moment}>{work.published??'—'}</time></td>
        <td>{creator?(work.source==='archive'?'建档收录':'巡查发现')
          :work.creatorId&&data.target.platform==='xhs'?<a className={styles.link} href={`https://www.xiaohongshu.com/user/profile/${encodeURIComponent(work.creatorId)}`} target="_blank" rel="noopener noreferrer">{work.creatorName??'作者主页'}</a>:work.creatorName??'—'}</td>
        <td><span className={styles.detailState} data-state={work.detailState}>{detailStates[work.detailState]??work.detailLabel}</span>
          {work.comments!==null&&<div className={styles.recentMeta}><span>评论 {work.comments} 条</span></div>}</td>
        <td className={styles.alignEnd}><span className={styles.rowActions}>
          {creator&&research&&<ActionButton id={`work-${work.publicRef}-similar`} variant="quiet" onClick={()=>research.open('similar',work.publicRef)}>相近旧作</ActionButton>}
          <Link className={styles.link} to={evidenceHref(work.publicRef)} target="_blank" rel="noopener noreferrer" aria-label={`在证据库查看「${work.title??'这篇作品'}」`}>原文<IntelligenceIcon name="external" size={14}/></Link>
        </span></td>
      </tr>;})}</tbody>
    </table></div>
    {matching.length===0&&<p className={styles.empty}>{filtered?'没有符合条件的作品。':'还没有作品。'}</p>}
    {pages>1&&<div className={styles.footer}><span className={styles.meta}>第 {page*PAGE_SIZE+1}–{Math.min((page+1)*PAGE_SIZE,matching.length)} 篇，共 {matching.length} 篇</span><div className={styles.rowActions}>
      <ActionButton variant="quiet" disabled={page===0} onClick={()=>navigate(listHref(params,{catalog_page:String(page-1)}))}>上一页</ActionButton>
      <ActionButton variant="quiet" disabled={page+1>=pages} onClick={()=>navigate(listHref(params,{catalog_page:String(page+1)}))}>下一页</ActionButton>
    </div></div>}
  </section>;
}
