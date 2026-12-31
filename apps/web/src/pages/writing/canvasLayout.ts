import type { Material, Paragraph, Plan, Slot } from './api';
import { materialLabel } from './presentation';

export const lanes = [
  ['钩子开头','反常识或具体瞬间','opening'],
  ['场景共鸣','读者原话与痛点','body'],
  ['视角转折','打破惯性归因','contrast'],
  ['具体做法','可落地的下一步','reference'],
  ['互动收尾','二选一或轻提问','ending'],
] as const;
const laneOf: Record<Slot, number> = { opening: 0, title: 0, visual: 0, body: 1, contrast: 2, reference: 3, ending: 4 };
export type Point = { x: number; y: number };
export type Sticky = { id: string; text: string; lane: number; point: Point };
export type Card = {
  id: string; lane: number; point?: Point; material?: Material; readable: boolean;
  kind: string; text: string; reference?: boolean; title?: string | null;
};
export type Placement = Card & { point: Point; height: number };
export type Drag = Point & { id: string };
export const laneX = (index: number) => 32 + index * 300;
export const nearest = (x: number) => Math.max(0,Math.min(4,Math.round((x - 32) / 300)));

export function collect(plan: Plan, checking: boolean, notes: Sticky[]): Card[] {
  const lookup = new Map(plan.sources.map(item => [item.material_id, item]));
  const rows = plan.document.materials.map((material, i) => {
    const { id, slot } = material;
    const point = plan.document.layout[id];
    const linked = lookup.get(id);
    const readable = !checking && linked?.state === 'available';
    const reference = material.usage === 'reference_only' || linked?.expression_only;
    const excerpt = reference ? linked?.editorial_use : linked?.text;
    return {
      id, point, material, readable, reference,
      lane: slot ? laneOf[slot] : point ? nearest(point.x) : i % lanes.length,
      kind: materialLabel(material), title: readable ? linked.title : '',
      text: readable ? excerpt || linked.title || '查看已采来源' : checking ? '正在核对出处…' : '来源暂不可用',
    };
  });
  return [...notes.map(note => ({ ...note, readable: true, kind: '灵感便签' })), ...rows];
}

// Keep the original viewport geometry, including the gap left by a dragged card.
export function arrange(cards: Card[], heights: Record<string, number>, free: boolean, width: number, drag?: Drag) {
  const columns = Math.max(1, Math.floor((width - 36) / 284));
  const rows: Placement[] = [];
  const counts: number[] = [];
  let bottom = 600;
  let right = free ? 0 : 1526;
  const sized = cards.map((card,i) => ({ ...card, rank:card.point?.y ?? 86 + i * 240, height: heights[card.id] ?? (card.material ? 228 : 186) }));
  if (free) {
    const occupied = sized.flatMap(c => c.point ? [{ ...c.point, height: c.height }] : []);
    let next = 0;
    for (const c of sized) {
      let point = c.point;
      if (!point) {
        do {
          point = { x: 24 + (next % columns) * 284, y: 32 + Math.floor(next / columns) * 260 };
          next++;
        } while (occupied.some(r => Math.abs(r.x - point!.x) < 274 && r.y < point!.y + c.height + 12 && point!.y < r.y + r.height + 12));
        occupied.push({ ...point, height: c.height });
      }
      if (drag?.id === c.id) point = { x: drag.x, y: drag.y };
      rows.push({ ...c, point });
      right = Math.max(right, point.x + 320);
      bottom = Math.max(bottom, point.y + 340);
    }
  } else {
    const buckets = lanes.map(() => [] as typeof sized);
    let moving: (typeof sized)[number] | undefined;
    for (const c of sized) {
      if (drag?.id === c.id) moving = c;
      else buckets[c.lane]!.push(c);
    }
    buckets.forEach((list, lane) => {
      list.sort((a,b) => a.rank - b.rank);
      if (drag && moving && nearest(drag.x) === lane) {
        let y = 86;
        const before = list.findIndex(c => {
          const earlier = drag.y + moving!.height / 2 < y + c.height / 2;
          y += c.height + 12;
          return earlier;
        });
        list.splice(before === -1 ? list.length : before,0,moving);
      }
      let y = 86;
      for (const card of list) {
        rows.push({ ...card, lane, point: { x: laneX(lane), y } });
        y += card.height + 12;
      }
      counts.push(list.length);
      bottom = Math.max(bottom, y + 56);
    });
  }
  return { rows, counts, right, bottom };
}

// Referenced text stays attached to its original source. Expression-only
// sources may guide a draft but cannot be imported as authored paragraphs.
export function weave(rows: Placement[], free: boolean): Paragraph[] {
  const order = (row: Placement) => free ? Math.floor(row.point.x / 280) : row.lane;
  return [...rows].sort((a,b) => order(a) - order(b) || a.point.y - b.point.y).flatMap<Paragraph>(row => {
    if (!row.readable || row.reference) return [];
    const text = row.material ? row.material.note?.trim() || '【参考原话】' + row.text : row.text.trim();
    return text ? [{ id: crypto.randomUUID(), text, material_id: row.material?.id ?? null }] : [];
  });
}
