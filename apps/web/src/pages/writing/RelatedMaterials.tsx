import { useQuery } from '@tanstack/react-query';
import { ActionButton } from '../../shared/ActionButton';
import { readMaterialPage, type ReaderMaterial } from '../insights/materialsApi';
import type { Material, Plan, Resolved } from './api';
import { organize } from './organize';
import { readableParagraphs } from './presentation';
import styles from './Writing.module.css';

type Candidate = { item:ReaderMaterial; quote:ReaderMaterial['quotes'][number] };

function asCard({item,quote}:Candidate,id:string) {
  const card:Material={id,usage:'candidate',source:{kind:'reader_quote',material_ref:item.ref,revision_ref:item.revision,evidence_ref:quote.ref}};
  const source:Resolved={material_id:id,state:'available',profile_ref:item.profile,title:item.workTitle,text:quote.text,
    context:quote.context,editorial_use:item.uses.find(u=>u.editorialUse)?.editorialUse,limits:item.uses.find(u=>u.limits)?.limits};
  return {card,source};
}

function candidates(plan:Plan,items:ReaderMaterial[],same:boolean) {
  const chosen=new Set(plan.document.materials.flatMap(m=>m.source.kind==='reader_quote'?[m.source.material_ref]:[]));
  const profiles=new Set(plan.sources.map(s=>s.profile_ref));
  const body=readableParagraphs(plan).map(p=>p.text).join('\n');
  const eligible=items.filter(m=>!m.counter&&!chosen.has(m.ref)&&m.domain===plan.domain_ref&&profiles.has(m.profile)===same);
  return eligible.flatMap(item=>{
    const quote=item.quotes.find(q=>q.text.trim().length>5&&!body.includes(q.text.trim()));
    if(!quote)return [];
    const {card,source}=asCard({item,quote},quote.ref);
    const proposal=organize({...plan,document:{...plan.document,materials:[card]},sources:[...plan.sources,source]})[0];
    if(!proposal||proposal.mode==='check'||proposal.mode==='reference')return [];
    return [{item,quote,proposal}];
  }).sort((a,b)=>Number(b.proposal.mode==='adapt')-Number(a.proposal.mode==='adapt'));
}

export function RelatedMaterials({plan,onPick}:{plan:Plan;onPick:(card:Material,source:Resolved)=>void}){
  const profile=plan.sources.find(s=>s.state==='available'&&!s.expression_only&&s.profile_ref)?.profile_ref;
  const filters={field:'quote' as const,q:'',counter:false,bookmarked:false};
  const within=useQuery({
    queryKey:['writing-related',plan.plan_ref,profile,'original'],
    queryFn:({signal})=>readMaterialPage({domain:plan.domain_ref,profile:profile??undefined},filters,null,signal),
    enabled:!!profile,gcTime:0,refetchOnWindowFocus:true,
  });
  const across=useQuery({
    queryKey:['writing-related',plan.plan_ref,'more'],
    queryFn:({signal})=>readMaterialPage({domain:plan.domain_ref},filters,null,signal),
    enabled:!!profile,gcTime:0,refetchOnWindowFocus:true,
  });
  if(!profile||plan.document.materials.length>=64)return null;
  const same=within.isSuccess?candidates(plan,within.data.items,true)[0]:undefined;
  const other=across.isSuccess?candidates(plan,across.data.items,false)[0]:undefined;
  if(!same&&!other)return null;
  return <section aria-label="可选补充">
    {[same,other].map((match,i)=>match&&<article key={match.quote.ref} className={styles.card}>
      <h3>{i===0?'同篇补充':'另一篇作品'} · {match.proposal.title}</h3>
      <blockquote>{match.quote.text}</blockquote>
      <p className={styles.status}>{match.item.workTitle||'作品标题待补'}</p>
      <ActionButton size="compact" variant="outline" onClick={()=>{
        const {card,source}=asCard(match,crypto.randomUUID());
        onPick(card,source);
      }}>加入备选</ActionButton>
    </article>)}
  </section>;
}
