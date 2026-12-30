import { useState } from 'react';
import { authorOrUnknown } from '../../../shared/formatting';
import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import type { Detail } from '../../insights/api';
import { Metrics, Moment } from '../../insights/Notes';
import { LIBRARY_MIME, type LibraryItem } from './model';
import type { Actions } from './Feed';
import { Highlights } from './Highlights';
import { selectedClip } from './workClips';
import s from './Library.module.css';

export function Handle({ item, insert }: { item: LibraryItem; insert: () => void }) {
  return <button type="button" className={s.handle} draggable aria-label="拖入正文或点击插入"
    title="拖入正文或点击插入" onDragStart={event => {
      event.dataTransfer.setData(LIBRARY_MIME, item.id);
      event.dataTransfer.effectAllowed = 'copy';
    }} onClick={insert}>⠿</button>;
}

type Props = Pick<Actions, 'library'> & Partial<Actions> & {
  note: Detail; lines: LibraryItem[]; immersive: boolean; marks: ('情境' | '动作转折' | '时间数字')[];
};

export function WorkStory({ note, lines, library, onInsert, onAttach, onPick, immersive, marks }: Props) {
  const [snippet, setSnippet] = useState<string>();
  const selected = snippet && library.items.find(row => row.id === snippet);
  const candidate = lines[0]?.candidate;
  const comments = library.items.filter(item => item.reader?.profile === note.ref);
  function line(row: LibraryItem) {
    const saved = library.pocket.refs.includes(row.id);
    return <div key={row.id} className={s.piece} data-saved={saved}>
      {onInsert && <Handle item={row} insert={() => onInsert(row)} />}
      <span data-work-line=""><Highlights text={row.text} marks={marks} /></span>
      <div className={s.edge}>
        <button type="button" disabled={library.pocket.disabled} aria-pressed={saved}
          onClick={() => void library.clip({ ...row, saved })}>
          <IntelligenceIcon name={saved ? 'check' : 'archive'} />{saved ? '移除摘录' : '加入积累'}
        </button>
        {onAttach && <button type="button" onClick={() => onAttach(row)}>挂到本段</button>}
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
    <div className={s.meta}><span className={s.author} title={authorOrUnknown(note.author)}>{authorOrUnknown(note.author)}</span>
      {immersive ? <Moment at={note.published} /> : <Metrics note={note} />}</div>
    <h3>{lines[0]?.label === '对标标题' ? line(lines[0]) : note.title || '作品标题待补'}</h3>
    {immersive && <Metrics note={note} />}
    <div className={s.copy}>
      {selected && !immersive && <div className={s.snippet}>
        {onInsert && <Handle item={selected} insert={() => onInsert(selected)} />}
        <button type="button" disabled={library.pocket.disabled} onClick={() => void library.clip(selected)}>
          {selected.saved ? '移除摘录' : '摘选中文本'}</button>
        <button type="button" onClick={() => setSnippet(undefined)}>取消</button>
      </div>}
      {!lines.length && <><small>仅供表达参考</small><p>{note.body || '正文待补'}</p></>}
      {lines.filter(row => row.label !== '对标标题').map(line)}
      {lines.length > 0 && !note.body?.trim() && <small>正文待补。</small>}
    </div>
    {candidate && onPick && <button type="button" disabled={library.full}
      onClick={() => onPick(candidate)}><IntelligenceIcon name="add" />{library.full ? '画布素材已满' : '加入画布'}</button>}
    {library.feed.voicePage?.isError && <button type="button" onClick={() => void library.feed.voicePage?.refetch()}>重试读取原评</button>}
    {comments.length > 0 && <section data-original-comments="">
      <strong>读者原话 · 已读 {comments.length}</strong>
      {comments.map(row => <div className={s.piece} key={row.id}>
        {onInsert && <Handle item={row} insert={() => onInsert(row)} />}
        {row.text}
        <div className={s.edge}>
          <button type="button" disabled={library.bookmark.isPending} onClick={() => library.save(row)}>
            {row.saved ? '移除收藏' : '收藏原话材料'}</button>
        </div>
      </div>)}
    </section>}
  </article>;
}
