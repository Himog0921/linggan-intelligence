import type { Plan } from './api';
import { key, readLocal } from './editions/editions';

// The plan API owns the text and paragraph identifiers. Keep only the author's
// newline counts locally, scoped to the last acknowledged document revision.
type Layout = {revision:number; breaks:Record<string,number>};

export function loadSpacing(plan:Plan, member:string){
  const stored=readLocal<Layout | null>(key(plan,'spacing:'+member),null);
  const spaces=new Map<string,string>();
  if(!stored || stored.revision!==plan.revision)return spaces;
  for (const row of plan.document.paragraphs) {
    const n=stored.breaks?.[row.id];
    if(n && Number.isInteger(n) && n>0 && n<=20000)spaces.set(row.id,'\n'.repeat(n));
  }
  return spaces;
}

export function storeSpacing(plan:Plan, member:string, spaces:Map<string,string>){
  const name=key(plan,'spacing:'+member);
  const breaks:Record<string,number>={};
  for(const row of plan.document.paragraphs) {
    const n=spaces.get(row.id)?.match(/\n/g)?.length;
    if(n && n!==2 && !row.material_id)breaks[row.id]=n;
  }
  try {
    if(Object.keys(breaks).length)localStorage.setItem(name,JSON.stringify({revision:plan.revision,breaks}));
    else localStorage.removeItem(name);
  } catch { /* The active editor still preserves line breaks for this session. */ }
}
