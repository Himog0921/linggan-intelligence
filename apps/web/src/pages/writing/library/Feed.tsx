import { useEffect, useEffectEvent, useRef, useState } from 'react';
import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import { humanMoment } from '../../../shared/formatting';
import { Frame } from '../../insights/Notes';
import type { Candidate } from '../RelatedMaterials';
import { emphasis } from './motifs';
import { Dock } from './Dock';
import type { RailContext } from './rail';
import { StudioIcon } from '../StudioIcon';
import type { LibraryItem } from './model';
import { issue, type Library } from './useLibrary';
import { readingPages } from './readingPages';
import { workClip } from './workClips';
import { WorkStory } from './WorkStory';
import s from './Library.module.css';

export type Actions = {
  library: Library;
  onPick?: (candidate: Candidate) => void;
  onInsert: (item: LibraryItem) => void;
  onAttach: (item: LibraryItem) => void;
};

type Reading = Pick<Actions, 'library'> & Partial<Actions> & RailContext & {
  onVoices?: () => void;
  trace?: (id:string)=>void;
  onImmerse?: () => void; onClose?: (inserted?: boolean, held?: boolean) => void;
};


function Basket({ library, onClose, onInsert }: Reading) {
  const [expanded, expand] = useState(false);
  const clips = library.feed.clips.flatMap(id => library.items.find(row => row.id === id && row.saved) ?? []);
  return <div className={s.basket}>
    {library.pocket.failed && <small role="alert">摘录未保存，请重试。</small>}
    {library.pocket.error && <button type="button" onClick={library.pocket.retry}>重新读取积累</button>}
    {expanded && <div className={s.tray}>{clips.map(row => <div key={row.id} className={s.row}>
      <span title={row.text}>{row.text}</span>
      {!row.referenceOnly && onInsert && <button type="button" onClick={() => { onInsert(row); onClose?.(true); }}>写进正文</button>}
      <button type="button" onClick={() => library.feed.clip(row.id,false)} disabled={library.pocket.disabled}>移除摘录</button>
    </div>)}</div>}
    <div className={s.row}>
      <button type="button" className={s.clips} aria-expanded={expanded} onClick={() => expand(!expanded)}>
        <StudioIcon name="stack" size={16} />
        <span>本篇摘录 {clips.length}<small>{clips[0]?.text || '摘下后也会存入积累'}</small></span>
        <StudioIcon name={expanded ? "down" : "up"} size={13} />
      </button>
      <button type="button" className={s.back} onClick={() => onClose?.(false,true)}>回稿<StudioIcon name="arrow"/></button>
    </div>
  </div>;
}

function Reader({ library, onClose, onImmerse, onVoices, ...actions }: Reading) {
  const wheel = useRef({last:0, time:0, total:0});

  const touch = useRef<{x: number; y: number} | null>(null);
  const [zoom, setZoom] = useState(false);
  const [marks, setMarks] = useState<typeof emphasis[number][]>([...emphasis]);

  const { works, notes, index, move, current, order, sort, frame, setFrame, query } = library.feed;
  const data = query?.isSuccess ? query.data : undefined;
  const comments = current ? library.items.filter(row => row.reader?.profile === current.ref) : [];
  const pages = data ? readingPages(data.note, data.lines, comments) : [];
  const at = frame < pages.length ? frame : 0;
  const slide = pages[at];
  const image = slide?.photo;
  const photo = image && data ? workClip(data.note, data.lines, at + '.0') : undefined;
  const saved = !!photo && library.pocket.refs.includes(photo.id);
  const immersive = !!onClose;
  const thumbs = useRef<HTMLDivElement>(null);
  useEffect(() => {
    thumbs.current?.querySelector('[aria-pressed=true]')?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  }, [at, image]);
  function turn(by: number) {
    setZoom(false);
    if (by > 0 && index + 1 === notes.length && works.hasNextPage) {
      if (!works.isFetchingNextPage) void library.feed.nextPage();
    } else if (notes.length) move((index + by + notes.length) % notes.length);
  }
  function flip(direction: number) {
    setZoom(false);
    if (pages.length) setFrame((at + pages.length + direction) % pages.length);
  }
  const count = current && <span className={s.count} aria-live="polite">{String(index + 1).padStart(2,'0')} <span>/ {notes.length}{works.hasNextPage && '+'}</span></span>;
  const arrows = current && <div className={s.arrows}>
    <button type="button" aria-label="上一篇" disabled={notes.length < 2} onClick={() => turn(-1)}><StudioIcon name="left" /></button>
    {!immersive && <label className={s.order} title="对标排序">{count}
      <select aria-label="对标排序" value={sort} onChange={e => order(e.target.value)}>
        <option value="event">最近发现</option><option value="published">最近发布</option>
        <option value="comment_count">高评论</option><option value="collect_count">高收藏</option>
        <option value="like_count">高点赞</option>
      </select>
    </label>}
    <button type="button" aria-label="下一篇" disabled={works.isFetchingNextPage || (notes.length < 2 && !works.hasNextPage)}
      onClick={() => turn(1)}><StudioIcon name="right" /></button>
  </div>;
  const save = photo && <button type="button" aria-pressed={saved} className={s.photoSave} disabled={library.pocket.disabled}
    onClick={() => void library.clip({ ...photo, saved })}><StudioIcon name={saved ? 'check' : 'cut'} size={14} />{saved ? '已摘图' : '摘这张'}</button>;
  const pager = pages.length > 1 && <div className={s.thumbs} ref={thumbs}>
    {pages.map(({photo:url}, i) => <button type="button" key={i} aria-label={'看第 ' + (i + 1) + ' 张'} aria-pressed={at === i}
      onClick={() => flip(i - at)}>{!immersive && (url ? <Frame url={url} alt="" failure={String(i + 1)} /> : i + 1)}</button>)}
  </div>;
  const keyTurn = useEffectEvent((event: KeyboardEvent) => {
    if (immersive || !actions.onInsert || event.isComposing || !event.altKey ||
      !['ArrowLeft','ArrowRight','ArrowUp','ArrowDown'].includes(event.key) ||
      document.querySelector('dialog[open],[role="listbox"]')) return;
    event.preventDefault();
    if (event.key === 'ArrowRight' || event.key === 'ArrowLeft') flip(event.key === 'ArrowRight' ? 1 : -1);
    else turn(event.key === 'ArrowDown' ? 1 : -1);
  });
  useEffect(() => {
    window.addEventListener('keydown', keyTurn, true);
    return () => window.removeEventListener('keydown', keyTurn, true);
  }, []);
  return <div className={s.feed} data-immersive={immersive} onKeyDown={event => {
    if (event.defaultPrevented || event.nativeEvent.isComposing || event.metaKey || event.ctrlKey || event.altKey ||
        (event.target instanceof HTMLElement && event.target.closest('select,[role="combobox"],[role="listbox"]'))) return;
    switch (event.key) {
      case 'Enter':
        if (!onClose || (event.target instanceof Element && event.target.closest('button'))) return;
        onClose(); break;
      case ' ':
        if (!immersive || (event.target instanceof Element && event.target.closest('button'))) return;
        turn(1); break;
      case 'ArrowUp': case 'PageUp': turn(-1); break;
      case 'ArrowDown': case 'PageDown': turn(1); break;
      case 'ArrowLeft': flip(-1); break;
      case 'ArrowRight': flip(1); break;
      case 's': case 'S': if (photo && !saved) void library.clip(photo); break;
      case 'Escape':
        if (!immersive) return;
        if (zoom) setZoom(false);
        else onClose();
        break;
      default: return;
    }
    event.preventDefault();
  }}>
    {onClose ? <div className={s.flowTop}>
      <button type="button" onClick={() => onClose?.()}><StudioIcon name="back" />回到写作</button>
      <span>对标 {count}</span>
      <small>上下切篇 · 左右翻页 <kbd>Esc</kbd></small>
    </div> : <div className={s.strip}>
      {arrows}
      {comments && comments.length > 0 && <button type="button" className={s.voices} onClick={event =>
        onVoices ? onVoices() : event.currentTarget.closest('[data-immersive]')?.querySelector('[data-original-comments]')?.scrollIntoView({ block: 'start' })}>
        <StudioIcon name="talk" size={13} />本篇原评 {comments.length}{library.feed.voicePage?.data?.next && '+'}</button>}
      {!comments.length && onVoices && <small className={s.guide}>滚图换篇 · 左右翻页</small>}
      <button type="button" className={s.lit} aria-pressed={!!marks.length} onClick={() => setMarks(marks.length ? [] : [...emphasis])}>重点标注</button>
      {onVoices && <button type="button" className={s.multi} onClick={library.feed.findAlbum}
        disabled={library.feed.finding || !current}><StudioIcon name="pic"/>{library.feed.finding ? '正在查找' : '多图原作'}</button>}
      {onImmerse && !onVoices && <button type="button" onClick={onImmerse}><IntelligenceIcon name="expand" />沉浸看</button>}
    </div>}
    {library.feed.albumError && <small role="status">{library.feed.albumError}</small>}
    {works.isPending && <p role="status">正在读取同行作品…</p>}
    {works.isError && <p role="status">{issue(works.error)}
      <button type="button" onClick={() => void works.refetch()}>重新读取对标</button></p>}
    {works.isSuccess && !current && <p role="status">这一页暂无可读的对标作品。
      {works.hasNextPage && <button type="button" onClick={() => void works.fetchNextPage()}>继续找作品</button>}</p>}
    {query?.isPending && current && <div className={s.spread} data-photo={!!current.cover}>
      {current.cover && <div className={s.cover}><Frame url={current.cover} alt={current.title || '封面'} failure="封面暂不可用" /></div>}
      <div className={s.story}><span className={s.author}>同行作品</span><h3>{current.title}</h3><p role="status">正在读取对标图文…</p></div>
    </div>}
    {query?.isError && <p role="status">{issue(query.error)}
      <button type="button" onClick={() => void query.refetch()}>重新读取图文</button></p>}
    {data && <div className={s.spread} data-photo={!!slide}>
      {slide && <div className={s.gallery}>
        <div className={s.visual} data-zoomed={zoom} onTouchStart={event => {
          const point = event.touches[0];
          if (point) touch.current = { x: point.clientX, y: point.clientY };
        }} onTouchEnd={event => {
          const end = event.changedTouches[0];
          if (zoom || !touch.current || !end) return;
          const dx = touch.current.x - end.clientX;
          const dy = touch.current.y - end.clientY;
          if (Math.max(Math.abs(dx), Math.abs(dy)) >= 44) {
            if (Math.abs(dx) > Math.abs(dy)) flip(Math.sign(dx));
            else turn(Math.sign(dy));
          }
        }} onWheel={event => {
          if (zoom || event.ctrlKey) return;
          const reading = event.currentTarget.querySelector('.' + s.typeset);
          if (reading && Math.abs(event.deltaY) > Math.abs(event.deltaX) && (event.deltaY < 0 ?
            reading.scrollTop > 0 : reading.scrollTop + reading.clientHeight < reading.scrollHeight - 1)) return;
          const now = performance.now();
          const motion = wheel.current;
          const horizontal = Math.abs(event.deltaX) > Math.abs(event.deltaY);
          const value = horizontal ? event.deltaX : event.deltaY;
          const gap = now - motion.time;
          motion.time = now;
          if (gap > (immersive ? 130 : 135)) motion.total = 0;
          if (now - motion.last < (immersive ? 310 : 270) || (gap < (immersive ? 90 : 75) && Math.abs(value) < 6)) return;
          motion.total += value * (event.deltaMode ? immersive ? 24 : 35 : 1);
          if (Math.abs(motion.total) <= (immersive ? 32 : 29)) return;
          const direction = Math.sign(motion.total);
          motion.total = 0;
          motion.last = now;
          if (horizontal) flip(direction);
          else turn(direction);
        }}>
          {image ? <div className={s.imageView}>
            <button type="button" aria-label={zoom ? '还原图片' : '看大图'}
              onClick={() => !immersive && onImmerse ? onImmerse() : setZoom(!zoom)}>
              <Frame key={image} url={image} alt={(data.note.title || '作品标题待补') + ' · 第 ' + (at + 1) + ' 张'} failure="原图暂不可用" />
            </button>
          </div> : <div key={at} className={s.typeset} data-tint={index % 4}>
            {immersive ? <div>LI / {slide.name}<b>{String(at+1).padStart(2,'0')}</b></div> : <small>{slide.name} · 非原图</small>}
            <h3>{data.note.title}</h3>
            {slide.parts.map(row => <section className={s.piece} key={row.id} data-quote={!!row.reader}>
              {row.text.trim()}
              {immersive && <div className={s.edge}>
                <button type="button" aria-label="摘到本篇" title="摘到本篇" disabled={row.reader ? library.bookmark.isPending : library.pocket.disabled}
                  onClick={() => void library.clip({ ...row, saved: row.saved || library.pocket.refs.includes(row.id) })}>
                  <StudioIcon name={row.saved || library.pocket.refs.includes(row.id) ? 'check' : 'mini'}/></button>
                {actions.onInsert && !row.referenceOnly && <button type="button" aria-label="插入正文" title="插入正文"
                  onClick={() => { library.feed.select(row.id); actions.onInsert?.(row); }}><StudioIcon name="arrow"/></button>}
              </div>}
            </section>)}
            {immersive && <small>{slide.parts[0]?.reader ? '项目收录的评论' : '依原作正文排版'} · 非原图</small>}
          </div>}
          <span className={s.stamp} aria-live="polite">{slide.name}{'\u3000'}{at + 1} / {pages.length}</span>
          {(image || (!immersive && onImmerse)) && <button className={s.enlarge} type="button" aria-label={immersive || !onImmerse ? zoom ? '缩小原图' : '放大原图' : '全屏对照'}
            onClick={() => !immersive && onImmerse ? onImmerse() : setZoom(!zoom)}>
            <StudioIcon name={immersive ? 'zoom' : 'expand'} /></button>}
          {pages.length > 1 && <>
            <button type="button" className={s.prev} aria-label="上一张" onClick={() => flip(-1)}><StudioIcon name="left" /></button>
            <button type="button" className={s.next} aria-label="下一张" onClick={() => flip(1)}><StudioIcon name="right" /></button>
          </>}
          {immersive && <>{pager}{save}</>}
        </div>
        {!immersive && <>{pager}<div className={s.imgFoot}>{save || (onImmerse && <button type="button" onClick={onImmerse}><StudioIcon name="expand" size={12}/> 放大读</button>)}<small title={humanMoment(data.note.published)}>{humanMoment(data.note.published).slice(0,10)}</small></div></>}
      </div>}
      <div className={s.textSide}>
        <WorkStory {...data} key={data.note.ref + data.note.evaluation} library={library} {...(immersive ? {onInsert: actions.onInsert} : actions)} immersive={immersive}
          context={[library.title,actions.contextText].filter(Boolean).join(' ')} marks={immersive ? [] : marks} />
        {onClose && <Basket library={library} onClose={onClose} onInsert={actions.onInsert} />}
      </div>
    </div>}
    {immersive ? <>{arrows}<div className={s.tips}>在大图上滚动换篇 · ← → 翻页 · 划词即摘 · 按 S 摘当前页</div></> :
      data && actions.onAttach && <>
        <div className={s.legend}><small>悬停句子拖进正文 · 划词可拖半句</small>
          <div>{emphasis.map(label => <button key={label} type="button" aria-pressed={marks.includes(label)}
            onClick={() => setMarks(marks.includes(label) ? marks.filter(v => v !== label) : [...marks, label])}>
            <mark data-mark={label}>{label}</mark></button>)}</div>
        </div>
        {actions.onInsert && <Dock {...actions} marks={marks} library={library} onInsert={actions.onInsert} onAttach={actions.onAttach}/>}
      </>}
  </div>;
}

export function Feed(props: Reading) {
  return <Reader {...props} />;
}

export function ImmersiveFeed(props: Pick<Reading, 'library' | 'onInsert'> & { onClose: (inserted?: boolean, held?: boolean) => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const { openFeed } = props.library;
  useEffect(() => {
    openFeed(true);
    const el = dialog.current!;
    el.showModal();
    return () => el.close();
  }, [openFeed]);
  return <dialog ref={dialog} role="dialog" className={s.screen} aria-label="沉浸看对标"
    onCancel={event => { event.preventDefault(); props.onClose(); }}>
    <Reader {...props} />
  </dialog>;
}
