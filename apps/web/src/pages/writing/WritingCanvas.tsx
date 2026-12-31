import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import type { Material, Plan, Slot } from './api';
import type { Library } from './library/useLibrary';
import { slotLabel } from './presentation';
import { StudioIcon as Icon } from './StudioIcon';
import { arrange, collect, laneX, lanes, nearest, weave, type Drag, type Placement, type Point, type Sticky } from './canvasLayout';
import { key, readLocal } from './editions/editions';
import s from './Canvas.module.css';

type Props = {
  focusCard?: string | null;
  onMoveCard: (id: string, point: Point) => void;
  onOpenCard: (id: string, action: 'material' | 'source', trigger: HTMLElement) => void;
  onFind: () => void;
  plan: Plan; checking: boolean; library: Library;
  onSelectSlot: (slot: Slot) => void; onSlot: (id: string, slot: Slot | null) => void;
  onTitle: (title: string) => void; onWrite: () => void;
  onNoteCount?: (count: number) => void;
  onChange: (change: (plan: Plan) => Plan) => void; onRemove: (material: Material) => void; onNotice: (msg: string) => void;
};

type Board = { notes: Sticky[]; tags: Record<string, number>; free: boolean };
type Grab = { x: number; y: number; start: Point; id?: string };
const tags = ['默认', '支持', '反例', '观点'];
const bounded = (n: number) => Math.max(0,Math.round(n));

export function WritingCanvas({ plan, checking, library, focusCard, onMoveCard, onOpenCard, onFind,
  onWrite, onSelectSlot, onSlot, onChange, onRemove, onNotice, onNoteCount }: Props) {
  const storage = key(plan, 'board');
  const [board,setBoard] = useState(() => readLocal<Board>(storage, {
    notes: [], tags: {}, free: Object.keys(plan.document.layout).length > 0,
  }));
  const { free, notes } = board;
  const [zoom,setZoom] = useState(1);
  const [width,setWidth] = useState(1440);
  const [heights,setHeights] = useState<Record<string, number>>({});
  const [drag,setDrag] = useState<Drag>();
  const grab = useRef<Grab | null>(null);
  const viewport = useRef<HTMLDivElement>(null);
  const [focus,setFocus] = useState(focusCard);
  const cards = collect(plan, checking, notes);
  const { rows, counts, right, bottom } = arrange(cards, heights, free, width, drag);
  const ghost = !free && drag && rows.find(c => c.id === drag.id);

  useEffect(() => {
    const el = viewport.current!;
    function wheel(event: WheelEvent) {
      if (!event.ctrlKey && !event.metaKey) return;
      event.preventDefault();
      setZoom(z => Math.max(.45,Math.min(1.6,z + (event.deltaY < 0 ? .08 : -.08))));
    }
    el.addEventListener('wheel',wheel,{ passive:false });
    return () => el.removeEventListener('wheel',wheel);
  }, []);
  useEffect(() => {
    if (!window.ResizeObserver) return;
    const observer = new ResizeObserver(entries => {
      const measured: Record<string, number> = {};
      for (const entry of entries) {
        const el = entry.target as HTMLElement;
        if (el.dataset.boardCard) measured[el.dataset.boardCard] = el.offsetHeight;
        else setWidth(el.clientWidth);
      }
      if (Object.keys(measured).length) setHeights(prev => ({ ...prev, ...measured }));
    });
    observer.observe(viewport.current!);
    viewport.current!.querySelectorAll('[data-board-card]').forEach(el => observer.observe(el));
    return () => observer.disconnect();
  }, [cards.length]);
  useEffect(() => {
    if (!focus) return;
    const el = document.getElementById('board-' + focus);
    (el?.querySelector('textarea') || el)?.focus({ preventScroll:true });
    el?.scrollIntoView?.({ block:'nearest', inline:'nearest' });
  }, [focus]);

  function save(patch: Partial<Board>) {
    const next = { ...board, ...patch };
    setBoard(next);
    if (next.notes.length !== notes.length) onNoteCount?.(next.notes.length);
    try { localStorage.setItem(storage, JSON.stringify(next)); }
    catch { onNotice('本机无法保存便签和标记，请离开画布前复制内容。'); }
  }
  function add(lane = (notes.length + 1) % lanes.length, at?: Point) {
    const id = crypto.randomUUID();
    const point = free ? at ?? { x: 48 + ((notes.length + 1) % 3) * 290, y: 64 }
      : { x: laneX(lane), y: bottom };
    save({ notes: [...notes,{ id, lane, point, text:'' }] });
    setFocus(id);
  }
  function editCard(row: Placement, text: string) {
    if (!row.material) save({ notes: notes.map(note => note.id === row.id ? { ...note,text } : note) });
    else onChange(current => ({ ...current, document:{ ...current.document,
      materials: current.document.materials.map(m => m.id === row.id ? { ...m, note:text } : m),
    } }));
  }
  function place(next: Placement[]) {
    const positions = new Map(next.map(c => [c.id, c]));
    save({ notes: notes.map(note => {
      const card = positions.get(note.id)!;
      return { ...note, point:card.point, lane:card.lane };
    }) });
    onChange(current => ({ ...current, document:{ ...current.document,
      materials: current.document.materials.map(material => {
        const card = positions.get(material.id);
        return !free && card && cards.find(c => c.id === card.id)?.lane !== card.lane
          ? { ...material, slot:lanes[card.lane]![2] } : material;
      }),
      layout:Object.fromEntries(next.filter(c => c.material).map(c => [c.id,c.point])),
    } }));
  }
  function move(position: Drag) {
    if (!free) place(arrange(cards,heights,false,width,position).rows);
    else {
      const { id,x,y } = position;
      if (notes.some(n => n.id === id)) {
        save({ notes:notes.map(n => n.id === id ? { ...n,point:{ x,y },lane:nearest(x) } : n) });
      } else onMoveCard(id, { x,y });
    }
  }
  function reset() {
    place(arrange(cards.map((c,i) => ({ ...c, point:undefined, lane:free ? c.lane : i % lanes.length })),
      heights,free,width).rows);
    viewport.current?.scrollTo?.(0,0);
  }
  function keyMove(event: KeyboardEvent, row: Placement) {
    if (event.target !== event.currentTarget || !event.altKey || !event.key.startsWith('Arrow')) return;
    event.preventDefault();
    const step = free ? 16 : 300;
    const dy = free ? 16 : row.height + 12;
    move({ id:row.id, x:bounded(row.point.x + (event.key === 'ArrowRight' ? step : event.key === 'ArrowLeft' ? -step : 0)),
      y:bounded(row.point.y + (event.key === 'ArrowDown' ? dy : event.key === 'ArrowUp' ? -dy : 0)) });
  }
  function start(event: PointerEvent<HTMLDivElement>) {
    if (event.button !== 0 || (event.target as HTMLElement).closest('button,input,textarea,select')) return;
    const id = (event.target as HTMLElement).closest<HTMLElement>('[data-board-card]')?.dataset.boardCard;
    const el = event.currentTarget;
    const start = rows.find(c => c.id === id)?.point || { x:el.scrollLeft,y:el.scrollTop };
    grab.current = { id, x:event.clientX,y:event.clientY,start };
    el.setPointerCapture?.(event.pointerId);
  }
  function pan(event: PointerEvent<HTMLDivElement>) {
    const handle = grab.current;
    if (!handle) return;
    const { id, start } = handle;
    const dx = event.clientX - handle.x;
    const dy = event.clientY - handle.y;
    if (id) setDrag({ id, x:bounded(start.x + dx / zoom), y:bounded(start.y + dy / zoom) });
    else event.currentTarget.scrollTo(start.x - dx,start.y - dy);
  }
  function finish() {
    if (drag) move(drag);
    grab.current = null;
    setDrag(undefined);
  }
  function join() {
    const added = weave(rows,free);
    if (!added.length) { onNotice('画布里没有可拼入的内容，请先填写便签或选入可用素材。'); return; }
    if (added.length + plan.document.paragraphs.length > 256) { onNotice('拼入后超过 256 段，请先精简正文。'); return; }
    const links = new Set(added.map(p => p.material_id));
    onChange(current => ({ ...current, document:{ ...current.document,
      paragraphs:[...current.document.paragraphs, ...added],
      materials:current.document.materials.map(m => links.has(m.id) ? { ...m,usage:'adopted' } : m),
    } }));
    onWrite();
    onNotice('已按叙事顺序拼入 ' + added.length + ' 段内容。' + (rows.length > added.length ? '已跳过空便签、仅供参考和不可用的来源。' : ''));
  }

  return <div className={s.board}>
    <header className={s.boardbar}>
      <b>素材画布 · {cards.length} 张卡片</b>
      <small>{free ? '自由白板模式 · 双击空白新建便签 · ⌘+滚轮缩放' : '拖入泳道自动磁吸对齐 · 泳道内自动顺排不重叠'}</small>
      <div className={s.row}>
        <div className={s.boardSeg}>
          <button aria-pressed={!free} onClick={() => save({ free:false })}>磁吸泳道</button>
          <button aria-pressed={free} onClick={() => save({ free:true })}>自由白板</button>
        </div>
        <button className={s.btn} onClick={() => add()}><Icon name="plus" />灵感便签</button>
        <button className={s.btn} aria-label="缩小" onClick={() => setZoom(Math.max(.5,zoom - .1))}>−</button>
        <button className={s.quiet} title="重置缩放" onClick={() => setZoom(1)}>{Math.round(zoom * 100)}%</button>
        <button className={s.btn} aria-label="放大" onClick={() => setZoom(Math.min(1.6,zoom + .1))}>＋</button>
        <button className={s.btn} onClick={reset}>{free ? '自动排列' : '重新归位'}</button>
        <button className={s.primary} disabled={checking} onClick={join}><Icon name="spark" />按顺序拼入正文</button>
      </div>
    </header>
    <div className={s.viewport} ref={viewport} onPointerDown={start} onPointerMove={pan} onPointerUp={finish}
      onPointerCancel={() => { grab.current = null; setDrag(undefined); }}
      onDoubleClick={event => {
        if ((event.target as HTMLElement).closest('button,article')) return;
        const el = event.currentTarget;
        const rect = el.getBoundingClientRect();
        const x = Math.max(16,(event.clientX - rect.left + el.scrollLeft) / zoom - 131);
        const y = Math.max(16,(event.clientY - rect.top + el.scrollTop) / zoom - 60);
        add(nearest(x),{ x,y });
      }}>
      <div className={s.plane} style={{ width:right || undefined, height:bottom + (free ? 0 : 32), transform:'scale(' + zoom + ')' }}>
        {!free && <div className={s.boardLanes}>{lanes.map(([name,hint,slot],i) =>
          <section key={name} className={s.boardLane} data-hot={ghost && ghost.lane === i} style={{ minHeight:bottom - 18 }}>
            <div className={s.laneHead}>
              <div><b>0{i + 1} <span>{name}</span></b><small>{hint}</small></div>
              <button aria-label="＋ 选材料" title={'为「' + name + '」选材料'} className={s.laneCount}
                data-has={!!counts[i]} onClick={() => onSelectSlot(slot)}>{counts[i]}</button>
            </div>
            <button className={s.laneAddBtn} onClick={() => add(i)}><Icon name="plus" />在此泳道记便签</button>
          </section>)}
        </div>}
        {ghost && <div className={s.dropSlot} style={{ left:ghost.point.x,top:ghost.point.y,height:ghost.height }} />}
        {rows.map((row,i) => {
          const { id,material,readable } = row;
          const moving = drag?.id === id;
          const spot = moving ? drag : row.point;
          const tag = board.tags[id] ?? (material ? 0 : 3);
          const linked = plan.document.paragraphs.some(p => p.material_id === id);
          return <article key={id} id={'board-' + id} data-board-card={id} data-tag={tag} data-moving={moving}
            className={material ? s.card : s.card + ' ' + s.stickyCard} style={{ left:spot.x,top:spot.y }} tabIndex={0}
            role="group" aria-label={row.kind + '：' + row.text.slice(0,36)} onKeyDown={event => keyMove(event,row)}>
            <div className={s.drag} title="拖动卡片，或按 Alt + 方向键移动">
              <span className={s.cardOrder}>#{i + 1}</span><span className={s.badge}>{row.kind}
                {material && <select aria-label="卡片用途" value={material.slot ?? ''} title="更改卡片用途"
                  onChange={e => onSlot(id,(e.target.value as Slot) || null)}>
                  <option value="">待用</option>
                  {Object.entries(slotLabel).map(([value,label]) => <option key={value} value={value}>{label}</option>)}
                </select>}
              </span>
              <div className={s.cardTags}>{tags.map((name,index) => <button key={name} className={s.cardTagDot}
                title={name} aria-label={name} aria-pressed={tag === index}
                onClick={() => save({ tags:{ ...board.tags,[id]:index } })} />)}</div>
            </div>
            {material && <p>{row.text}</p>}
            {material && readable && <button className={s.src} onClick={e => onOpenCard(id,'source',e.currentTarget)}>
              <Icon name="link" />{row.title || '看出处 ↗'}</button>}
            {readable && <textarea rows={3} aria-label={material ? '素材备注' : '便签内容'} maxLength={2000}
              placeholder={material ? '写下这条素材怎么用…' : '写下你的观点、金句或段落草图…'}
              value={material ? material.note || '' : row.text} onChange={e => editCard(row,e.target.value)} />}
            <div className={s.between}>
              {material ? <>
                <button className={s.quiet} disabled={linked} title={linked ? '请先解除正文关联' : undefined} onClick={() => onRemove(material)}>移出</button>
                <button className={s.text} onClick={e => onOpenCard(id,'material',e.currentTarget)}>对照写作 <Icon name="arrow" /></button>
              </> : <>
                <small>本机便签</small>
                <button className={s.text} disabled={!row.text.trim() || !!library.pocket.disabled}
                  onClick={async () => onNotice(await library.remember(row.text) ? '已存入账号手记。' : '手记未保存，请重试。')}>存入手记</button>
                <button className={s.quiet} onClick={() => save({ notes:notes.filter(n => n.id !== id) })}>删除</button>
              </>}
            </div>
          </article>;
        })}
        {!rows.length && <div className={s.boardEmpty}>画布里还没有卡片。点击任意泳道底部「记便签」、双击空白处，或去评论库摘录读者原话。
          <br /><br /><button className={s.btn} onClick={onFind}>从素材库添加</button>
        </div>}
      </div>
    </div>
  </div>;
}
