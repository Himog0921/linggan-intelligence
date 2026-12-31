import type { SemanticMatch } from '../evidence/useVectorQuery';
import { useEffect, useState } from 'react';
import { humanMoment, formatCountBoundary } from '../../../shared/formatting';
import { Moment } from '../../insights/Notes';
import { Highlights } from './Highlights';
import { emphasis } from './motifs';
import { StudioIcon } from '../StudioIcon';
import { displayLimits } from '../presentation';
import type { Actions } from './Feed';
import { Handle } from './WorkStory';
import type { LibraryItem } from './model';
import type { Library } from './useLibrary';
import { lenses, role, stages, study, type Rail, type Stage } from './rail';
import s from './Rail.module.css';

export function StageSelect({ rail, stage }: { rail: Rail; stage: Stage }) {
  return <select className={s.phase} aria-label="写作阶段" value={rail.stage} title="自动判断，可手动切换"
    onChange={e => rail.select(e.target.value as Stage | '')}>
    <option value="">自动·{stage}</option>
    {stages.map(value => <option key={value}>{value}</option>)}
  </select>;
}

type Props = { semantic: SemanticMatch; library: Library; stage: Stage; context: string; direct: LibraryItem[]; onResearch?: () => void };
export function Controls({ semantic, library, stage, context, direct, onResearch }: Props) {
  const { rail } = library;
  const [advanced,show] = useState(false);
  const count = library.items.filter(item => item.kind === 'reader').length;
  const target = rail.lock?.text || context || library.title || '';
  const linked = direct.length > 0 && rail.linked;
  return <div className={s.controls}>
    <div className={s.status}>
      <span title={semantic.state === 'ready' ? 'BGE-small-zh-v1.5 · 512 维 · 已编码 ' + semantic.scores?.size +
        ' 条已读材料 · 本机耗时 ' + semantic.elapsed + ' 毫秒' : semantic.state === 'fallback' ?
        '语义模型不可用，按原文、研究和写作阶段匹配' : '根据已读取的原话、研究和写作阶段在本机排序'} className={s.engine}>
        <i />{library.readerLoading ? '正在读取' : semantic.state === 'ready' ? '本地语义' :
          semantic.state === 'pending' ? '匹配中' : semantic.state === 'fallback' ? '词句匹配' : '本地匹配'}
      </span>
      {(!library.readerLoading && !library.readerError || count > 0) &&
        <span>已读 {formatCountBoundary(count).display} 条</span>}
      <button type="button" aria-pressed={rail.recent} title="在已读原话中切换全部或近 30 天" onClick={() => {
        rail.toggleRecent(!rail.recent); rail.choose('随文');
      }}>{rail.recent ? '仅新评' : '全部'}</button>
      <StageSelect rail={rail} stage={stage} />
      {onResearch && <button type="button" className={s.research} onClick={onResearch}>选题研究 <StudioIcon name="lift" size={12}/></button>}
    </div>
    <div className={s.follow} data-locked={!!rail.lock}>
      <button type="button" disabled={!target} aria-pressed={!!rail.lock} onClick={() => rail.pin(rail.lock ? undefined : { text: target, stage })}>
        <StudioIcon name="pin" size={12}/>{rail.lock?.profile ? '沿原话找' : rail.lock ? '已锁段' : '跟随光标'}
      </button>
      <span title={target}>{target || '在左侧写下第一句，右侧即刻跟随…'}</span>
      {rail.omitted.length > 0 && <button type="button" onClick={rail.restore}>恢复 {rail.omitted.length}</button>}
      {rail.lock && <button type="button" onClick={() => rail.pin(undefined)}>回随文</button>}
    </div>
    {linked && <section className={s.topic}>
      <div>本篇依据 · {direct.length} 条原话
        {onResearch && <button type="button" onClick={onResearch}>研究详情</button>}
        <button type="button" title="收起本篇依据，保留稿件素材" onClick={() => rail.showTopic(false)}>收起</button>
      </div>
      <h3>{library.title || '未命名写案'}</h3>
    </section>}
    <div className={s.lenses}>
      {lenses.filter((lens,i) => (lens !== '依据' || direct.length > 0) && (i<6 || advanced || lens===rail.lens)).map(lens =>
        <button type="button" key={lens} aria-pressed={lens === rail.lens} onClick={() => {
          if (lens === '依据') rail.showTopic(true);
          rail.choose(lens); rail.rememberOffset(0);
        }}>{lens}</button>)}
      <button type="button" className={s.extras} aria-label="更多评论类型" title="反例、边界和数字" aria-expanded={advanced}
        onClick={()=>show(!advanced)}>···</button>
    </div>
  </div>;
}

type QuoteProps = Actions & {similarity?:number; highlight:boolean; terms: string[]; item: LibraryItem; stage: Stage; trace: (id: string) => void; contextText?:string };
export function Comment({ similarity, item, terms, highlight, contextText, library, onPick, onInsert, onAttach, stage, trace }: QuoteProps) {
  const [expanded, expand] = useState(false);
  const label = role(item);
  const info = study(item);
  const hits = terms.filter(term => [item.text, item.title, item.research].some(s => s?.includes(term))).length;
  const aligned = similarity !== undefined && similarity >= .48;
  const reason = [item.held ? '本篇依据' : item.saved ? '你摘过' : aligned ? '语义相近' : hits ? '上下文相关' : '', info && '有研究'].filter(Boolean).join(' · ');
  return <article className={s.bit}>
    <div className={s.by}>
      <strong data-warning={label === '反例' || label === '边界'}>{label}</strong>
      <span title={item.candidate?.source?.editorial_use || undefined}>{reason}</span>
      {(similarity !== undefined || hits > 0) && <span className={s.meter} title={similarity !== undefined ?
        '本地向量余弦相似度 ' + similarity.toFixed(3) : '材料、研究与当前段落有 ' + hits + ' 个共同词'}>
        {[1,2,3].map(i => <i key={i} data-lit={similarity !== undefined ? similarity >= [.38,.48,.63][i-1]! : hits >= i}/>)}
      </span>}
      <small title={humanMoment(item.date)}>{item.date && humanMoment(item.date).slice(5,10) + ' 观察'}</small>
      <button type="button" aria-label="本篇略过此评论" title="本篇略过此评论" onClick={() => library.rail.skip(item.id)}>
        <StudioIcon name="x" size={14}/>
      </button>
    </div>
    <div className={s.text}>
      <Handle item={item} insert={() => onInsert(item)} />
      <span data-clamp={!expanded && item.text.length > 115}>{highlight ?
        <Highlights text={item.text} context={[library.title,library.rail.lock?.text || contextText].filter(Boolean).join(' ')} marks={emphasis}/> : item.text}</span>
    </div>
    {info && <div className={s.study}><small>研究</small><span>{info}</span></div>}
    <div className={s.bottom}>
      <button type="button" title={'查看出处 · ' + item.title} className={s.origin} onClick={() => trace(item.id)}>
        <StudioIcon name="link" size={12} />{item.title}
      </button>
      <div className={s.operations}>
        {item.text.length > 115 && <button type="button" aria-expanded={expanded} onClick={() => expand(!expanded)}>{expanded ? '收起' : '展开'}</button>}
        <button type="button" onClick={() => library.rail.follow(item,stage)}>沿这句找</button>
        {onPick && item.candidate && !item.held && <button type="button" aria-label="摘到本篇" title="摘到本篇" disabled={library.full}
          onClick={() => { onPick(item.candidate!); if (item.reader && !item.saved) library.save(item); }}><StudioIcon name="mini" size={14}/></button>}
        {item.held && <StudioIcon name="check" size={14}/>}
        {item.reader && <button type="button" aria-label={item.saved ? '移除收藏' : '收藏原话材料'} title={item.saved ? '移除收藏' : '收藏原话材料'}
          disabled={library.bookmark.isPending} onClick={() => library.save(item)}><StudioIcon name={item.saved ? 'check' : 'save'} size={14}/></button>}
        <button type="button" title="挂到本段" aria-label="挂到本段" onClick={() => onAttach(item)}><StudioIcon name="pin" size={14}/></button>
        {item.referenceOnly ? <small>仅供对照</small> :
          <button type="button" className={s.use} onClick={() => onInsert(item)}>插入 <StudioIcon name="arrow" size={12}/></button>}
      </div>
    </div>
  </article>;
}

export function Trace({ item, siblings, close, trace, stage, library, onPick, onInsert }: Actions & {
  item?: LibraryItem; siblings: LibraryItem[]; close: () => void; trace: (id: string) => void; stage: Stage;
}) {
  const [limit, show] = useState(10);
  const q = item?.reader;
  const source = item?.candidate?.source;
  const profile = item ? q?.profile : library.feed.current?.ref;
  const page = library.feed.sourcePage(profile);
  const related = siblings.filter(row => row !== item);
  useEffect(() => {
    const escape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.isComposing) return;
      event.preventDefault(); event.stopPropagation(); close();
    };
    window.addEventListener('keydown', escape, true);
    return () => window.removeEventListener('keydown', escape, true);
  }, [close]);
  function quote(row: LibraryItem) {
    return <div className={s.quote} key={row.id}>
      <div><strong>{role(row)}</strong><Moment at={row.date ?? null} /></div>
      <div className={s.text}><Handle item={row} insert={() => onInsert(row)} />{row.text}</div>
      <div>{row !== item ? <button type="button" onClick={() => trace(row.id)}>看来源 <StudioIcon name="right" size={12}/></button>
        : <small>{row.referenceOnly ? '仅供对照' : '拖动左侧点阵插入正文'}</small>}
        {onPick && row.candidate && <button type="button" disabled={!!row.held || library.full} onClick={() => { onPick(row.candidate!); if (row.reader && !row.saved) library.save(row); }}>
          {row.held ? '已摘录' : '摘到本篇'}</button>}
        {!row.referenceOnly && <button type="button" className={s.use} onClick={() => onInsert(row)}>插入正文 <StudioIcon name="arrow" size={12}/></button>}
      </div>
    </div>;
  }
  return <section className={s.trace} aria-label={item ? '评论溯源' : '这篇对标的评论'}>
    <header><button type="button" onClick={close}><StudioIcon name="left" size={12}/> 返回</button>
      <strong>{item ? '评论溯源' : '这篇对标的评论'}</strong>
      <button type="button" aria-label="关闭" onClick={close}><StudioIcon name="x" /></button></header>
    <div className={s.inside}>
      <small>库内可见 · {siblings.length} 条 · {siblings.filter(study).length} 条有研究</small>
      <h2>{item?.title || siblings[0]?.title || library.feed.current?.title}</h2>
      {item && <>
        {item.context && <p>原话语境 {item.context}</p>}
        {quote(item)}
        <button type="button" className={s.more} onClick={() => { library.rail.follow(item, stage); close(); }}>
          沿这句找其他作品里的原话 <StudioIcon name="arrow" /></button>
        {q && study(item) && <section className={s.topic}>
          <strong>评论研究</strong>
          <p>{study(item)}</p>
          {q.action && <p>动作 {q.action}</p>}
          {q.condition && <p>条件 {q.condition}</p>}
          {q.outcome && <p>结果 {q.outcome}</p>}
        </section>}
        {source?.editorial_use && <p>写作用途 {source.editorial_use}</p>}
        {source?.limits && <p>适用限制 {displayLimits(source.limits)}</p>}
        {item.candidate?.material.source.kind === 'reader_quote' &&
          <small>证据编号 {item.candidate.material.source.evidence_ref}</small>}
        {related.length > 0 && <h4>这篇作品的其他原话</h4>}
      </>}
      {related.slice(0,limit).map(quote)}
      {related.length > limit && <button type="button" className={s.more} onClick={() => show(limit + 10)}>继续看同作品评论</button>}
      {profile && related.length <= limit && (page?.isError ?
        <button type="button" className={s.more} onClick={() => void page.refetch()}>重试读取同作品评论</button> :
        (!page || page.isLoading || page.data?.next) && <button type="button" disabled={page?.isLoading} className={s.more}
          onClick={() => library.feed.readSource(profile, page?.data?.next ?? null)}>
          {page?.isLoading ? '正在读取原话…' : '继续看同作品评论'}</button>)}
    </div>
  </section>;
}
