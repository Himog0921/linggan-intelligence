import { StudioIcon } from '../StudioIcon';
import { useState } from 'react';
import { authorOrUnknown } from '../../../shared/formatting';
import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import type { Detail } from '../../insights/api';
import { Metrics, Moment } from '../../insights/Notes';
import { LIBRARY_MIME, type LibraryItem } from './model';
import type { Actions } from './Feed';
import { Highlights } from './Highlights';
import { readingLines } from './readingPages';
import { selectedClip } from './workClips';
import s from './Library.module.css';

export function Handle({ item, insert }: { item: LibraryItem; insert: () => void }) {
  if (item.referenceOnly) return null;
  return <button type="button" className={s.handle} draggable aria-label="拖入正文或点击插入"
    title="拖入正文或点击插入" onDragStart={event => {
      event.dataTransfer.setData(LIBRARY_MIME, item.id);
      event.dataTransfer.effectAllowed = 'copy';
    }} onClick={insert}>
    <svg aria-hidden="true" width="12" height="16" viewBox="0 0 16 22">
      {[4,11,18].flatMap(y => [5,11].map(x=><circle key={y+'-'+x} cx={x} cy={y} r="1.5" fill="currentColor" stroke="none"/>))}
    </svg>
  </button>;
}

type Props = Pick<Actions, 'library'> & Partial<Actions> & {
  context?: string; note: Detail; lines: LibraryItem[]; immersive: boolean; marks: ('情境' | '动作转折' | '时间数字')[];
};

export function WorkStory({ note, lines, library, onInsert, onAttach, onPick, immersive, marks, context }: Props) {
  const [snippet, setSnippet] = useState<string>();
  const selected = snippet && library.items.find(row => row.id === snippet);
  const candidate = lines[0]?.candidate;
  const comments = library.items.filter(item => item.reader?.profile === note.ref);
  const parts = readingLines(note, lines, immersive);
  function line({row,start}: typeof parts[number]) {
    function keep() { if (row.label === '对标摘录') library.feed.select(row.id); }
    const saved = library.pocket.refs.includes(row.id);
    return <div key={row.id} className={s.piece} onDragStart={keep} data-saved={saved}>
      {!immersive && onInsert && <Handle item={row} insert={() => { keep(); onInsert(row); }} />}
      <span data-work-line={start}><Highlights text={row.text} marks={marks} context={context} /></span>
      <div className={s.edge}>
        <button type="button" title={saved ? '移除摘录' : '摘到本篇'} disabled={library.pocket.disabled} aria-pressed={saved} aria-label={saved ? '移除摘录' : '加入积累'}
          onClick={() => void library.clip({ ...row, saved })}>
          <StudioIcon name={saved ? 'check' : immersive ? 'mini' : 'book'} />{!onInsert && (saved ? '移除摘录' : '加入积累')}
        </button>
        {onInsert && <button type="button" title="插入正文" aria-label="插入正文" onClick={() => { keep(); onInsert(row); }}><StudioIcon name="arrow"/></button>}
        {onAttach && <button type="button" aria-label="挂到本段" title="挂到本段" onClick={() => {keep(); onAttach(row);}}><StudioIcon name="pin"/></button>}
      </div>
    </div>;
  }
  return <article className={s.story} aria-label="对标图文"
    onMouseUp={event => {
      if (!lines.length || (event.target instanceof Element && event.target.closest('button'))) return;
      const clip = selectedClip(note, lines, event.currentTarget);
      setSnippet(clip?.id);
      if (!clip) return;
      library.feed.select(clip.id);
      if (immersive && !library.pocket.refs.includes(clip.id)) void library.clip(clip);
    }}
    onDragStart={event => {
      if (event.target instanceof Element && event.target.closest('button')) return;
      const clip = selectedClip(note, lines, event.currentTarget);
      if (!clip) return;
      library.feed.select(clip.id);
      event.dataTransfer.setData(LIBRARY_MIME, clip.id);
      event.dataTransfer.effectAllowed = 'copy';
    }}>
    <div className={s.meta}><span className={s.author} title={authorOrUnknown(note.author)}>{onInsert ? '同行作品' : authorOrUnknown(note.author)}</span>
      {immersive ? <Moment at={note.published} /> : <Metrics note={note} />}</div>
    <h3>{lines[0]?.label === '对标标题' ? line(parts[0]!) : note.title || '作品标题待补'}</h3>
    {immersive && <Metrics note={note} />}
    <div className={s.copy}>
      {selected && !immersive && <div className={s.snippet}>
        {!immersive && onInsert && <Handle item={selected} insert={() => onInsert(selected)} />}
        <button type="button" disabled={library.pocket.disabled} onClick={() => void library.clip(selected)}>
          {selected.saved ? '移除摘录' : '摘选中文本'}</button>
        <button type="button" onClick={() => setSnippet(undefined)}>取消</button>
      </div>}
      {!lines.length && <><small>仅供表达参考</small><p>{note.body || '正文待补'}</p></>}
      {parts.filter(({row}) => row.label !== '对标标题').map(line)}
      {lines.length > 0 && !note.body?.trim() && <small>正文待补。</small>}
    </div>
    {candidate && onPick && <button type="button" disabled={library.full}
      onClick={() => onPick(candidate)}><IntelligenceIcon name="add" />{library.full ? '画布素材已满' : '加入画布'}</button>}
    {library.feed.voicePage?.isError && <button type="button" onClick={() => void library.feed.voicePage?.refetch()}>重试读取原评</button>}
    {comments.length > 0 && <section data-original-comments="">
      <strong>读者原话 · {comments.length}</strong>
      {comments.map(row => <div className={s.piece} key={row.id}>
        {!immersive && onInsert && <Handle item={row} insert={() => onInsert(row)} />}
        <span>{onInsert ? <Highlights text={row.text} marks={marks} context={context}/> : row.text}</span>
        <div className={s.edge}>
          <button type="button" disabled={library.bookmark.isPending} onClick={() => library.save(row)}>
            {row.saved ? '移除收藏' : '收藏原话材料'}</button>
        </div>
      </div>)}
    </section>}
  </article>;
}
