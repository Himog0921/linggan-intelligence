import { useState } from 'react';
import { humanMoment } from '../../../shared/formatting';
import { StudioIcon } from '../StudioIcon';
import type { Recall } from './recallMatches';
import type { LibraryItem } from './model';
import s from './Recall.module.css';

export function RecallBubble({ match, next, use }: {
  match: Recall; next?: () => void; use: (item: LibraryItem) => void;
}) {
  const [expanded, toggle] = useState(false);
  const { item, reason } = match;
  return <div className={s.recall} data-open={expanded}
    onKeyDown={e=>{ if(e.key==='Escape') {toggle(false);e.currentTarget.querySelector('button')?.focus();} }}
    onBlur={e=>{if(!e.currentTarget.contains(e.relatedTarget))toggle(false);}}>
    <button type="button" className={s.name} aria-expanded={expanded} onClick={()=>toggle(!expanded)}>
      <StudioIcon name="clock" size={13}/>{reason} · {item.label}
    </button>
    <div className={s.pop}>
      <small>{item.date && humanMoment(item.date)+'　'}{item.context || item.title}</small>
      <p>{item.text}</p>
      <div>
        <button type="button" disabled={!next} onClick={next}><StudioIcon name="fresh" size={13}/>换一条</button>
        <button type="button" onClick={()=>{toggle(false);use(item);}}>使用 ⌘J</button>
      </div>
    </div>
  </div>;
}
