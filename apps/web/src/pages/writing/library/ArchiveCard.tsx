import { useState } from 'react';
import { humanMoment } from '../../../shared/formatting';
import { Frame } from '../../insights/Notes';
import { StudioIcon } from '../StudioIcon';
import { Highlights } from './Highlights';
import { emphasis } from './motifs';
import { Handle } from './WorkStory';
import type { Actions } from './Feed';
import type { LibraryItem } from './model';
import type { RailContext } from './rail';
import s from './Rail.module.css';

type Props = Actions & Pick<RailContext, 'onDropHeld' | 'adopted'> & {
  item: LibraryItem; context:string; edit: (item: LibraryItem) => void; trace: (id:string) => void;
};

export function ArchiveCard({ item, context, library, onPick, onInsert, onAttach, onDropHeld, adopted, edit, trace }: Props) {
  const [open, expand] = useState(false);
  const [zoom, enlarge] = useState(false);
  const held = library.rail.tab === 'held';
  const clip = library.feed.clips.includes(item.id);
  const material = item.heldMaterial;
  const image = item.images?.[0];
  const reusable = !item.referenceOnly;
  const insert = item.label === '句式' ? '套句式' : item.label === '结构' ? '套结构' : '插入';
  return <article className={s.bit}>
    <div className={s.by}>
      <strong>{item.label}</strong>
      <span>{item.manual ? item.context : item.held ? '本篇' : ''}</span>
      <small title={humanMoment(item.date)}>{item.date && humanMoment(item.date).slice(5,10)}</small>
      {item.manual && !held && <button type="button" title="编辑积累" aria-label="编辑积累" onClick={() => edit(item)}><StudioIcon name="write" size={14}/></button>}
      {held && material && adopted?.has(material.id) ? <small>正文已采用</small> :
        held && (clip || (material && onDropHeld)) ?
          <button type="button" aria-label="移出本篇，保留积累" title="移出本篇，保留积累" onClick={() => {
            if (material) onDropHeld?.(material);
            if (clip) library.feed.clip(item.id,false);
          }}><StudioIcon name="x" size={13}/></button> :
          !held && item.saved && <button className={s.remove} type="button" disabled={item.reader ? library.bookmark.isPending : library.pocket.disabled}
            onClick={() => library.save(item)}>移除</button>}
    </div>
    <div className={s.text}>
      {reusable && <Handle item={item} insert={() => onInsert(item)} />}
      {image && <button className={s.picture} type="button" aria-label="查看摘录图片" aria-expanded={zoom} onClick={() => enlarge(!zoom)}>
        <Frame url={image} alt="摘录图片"/></button>}
      <span data-clamp={!open && item.text.length > 115}><Highlights text={item.text} marks={emphasis} context={context}/></span>
    </div>
    <div className={s.bottom}>
      {item.href ? <a className={s.origin} href={item.href} target="_blank" rel="noreferrer"><StudioIcon name="link" size={12}/>{item.title}</a> :
        item.kind === 'reader' ? <button type="button" className={s.origin} onClick={() => trace(item.id)}><StudioIcon name="link" size={12}/>{item.title}</button> :
        item.manual ? <small className={s.origin}>{item.title}</small> :
        <button type="button" className={s.origin} onClick={() => expand(!open)}><StudioIcon name="link" size={12}/>{item.title}</button>}
      <div className={s.operations}>
        {item.text.length > 115 && <button type="button" onClick={() => expand(!open)}>{open ? '收起' : '展开'}</button>}
        {!item.held && <button type="button" aria-label="摘到本篇" title="摘到本篇"
          disabled={!!item.reader && library.full} onClick={() => {
            if (onPick && item.reader && item.candidate) onPick(item.candidate);
            else library.feed.clip(item.id, true);
          }}><StudioIcon name="mini" size={14}/></button>}
        <button type="button" aria-label="挂到本段" title="挂到本段" onClick={() => onAttach(item)}><StudioIcon name="pin" size={14}/></button>
        {reusable ? <button type="button" className={s.use} onClick={() => onInsert(item)}>{insert}<StudioIcon name="arrow" size={12}/></button> :
          image && <button type="button" className={s.use} onClick={() => enlarge(!zoom)}>{zoom ? '收起图片' : '看大图'}</button>}
      </div>
    </div>
    {open && item.context && !item.manual && <p>{item.context}</p>}
  </article>;
}
