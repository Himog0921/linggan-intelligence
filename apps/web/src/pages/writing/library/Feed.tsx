import { useEffect, useRef, useState } from 'react';
import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import { SelectField } from '../../../shared/SelectField';
import { Frame, Moment } from '../../insights/Notes';
import type { Candidate } from '../RelatedMaterials';
import { rankEvidence } from '../evidence/model';
import type { LibraryItem } from './model';
import { issue, type Library } from './useLibrary';
import { workClip, workImages } from './workClips';
import { WorkStory } from './WorkStory';
import s from './Library.module.css';

export type Actions = {
  library: Library;
  onPick?: (candidate: Candidate) => void;
  onInsert: (item: LibraryItem) => void;
  onAttach: (item: LibraryItem) => void;
};

type Reading = Pick<Actions, 'library'> & Partial<Actions> & {
  onImmerse?: () => void; onClose?: (inserted?: boolean) => void;
};
const emphasis = ['情境', '动作转折', '时间数字'] as const;

function Basket({ library, onClose, onInsert }: Reading) {
  const [expanded, expand] = useState(false);
  const clips = library.feed.clips.flatMap(id => library.items.find(row => row.id === id && row.saved) ?? []);
  return <div className={s.basket}>
    {library.pocket.failed && <small role="alert">摘录未保存，请重试。</small>}
    {library.pocket.error && <button type="button" onClick={library.pocket.retry}>重新读取积累</button>}
    {expanded && <div className={s.tray}>{clips.map(row => <div key={row.id} className={s.row}>
      <span title={row.text}>{row.text}</span>
      {!row.referenceOnly && onInsert && <button type="button" onClick={() => { onInsert(row); onClose?.(true); }}>写进正文</button>}
      <button type="button" onClick={() => void library.clip(row)} disabled={library.pocket.disabled}>移除摘录</button>
    </div>)}</div>}
    <div className={s.row}>
      <button type="button" className={s.clips} aria-expanded={expanded} onClick={() => expand(!expanded)}>
        <IntelligenceIcon name="evidence" />
        <span>本篇摘录 {clips.length}<small>{clips[0]?.text || '摘下后也会存入积累'}</small></span>
        <IntelligenceIcon name="chevron" />
      </button>
      <button type="button" className={s.back} onClick={() => onClose?.()}>回稿<IntelligenceIcon name="forward" /></button>
    </div>
  </div>;
}

function Reader({ library, onClose, onImmerse, ...actions }: Reading) {
  const lastTurn = useRef(0);
  const touch = useRef<{x: number; y: number} | null>(null);
  const [zoom, setZoom] = useState(false);
  const [marks, setMarks] = useState<typeof emphasis[number][]>([...emphasis]);
  const [tray, setTray] = useState<'随文' | '原话' | '旧藏'>('随文');
  const [batch, nextBatch] = useState(0);
  const { works, notes, index, move, current, order, sort, frame, setFrame, query } = library.feed;
  const data = query?.isSuccess ? query.data : undefined;
  const images = data ? workImages(data.note) : [];
  const at = frame < images.length ? frame : 0;
  const image = images[at];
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
    if (images.length) setFrame((at + images.length + direction) % images.length);
  }
  const count = current && <span className={s.count} aria-live="polite">{index + 1} / {notes.length}{works.hasNextPage && '+'}</span>;
  const arrows = current && <div className={s.arrows}>
    <button type="button" aria-label="上一篇" disabled={notes.length < 2} onClick={() => turn(-1)}><IntelligenceIcon name="prev" /></button>
    {!immersive && count}
    <button type="button" aria-label="下一篇" disabled={works.isFetchingNextPage || (notes.length < 2 && !works.hasNextPage)}
      onClick={() => turn(1)}><IntelligenceIcon name="next" /></button>
  </div>;
  const save = photo && <button type="button" aria-pressed={saved} className={s.photoSave} disabled={library.pocket.disabled}
    onClick={() => void library.clip({ ...photo, saved })}><IntelligenceIcon name={saved ? 'check' : 'archive'} />{saved ? '已摘图' : '摘这张'}</button>;
  const pager = images.length > 1 && <div className={s.thumbs} ref={thumbs}>
    {images.map((url, i) => <button type="button" key={url} aria-label={'看第 ' + (i + 1) + ' 张'} aria-pressed={at === i}
      onClick={() => flip(i - at)}>{!immersive && <Frame url={url} alt="" failure={String(i + 1)} />}</button>)}
  </div>;
  const readers = library.items.filter(row => row.reader);
  const comments = current && readers.filter(row => row.reader?.profile === current.ref);
  const nearby: LibraryItem[] = tray === '旧藏' ? library.items.filter(row => row.saved) : tray === '原话' ? readers :
    [...new Set([...rankEvidence(readers, '相似', library.topic ?? ''), ...readers])];
  const start = batch * 3 < nearby.length ? batch * 3 : 0;
  return <div className={s.feed} data-immersive={immersive} onKeyDown={event => {
    if (event.defaultPrevented || event.nativeEvent.isComposing || event.metaKey || event.ctrlKey || event.altKey ||
        (event.target instanceof HTMLElement && event.target.closest('[role="combobox"],[role="listbox"]'))) return;
    switch (event.key) {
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
      <button type="button" onClick={() => onClose?.()}><IntelligenceIcon name="back" />回到写作</button>
      <span>对标 {count}</span>
      <small>上下切篇 · 左右翻页 <kbd>Esc</kbd></small>
    </div> : <div className={s.strip}>
      {arrows}
      {comments && comments.length > 0 && <button type="button" className={s.voices} onClick={event =>
        event.currentTarget.closest('[data-immersive]')?.querySelector('[data-original-comments]')?.scrollIntoView({ block: 'start' })}>
        <IntelligenceIcon name="comments" />本篇原评 {comments.length}{library.feed.voicePage?.data?.next && '+'}</button>}
      <SelectField compact label="对标排序" value={sort} onChange={order} options={[
        { value: 'event', label: '最近发现' }, { value: 'published', label: '最近发布' },
        { value: 'comment_count', label: '高评论' }, { value: 'collect_count', label: '高收藏' },
        { value: 'like_count', label: '高点赞' },
      ]} />
      <button type="button" className={s.lit} aria-pressed={!!marks.length} onClick={() => setMarks(marks.length ? [] : [...emphasis])}>重点标注</button>
      {onImmerse && <button type="button" onClick={onImmerse}><IntelligenceIcon name="expand" />沉浸看</button>}
    </div>}
    {works.isPending && <p role="status">正在读取同行作品…</p>}
    {works.isError && <p role="status">{issue(works.error)}
      <button type="button" onClick={() => void works.refetch()}>重新读取对标</button></p>}
    {works.isSuccess && !current && <p role="status">这一页暂无可读的对标作品。
      {works.hasNextPage && <button type="button" onClick={() => void works.fetchNextPage()}>继续找作品</button>}</p>}
    {query?.isPending && <p role="status">正在读取对标图文…</p>}
    {query?.isError && <p role="status">{issue(query.error)}
      <button type="button" onClick={() => void query.refetch()}>重新读取图文</button></p>}
    {data && <div className={s.spread} data-photo={!!image}>
      {image && <div className={s.gallery}>
        <div className={s.visual} data-zoomed={zoom} onTouchStart={event => {
          const point = event.touches[0];
          if (point) touch.current = { x: point.clientX, y: point.clientY };
        }} onTouchEnd={event => {
          const end = event.changedTouches[0];
          if (zoom || !touch.current || !end) return;
          const dx = touch.current.x - end.clientX;
          const dy = touch.current.y - end.clientY;
          if (Math.max(Math.abs(dx), Math.abs(dy)) > 55) {
            if (Math.abs(dx) > Math.abs(dy)) flip(Math.sign(dx));
            else turn(Math.sign(dy));
          }
        }} onWheel={event => {
          if (zoom || event.ctrlKey || Math.abs(event.deltaY) < 25 || Date.now() - lastTurn.current < 480) return;
          lastTurn.current = Date.now();
          turn(Math.sign(event.deltaY));
        }}>
          <div className={s.imageView}>
            <button type="button" aria-label={zoom ? '还原图片' : '看大图'}
              onClick={() => !immersive && onImmerse ? onImmerse() : setZoom(!zoom)}>
              <Frame key={image} url={image} alt={(data.note.title || '作品标题待补') + ' · 第 ' + (at + 1) + ' 张'} failure="原图暂不可用" />
            </button>
          </div>
          <span className={s.stamp} aria-live="polite">{at ? '原图' : '首图'} {at + 1} / {images.length}</span>
          <button className={s.enlarge} type="button" aria-label={immersive || !onImmerse ? zoom ? '缩小原图' : '放大原图' : '全屏对照'}
            onClick={() => !immersive && onImmerse ? onImmerse() : setZoom(!zoom)}>
            <IntelligenceIcon name={immersive ? zoom ? 'zoom-out' : 'zoom-in' : 'expand'} /></button>
          {images.length > 1 && <>
            <button type="button" className={s.prev} aria-label="上一张" onClick={() => flip(-1)}><IntelligenceIcon name="prev" /></button>
            <button type="button" className={s.next} aria-label="下一张" onClick={() => flip(1)}><IntelligenceIcon name="next" /></button>
          </>}
          {immersive && <>{pager}{save}</>}
        </div>
        {!immersive && <>{pager}<div className={s.imgFoot}>{save}<Moment at={data.note.published} /></div></>}
      </div>}
      <div className={s.textSide}>
        <WorkStory {...data} key={data.note.ref + data.note.evaluation} library={library} {...(immersive ? {} : actions)} immersive={immersive}
          marks={immersive ? [] : marks} />
        {onClose && <Basket library={library} onClose={onClose} onInsert={actions.onInsert} />}
      </div>
    </div>}
    {immersive ? <>{arrows}<div className={s.tips}>在大图上滚动换篇 · ← → 翻页 · 划词即摘 · 按 S 摘当前页</div></> :
      data && actions.onAttach && <>
        <div className={s.legend}><small>悬停拖入正文 · 划词可拖半句</small>
          {emphasis.map(label => <button key={label} type="button" aria-pressed={marks.includes(label)}
            onClick={() => setMarks(marks.includes(label) ? marks.filter(v => v !== label) : [...marks, label])}>
            <mark data-mark={label}>{label}</mark></button>)}
        </div>
        <div className={s.dock}>
          <div className={s.row}>
            {(['随文', '原话', '旧藏'] as const).map(v => <button type="button" key={v} aria-pressed={tray === v}
              onClick={() => { setTray(v); nextBatch(0); }}>{v}</button>)}
            {nearby.length > 3 && <button type="button" onClick={() => nextBatch(start + 3 < nearby.length ? batch + 1 : 0)}>
              <IntelligenceIcon name="refresh" />换一组</button>}
          </div>
          {nearby.slice(start, start + 3).map(row => <button type="button" key={row.id} title={'挂到本段 · ' + row.text}
            onClick={() => actions.onAttach?.(row)}><strong>{row.label}</strong><span>{row.text}</span><Moment at={row.date ?? null} /></button>)}
          {!nearby.length && <small>{tray === '旧藏' ? '可从上方摘下图文，存入积累。' :
            library.readerError || (library.readerLoading ? '正在读取原话…' : '可去评论库按场景查找原话。')}</small>}
        </div>
      </>}
  </div>;
}

export function Feed(props: Reading) {
  return <Reader {...props} />;
}

export function ImmersiveFeed(props: Pick<Reading, 'library' | 'onInsert'> & { onClose: (inserted?: boolean) => void }) {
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
