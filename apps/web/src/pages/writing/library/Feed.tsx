import { useRef, useState, type KeyboardEvent } from 'react';
import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import { SelectField } from '../../../shared/SelectField';
import { authorOrUnknown } from '../../../shared/formatting';
import { Frame, Metrics, Moment } from '../../insights/Notes';
import type { Candidate } from '../RelatedMaterials';
import { WritingDialog } from '../WritingDialogs';
import { LIBRARY_MIME, type LibraryItem } from './model';
import { issue, type Library } from './useLibrary';
import styles from './Library.module.css';

export type Actions = {
  library: Library;
  onPick?: (candidate: Candidate) => void;
  onInsert: (item: LibraryItem) => void;
  onAttach: (item: LibraryItem) => void;
};

export function Handle({ item, insert }: { item: LibraryItem; insert: () => void }) {
  return <button type="button" className={styles.handle} draggable aria-label="拖入正文或点击插入"
    title="拖入正文或点击插入" onDragStart={event => {
      event.dataTransfer.setData(LIBRARY_MIME, item.id);
      event.dataTransfer.effectAllowed = 'copy';
    }} onClick={insert}>⠿</button>;
}

function Spread({ library, onInsert, onAttach, onPick }: Actions) {
  const [frame, setFrame] = useState(0);
  const [zoomed, setZoomed] = useState(false);
  const { query } = library.feed;
  if (!query || query.isPending) return <p role="status">正在读取对标图文…</p>;
  if (query.isError) return <p role="status">{issue(query.error)}
    <button type="button" onClick={() => void query.refetch()}>重新读取图文</button></p>;
  const { note } = query.data;
  const lines = query.data.lines.map(line => library.items.find(item => item.id === line.id) ?? line);
  const candidate = lines[0]?.candidate;
  const images = [...new Set(note.images.length ? note.images : note.cover ? [note.cover] : [])];
  const index = frame < images.length ? frame : 0;
  const image = images[index];
  const title = note.title || '作品标题待补';
  const alt = title + ' · 第 ' + (index + 1) + ' 张';
  function flip(direction: number) {
    if (images.length) setFrame((index + images.length + direction) % images.length);
  }
  function navigate(event: KeyboardEvent) {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
    event.preventDefault();
    flip(event.key === 'ArrowLeft' ? -1 : 1);
  }
  const pager = images.length > 1 && <div className={styles.between}>
    <button type="button" aria-label="上一张" onClick={() => flip(-1)}><IntelligenceIcon name="prev" /></button>
    <span aria-live="polite">{index + 1} / {images.length}</span>
    <button type="button" aria-label="下一张" onClick={() => flip(1)}><IntelligenceIcon name="next" /></button>
  </div>;
  return <div className={styles.spread} onKeyDown={navigate} data-photo={!!image}>
    {image && <div className={styles.gallery}>
      <button type="button" aria-label="看大图" onClick={() => setZoomed(true)}>
        <Frame key={image} url={image} alt={alt} failure="原图暂不可用" />
      </button>
      {pager}
      {zoomed && <WritingDialog title="对标原图" onClose={() => setZoomed(false)}>
        <Frame key={image} url={image} alt={alt} failure="原图暂不可用" />
        {pager}
      </WritingDialog>}
    </div>}
    <article className={styles.story} aria-label="对标图文">
      <div className={styles.meta}><span className={styles.author}>{authorOrUnknown(note.author)}</span>
        <Moment at={note.published} /></div>
      <h3>{title}</h3>
      <Metrics note={note} />
      {candidate && onPick && <button type="button" disabled={library.full}
        onClick={() => onPick(candidate)}>{library.full ? '画布素材已满' : '加入画布'}</button>}
      {!image && <p>暂无可读图片。</p>}
      {!lines.length && <><p>仅供表达参考。</p><p>{note.body || '正文待补'}</p></>}
      {lines.map(item => <div key={item.id} className={styles.line}>
        <Handle item={item} insert={() => onInsert(item)} />
        {item.label === '对标标题' ? <small>标题</small> : item.text}
        <div className={styles.actions}>
          <button type="button" disabled={library.pocket.disabled} onClick={() => library.save(item)}>{item.saved ? '移除摘录' : '加入积累'}</button>
          <button type="button" onClick={() => onAttach(item)}>挂到本段</button>
        </div>
      </div>)}
      {lines.length > 0 && !note.body?.trim() && <p>正文待补。</p>}
    </article>
  </div>;
}

export function Feed(props: Actions) {
  const { works, notes, index, move, current, order, sort } = props.library.feed;
  const lastTurn = useRef(0);
  const touch = useRef<number | undefined>(undefined);
  function turn(by: number) {
    if (by > 0 && index + 1 === notes.length && works.hasNextPage) {
      if (!works.isFetchingNextPage) void props.library.feed.nextPage();
    } else if (notes.length) move((index + by + notes.length) % notes.length);
  }
  return <div className={styles.feed} onTouchStart={event => { touch.current = event.touches[0]?.clientY; }}
    onTouchEnd={event => {
      if (touch.current === undefined || !(event.target instanceof Element) || event.target.closest('article, dialog')) return;
      const delta = touch.current - (event.changedTouches[0]?.clientY ?? touch.current);
      if (Math.abs(delta) > 55) turn(Math.sign(delta));
    }}
    onWheel={event => {
      if (!(event.target instanceof Element) || event.target.closest('dialog') || event.ctrlKey || Math.abs(event.deltaY) < 25) return;
      const story = event.target.closest('article');
      if (story && (event.deltaY > 0 ? story.scrollTop + story.clientHeight < story.scrollHeight - 1 : story.scrollTop > 0)) return;
      if (Date.now() - lastTurn.current < 480) return;
      lastTurn.current = Date.now();
      turn(Math.sign(event.deltaY));
    }} onKeyDown={event => {
    if (event.target instanceof HTMLElement && event.target.closest('[role="combobox"],[role="listbox"],dialog')) return;
    if (['ArrowUp', 'ArrowDown', 'PageDown', 'PageUp'].includes(event.key)) {
      event.preventDefault();
      turn(event.key.endsWith('Up') ? -1 : 1);
    }
  }}>
    <div className={styles.between}>
      <SelectField compact label="对标排序" value={sort} onChange={order} options={[
        { value: 'event', label: '最近发现' }, { value: 'published', label: '最近发布' },
        { value: 'comment_count', label: '高评论' }, { value: 'collect_count', label: '高收藏' },
        { value: 'like_count', label: '高点赞' },
      ]} />
      {current && <div className={styles.actions}>
        <button type="button" aria-label="上一篇" disabled={notes.length < 2} onClick={() => turn(-1)}><IntelligenceIcon name="move-up" /></button>
        <span aria-live="polite">{index + 1} / {notes.length}</span>
        <button type="button" aria-label="下一篇" disabled={works.isFetchingNextPage || (notes.length < 2 && !works.hasNextPage)}
          onClick={() => turn(1)}><IntelligenceIcon name="move-down" /></button>
      </div>}
    </div>
    {works.isPending && <p role="status">正在读取同行作品…</p>}
    {works.isError && <p role="status">{issue(works.error)}
      <button type="button" onClick={() => void works.refetch()}>重新读取对标</button></p>}
    {works.isSuccess && !current && <p role="status">这一页暂无可读的对标作品。
      {works.hasNextPage && <button type="button" onClick={() => void works.fetchNextPage()}>继续找作品</button>}</p>}
    {current && <Spread key={current.ref + current.evaluation} {...props} />}
    {current && <small>上下键换篇 · 左右键翻图 · 拖动段首手柄插入正文</small>}
  </div>;
}
