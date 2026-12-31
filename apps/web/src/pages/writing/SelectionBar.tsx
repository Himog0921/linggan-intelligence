import { useLayoutEffect, useRef } from 'react';
import { createPortal } from 'react-dom';
import { StudioIcon } from './StudioIcon';
import css from './Studio.module.css';

export type Passage = {x:number; y:number; text:string; title:boolean};

export function SelectionBar({passage,lock,remember,search,close}:{
  passage:Passage; lock:()=>void; remember:()=>void; search:()=>void; close:()=>void;
}) {
  const bar=useRef<HTMLDivElement>(null);
  useLayoutEffect(()=>{
    const panel=bar.current!;
    const {x,y}=passage;
    panel.style.left=Math.max(8,Math.min(innerWidth-panel.offsetWidth-8,x-panel.offsetWidth/2))+'px';
    panel.style.top=(y<90?y+24:y-56)+'px';
    function dismiss(event:Event){
      if(event.target instanceof Node && !panel.contains(event.target))close();
    }
    document.addEventListener('pointerdown',dismiss,true);
    document.addEventListener('scroll',dismiss,true);
    document.addEventListener('keydown',dismiss,true);
    return ()=>{
      document.removeEventListener('pointerdown',dismiss,true);
      document.removeEventListener('scroll',dismiss,true);
      document.removeEventListener('keydown',dismiss,true);
    };
  },[passage,close]);
  return createPortal(<div className={css.selectionBar} ref={bar} role="group" aria-label="选区操作"
    onPointerDown={e=>e.preventDefault()} onClick={close}>
    <button type="button" onClick={lock}><StudioIcon name="target" size={14}/>锁定找相似</button>
    <button type="button" onClick={remember}><StudioIcon name="cut" size={14}/>存积累</button>
    <button type="button" onClick={search}><StudioIcon name="search" size={14}/>速搜</button>
  </div>,document.body);
}
