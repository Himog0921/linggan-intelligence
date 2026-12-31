import { useRef, useState, useLayoutEffect, type RefObject } from 'react';
import { ActionButton } from '../../shared/ActionButton';
import { EvidenceField, EvidenceNotes, useEvidence } from './evidence';
import { LIBRARY_MIME, type LibraryItem } from './library';
import type { Material, Paragraph, Plan } from './api';
import { dropOffset, type Cursor } from './draftFlow';
import { changedRun, restoreRange, textRuns, toCursor } from './paperRanges';
import { readableParagraphs, slotLabel } from './presentation';
import css from './Studio.module.css';

export function FlowPaper({ active, locked, draft, cursor, separators, setSeparators, onActive, onEdit, onCompose, onInsert, onSource, onRemove, onMove, onNotice, onCollect, checking }: {
  active?: string;
  locked?: boolean;
  draft: Plan;
  cursor: RefObject<Cursor | undefined>;
  separators: Map<string,string>;
  setSeparators: (next:Map<string,string>)=>void;
  onActive: (id: string, selection:string, offset:number) => void;
  onEdit: (paragraphs: Paragraph[], spacingChanged?:boolean) => void;
  onCompose: (value: boolean) => void;
  onInsert: (item: LibraryItem, cursor: Cursor) => void;
  onSource: (material: Material) => void;
  onRemove: (paragraph: Paragraph) => void;
  onMove: (id: string, direction: 1 | -1) => void;
  onNotice: (text: string) => void;
  onCollect?: (text: string) => void;
  checking: boolean;
}) {
  const { fields, library, focus } = useEvidence();
  // The first field is editable before the first keystroke without saving a placeholder.
  const [empty] = useState<Paragraph>(()=>({id:crypto.randomUUID(),text:'',material_id:null}));
  const { materials } = draft.document;
  const paragraphs = draft.document.paragraphs.length ? draft.document.paragraphs : [empty];
  const readable = new Set(readableParagraphs(draft));
  useLayoutEffect(() => {
    if (window.CSS?.supports?.('field-sizing', 'content')) return;
    const resize = () => {
      for (const field of new Set([...fields.current.values()].map(p=>p.field))) {
        field.style.height = 'auto';
        if (field.scrollHeight) field.style.height = field.scrollHeight + 'px';
      }
    };
    resize();
    window.addEventListener('resize', resize);
    return () => window.removeEventListener('resize', resize);
  }, [fields, draft.document.paragraphs]);

  // Keep one moving gutter while the browser lays out the paragraph mirrors.
  const gutter=useRef<HTMLElement>(null);
  useLayoutEffect(()=>{
    const bar=gutter.current;
    const page=bar?.parentElement;
    if(!bar || !page)return;
    const line=page.querySelector<HTMLElement>('article[data-current=true]');
    bar.hidden=!line;
    if(!line)return;
    const position=()=>{
      const box=line.getBoundingClientRect();
      bar.style.transform='translateY('+(box.top-page.getBoundingClientRect().top)+'px)';
      bar.style.height=Math.min(220,box.height-6)+'px';
    };
    position();
    if(typeof ResizeObserver==='undefined')return;
    const observer=new ResizeObserver(position);
    observer.observe(page);
    observer.observe(line);
    return ()=>observer.disconnect();
  },[active,separators,draft.document.paragraphs,draft.sources]);

  function place(id:string, offset:number) {
    requestAnimationFrame(()=>restoreRange(fields.current,{id,start:offset,end:offset}));
  }

  return <><i ref={gutter} className={css.gutter} data-locked={locked} data-busy={library.readerLoading} aria-hidden="true" />
  {textRuns(paragraphs,separators).map(run=>{
    const first=run.paragraphs[0]!;
    const material=materials.find(m=>m.id===first.material_id);
    const label=material?.slot ? slotLabel[material.slot] :
      run.paragraphs.length>1 ? '正文' : `第 ${run.index+1} 段`;
    const remember=(field:HTMLTextAreaElement)=>{
      const {selectionStart:start,selectionEnd:end,selectionDirection}=field;
      const range=toCursor(run.spans,start,end,selectionDirection);
      cursor.current=range;
      focus(range.id);
      const text=field.value.slice(start,end).trim();
      onActive(range.id,first.material_id?'':text,range.start);
    };
    const edit=(value:string)=>{
      // Never split or merge an extract into author-owned text.
      const change=first.material_id ? {rows:[{...first,text:value}],separators:new Map<string,string>()} : changedRun(run,value);
      if(paragraphs.length-run.paragraphs.length+change.rows.length>256 || change.rows.some(p=>p.text.length>20000)) {
        onNotice('每篇最多 256 段，每段最多两万字。请缩短后重试。');
        return;
      }
      // A Backspace between two newline characters changes only the native
      // text, not the persisted paragraph records. Render that change too.
      const spaces=new Map(separators);
      for(const p of run.paragraphs.slice(1))spaces.delete(p.id);
      for(const [id,space] of change.separators) spaces.set(id,space);
      setSeparators(spaces);
      const next=paragraphs.slice();
      next.splice(run.index,run.paragraphs.length,...change.rows);
      onEdit(next,change.rows.every((p,i)=>p===run.paragraphs[i]) && change.rows.length===run.paragraphs.length);
    };
    return <div key={run.key} className={css.paragraph} data-continuous={!material && run.paragraphs.length === paragraphs.length}>
      {first!==empty && !readable.has(first) ? <p>{checking ? '正在核对关联来源…' : '关联内容已隐藏。'}</p> :
        <EvidenceField id={'writing-body-'+first.id} paragraph={{...first,text:run.text}} spans={run.spans} aria-label={label} rows={1}
          placeholder={run.index===0 ? '从这里开始写。输入 / 找原话，@ 找积累。' : '继续写…'}
          onCompose={onCompose} className={css.prose}
          onCut={event=>remember(event.currentTarget)}
          onSelect={event=>remember(event.currentTarget)} onFocus={event=>remember(event.currentTarget)}
          onText={edit}
          onDragOver={event=>{
            if(event.dataTransfer.types.includes(LIBRARY_MIME))event.preventDefault();
          }}
          onDrop={event=>{
            if(!event.dataTransfer.types.includes(LIBRARY_MIME))return;
            event.preventDefault();
            const item=library.items.find(row=>row.id===event.dataTransfer.getData(LIBRARY_MIME));
            if(!item){onNotice('这项素材已不可用，请重新选择。');return;}
            onInsert(item,toCursor(run.spans,dropOffset(event.currentTarget,event.clientX,event.clientY)));
          }}
          onKeyDown={event=>{
            if(event.defaultPrevented||event.nativeEvent.isComposing||event.keyCode===229||event.shiftKey||event.metaKey||event.ctrlKey)return;
            const {selectionStart:start,selectionEnd:end}=event.currentTarget;
            if(start!==end)return;
            const prev=paragraphs[run.index-1], next=paragraphs[run.index+run.paragraphs.length];
            if(material && event.key==='Enter' && end===run.text.length){
              event.preventDefault();
              if(paragraphs.length>=256){onNotice('每篇最多 256 段。');return;}
              const fresh={id:crypto.randomUUID(),text:''};
              const updated=paragraphs.slice();
              updated.splice(run.index+1,0,fresh);
              onEdit(updated);place(fresh.id,0);
            }else if(prev && readable.has(prev) && !start && ['Backspace','ArrowLeft','ArrowUp'].includes(event.key)){
              event.preventDefault();
              if(!run.text && event.key==='Backspace')onRemove(first);
              place(prev.id,prev.text.length);
            }else if(next && readable.has(next) && end===run.text.length && ['ArrowRight','ArrowDown'].includes(event.key)){
              event.preventDefault();place(next.id,0);
            }
          }}/>}
      <div className={css.anchors}>
        {run.paragraphs.map((p,i)=>{
          const index=run.index+i;
          const text=readable.has(p)?p.text:'';
          const gap=i ? (separators.get(p.id) ?? '\n\n').split('\n').length-2 : 0;
          return <article id={'writing-paragraph-'+p.id} key={p.id} className={css.paragraph}
            data-copy={text} style={{marginBlockStart:gap+'lh'}} data-current={active===p.id && !!text}>
            {p!==empty && <div className={css.tools}>
              <button type="button" aria-label={`第 ${index + 1} 段操作`}>⋮</button>
              <div>
                <ActionButton size="compact" variant="quiet" disabled={!index} aria-label={`上移第 ${index + 1} 段`} onClick={() => onMove(p.id, -1)}>上移</ActionButton>
                <ActionButton size="compact" variant="quiet" disabled={index === paragraphs.length - 1} aria-label={`下移第 ${index + 1} 段`} onClick={() => onMove(p.id, 1)}>下移</ActionButton>
                {!p.material_id && onCollect && !!p.text.trim() && <ActionButton size="compact" variant="quiet" onClick={() => onCollect(p.text)}>存整段</ActionButton>}
                <ActionButton size="compact" variant="quiet" onClick={() => onRemove(p)}>{material ? '放回备选' : '移除此段'}</ActionButton>
              </div>
            </div>}
            {material && <button className={css.from} onClick={() => onSource(material)}>看出处</button>}
            <EvidenceNotes paragraph={p}/>
          </article>;
        })}
      </div>
    </div>;
  })}</>;
}
