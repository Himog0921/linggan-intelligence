import { useRef } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useSearchParams } from 'react-router';
import { readerOpening, verifiedQuoteOpening } from './presentation';
import { ApiError } from '../../shared/api';
import { createPlan, emptyDocument, getPlan, savePlan, sourceKey, type Material, type Picked, type Plan, type Source } from './api';

export function discoverUrl(domain:string,plan?:string):string {
  return '/insights/discovery?'+new URLSearchParams({domain_ref:domain,...(plan?{writing_plan:plan,writing_domain:domain}:{})});
}

export function preparePicks(domain:string, items:Picked[], saved:Material[]=[]):Material[] {
  const seen=new Set(saved.map(m=>sourceKey(m.source)));
  const next=[...saved];
  for(const item of items){
    const key=sourceKey(item.source);
    if(seen.has(key))continue;
    seen.add(key);
    const reference=item.expressionOnly||!!(item.domain&&item.domain!==domain);
    next.push({id:crypto.randomUUID(),source:item.source,usage:reference?'reference_only':'candidate',slot:reference?'reference':null});
  }
  if(next.length>64)throw new ApiError({kind:'http',status:422,code:'writing_material_limit'});
  return next;
}

// Only the server's validated projection can supply an opening. Never copy a card label into it.
export function withOpening(plan:Plan, wholeSelection=false):Plan {
  if(wholeSelection&&!plan.document.paragraphs.length) {
    const paragraphs=plan.document.paragraphs.slice();
    const materials=plan.document.materials.map(m=>{
      if(m.source.kind!=='selection_fragment'||m.usage!=='candidate')return m;
      const src=plan.sources.find(s=>s.material_id===m.id);
      if(!src||src.state!=='available'||src.expression_only||!src.text?.trim())return m;
      const key=m.source.slot_key;
      if(key!=='quote'&&key!=='step'&&key!=='approach')return m;
      const text=key==='quote'?verifiedQuoteOpening(src):src.text.trim();
      if(!text||paragraphs.some(p=>p.text===text))return m;
      const paragraph={id:crypto.randomUUID(),material_id:m.id,text};
      if(key==='quote')paragraphs.unshift(paragraph);
      else paragraphs.push(paragraph);
      return {...m,usage:'adopted' as const,slot:key==='quote'?'opening' as const:key==='approach'?'visual' as const:'body' as const};
    });
    return paragraphs.length?{...plan,document:{...plan.document,materials,paragraphs}}:plan;
  }
  if(plan.document.paragraphs.length)return plan;
  const m=plan.document.materials.find(x=>x.source.kind==='reader_quote'&&x.usage==='candidate');
  const src=m&&plan.sources.find(s=>s.material_id===m.id);
  if(!m||!src||src.state!=='available'||src.expression_only||!src.text?.trim())return plan;
  return {...plan,document:{...plan.document,
    materials:plan.document.materials.map(x=>x===m?{...x,usage:'adopted',slot:'opening'}:x),
    paragraphs:[{id:crypto.randomUUID(),material_id:m.id,text:verifiedQuoteOpening(src)??readerOpening(src.text,src.context)}],
  }};
}

export function useWritingSelection(memberRef:string,domain:string){
  const [params,setParams]=useSearchParams();
  const client=useQueryClient();
  const queryKey=['insights','writing-basket',memberRef,domain];
  // One tab, one signed-in member. A trip to the writing list must not discard picks.
  const {data:items}=useQuery<Picked[]>({queryKey,queryFn:()=>client.getQueryData<Picked[]>(queryKey)??[],enabled:false,initialData:[],gcTime:30*60*1000});
  const pending=useRef<{intent:string;id:string}|null>(null);
  const scope=memberRef+'/'+domain;

  function toggle(item:Picked) {
    client.setQueryData<Picked[]>(queryKey,(list=[])=>{
      const key=sourceKey(item.source);
      return list.some(x=>sourceKey(x.source)===key)?list.filter(x=>sourceKey(x.source)!==key):[...list,item];
    });
  }
  function clear(){client.setQueryData<Picked[]>(queryKey,[]);}
  function detach(){
    const next=new URLSearchParams(params);
    next.delete('writing_plan'); next.delete('writing_domain'); setParams(next,{replace:true});
  }
  async function open(title:string,existingPlan?:string,group?:Picked[]):Promise<Plan>{
    let plan:Plan;
    if(existingPlan){
      const previous=await getPlan(existingPlan);
      if(previous.domain_ref!==domain)throw new ApiError({kind:'http',status:403,code:null});
      const materials=preparePicks(domain,items,previous.document.materials);
      plan=materials.length===previous.document.materials.length?previous:await savePlan({...previous,document:{...previous.document,materials}});
    }else{
      const chosen=group??items;
      const intent=JSON.stringify([scope,title,!!group,chosen.map(x=>sourceKey(x.source))]);
      const prior=pending.current;
      const ref=prior?.intent===intent?prior.id:crypto.randomUUID();
      const create=()=>createPlan(domain,title.trim(),{...emptyDocument(),materials:preparePicks(domain,chosen)},ref);
      pending.current={intent,id:ref};
      plan=prior?.intent===intent?await getPlan(ref).catch(e=>{
        if(e instanceof ApiError&&e.failure.kind==='http'&&e.failure.status===404)return create();
        throw e;
      }):await create();
      const seeded=withOpening(plan,!!group);
      if(seeded!==plan)plan=await savePlan(seeded);
      pending.current=null;
    }
    if(!group)clear();
    return plan;
  }
  return {items,toggle,clear,has:(source:Source)=>items.some(x=>sourceKey(x.source)===sourceKey(source)),open,active:params.get('writing_plan'),detach};
}
