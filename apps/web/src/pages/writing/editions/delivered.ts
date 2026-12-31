import type { Plan, Receipt } from '../api';
import type { Memory } from '../library/memory';
import { key, readLocal } from './editions';
import { artwork, printable, readDeck, topicsText } from './graphics';

// The operations endpoint accepts plain documents. Keep the V13 presentation
// separately, bound to the server receipt, never to a mutable draft title.
export function snapshot(plan: Plan, account?: string) {
  const deck = readDeck(plan);
  return {
    title: plan.title, account, at: new Date().toISOString(),
    body: printable(plan).map(p=>p.text).filter(s=>s.trim()).join('\n\n'),
    tags: topicsText(deck.tags), images: artwork(plan, deck, account),
    memo: readLocal<string>(key(plan,'memo'),''),
  };
}
export type Delivered = ReturnType<typeof snapshot>;
const snapshotKey = (owner:string,domain:string,r:Receipt) =>
  ['writing.v13',owner,domain,r.plan,r.revision,'delivery',r.work].join(':');

export function loadDelivery(owner:string,domain:string,r:Receipt) {
  return readLocal<Delivered|null>(snapshotKey(owner,domain,r),null);
}

export function saveDelivery(owner:string,domain:string,r:Receipt,delivery:Delivered) {
  try { localStorage.setItem(snapshotKey(owner,domain,r),JSON.stringify(delivery));return true; }
  catch { return false; }
}

export function deliveryMemories({title,body}:Delivered, existing:readonly {text:string}[]): Memory[] {
  const lines=body.split(/\n+/).map(t=>t.trim()).filter(Boolean);
  const seen=new Set(existing.map(x=>x.text.trim()));
  const source='我交付的 · '+title.replace(/\s+/g,' ');
  return [title,lines[0],lines.at(-1)].flatMap((text,i)=>{
    if (!text || text.length>260 || seen.has(text.trim())) return [];
    seen.add(text.trim());
    return [{kind:'旧稿',text,reason:['标题','开头','结尾'][i]!,source}];
  });
}
