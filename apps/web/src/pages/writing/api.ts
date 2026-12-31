import { bool, decode, list, num, obj, optBool, optStr, ShapeError, str, type Json } from '../../shared/decode';
import { isRecord, requestJson } from '../../shared/api';
import { topicEvidence, type TopicEvidence } from '../insights/topicsApi';

export type Source = {kind:'work';profile_ref:string;evaluation_ref:string}
 | {kind:'reader_quote';material_ref:string;revision_ref:string;evidence_ref:string}
 | {kind:'selection_fragment';topic_ref:string;plan_ref:string;revision_ref:string;fragment_key:string;slot_key:string};
export type ExpressionRef = { revision_ref: string; fragment_key: string };
export type ExpressionPin = ExpressionRef & { material_id: string };
export type Slot = 'opening'|'body'|'contrast'|'visual'|'title'|'ending'|'reference';
export interface Material {id:string; source:Source; usage:'candidate'|'adopted'|'reference_only'; slot?:Slot|null; note?:string|null}
export interface Paragraph {id:string;text:string;material_id?:string|null}
export interface PlanDocument {paragraphs:Paragraph[]; materials:Material[]; layout:Record<string,{x:number;y:number}>}
export interface Summary {plan_ref:string;domain_ref:string;revision:number;title:string;updated_at:string}
export type WritingEvidence = TopicEvidence & { kind: string | null };
export interface Resolved {material_id:string;state:'available'|'unavailable';title:string|null;text:string|null;context:string|null;profile_ref:string|null;editorial_use?:string|null;limits?:string|null;expression_only?:boolean;evidence?:WritingEvidence[];newer_expression_pin?:ExpressionPin;newer_editorial_use?:string|null;current_evaluation_ref?:string|null}
export interface Plan extends Summary {document:PlanDocument;sources:Resolved[];expression_pins?:ExpressionPin[]}
export type Picked = {source:Source;label:string;domain?:string;expressionOnly?:boolean;pin?:ExpressionRef;slot?:Slot|null;topicHints?: {ref:string;decision:string}[]}
export const writingUrl=(domain:string,id?:string,material?:string)=>'/ops/creation?'+new URLSearchParams({view:'writing',domain,...(id?{plan:id}:{}),...(material?{material}:{})}).toString();
export const sourceKey=(s:Source)=>s.kind==='work'?s.kind+':'+s.profile_ref:s.kind==='reader_quote'?[s.kind,s.material_ref,s.revision_ref,s.evidence_ref].join(':'):[s.kind,s.plan_ref,s.revision_ref,s.fragment_key,s.slot_key].join(':');
export const pickKey = (source: Source, pin?: ExpressionRef, slot?: Slot | null) =>
  JSON.stringify([sourceKey(source), pin?.revision_ref ?? null, pin?.fragment_key ?? null, slot ?? null]);
export function emptyDocument():PlanDocument{return {paragraphs:[],materials:[],layout:{}}}

const endpoint = '/api/insights/writing-plans';
function id(row: Json, field: string) {
  const value = str(row,field);
  if (!/^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/i.test(value)) throw new ShapeError(field);
  return value;
}

function summary(row:Json):Summary {
  const revision = num(row,'revision');
  if (!Number.isSafeInteger(revision)||revision < 1) throw new ShapeError('revision');
  return {plan_ref:id(row,'plan_ref'),domain_ref:id(row,'domain_ref'),revision,title:str(row,'title'),updated_at:str(row,'updated_at')};
}

export function parseSource(row:Json):Source {
  const kind = str(row,'kind');
  if (kind==='work') return {kind,profile_ref:id(row,'profile_ref'),evaluation_ref:id(row,'evaluation_ref')};
  if (kind==='reader_quote') return {kind,material_ref:id(row,'material_ref'),revision_ref:id(row,'revision_ref'),evidence_ref:id(row,'evidence_ref')};
  if (kind==='selection_fragment') return {kind,topic_ref:id(row,'topic_ref'),plan_ref:id(row,'plan_ref'),revision_ref:id(row,'revision_ref'),fragment_key:str(row,'fragment_key'),slot_key:str(row,'slot_key')};
  throw new ShapeError('kind');
}

function material(row:Json):Material {
  const slot = optStr(row,'slot'), usage = str(row,'usage');
  if (usage!=='candidate' && usage!=='adopted' && usage!=='reference_only') throw new ShapeError('usage');
  if (slot!==null && slot!=='opening'&&slot!=='body'&&slot!=='contrast'&&slot!=='visual'&&slot!=='title'&&slot!=='ending'&&slot!=='reference') throw new ShapeError('slot');
  return {id:id(row,'id'),source:parseSource(obj(row,'source')),usage,slot,note:optStr(row,'note')};
}

function expressionPin(row: Json): ExpressionPin {
  return { material_id: id(row, 'material_id'), revision_ref: id(row, 'revision_ref'), fragment_key: str(row, 'fragment_key') };
}

function resolved(row:Json):Resolved {
  const state = str(row,'state');
  if (state!=='available' && state!=='unavailable') throw new ShapeError('state');
  return {material_id:id(row,'material_id'),state,title:optStr(row,'title'),text:optStr(row,'text'),context:optStr(row,'context'),
    profile_ref:optStr(row,'profile_ref'),editorial_use:optStr(row,'editorial_use'),limits:optStr(row,'limits'),expression_only:optBool(row,'expression_only')??undefined,
    newer_editorial_use: optStr(row, 'newer_editorial_use'), current_evaluation_ref: optStr(row, 'current_evaluation_ref'),
    newer_expression_pin: row.newer_expression_pin == null ? undefined : expressionPin(obj(row, 'newer_expression_pin')),
    evidence:row.evidence==null?undefined:list(row,'evidence',entry=>({...topicEvidence(entry),kind:optStr(entry,'kind')}))};
}

export function parsePlan(value:unknown,ref:string):Plan {
  return decode(value,row=>{
    const head=summary(row),doc=obj(row,'document'),layout:PlanDocument['layout']={};
    if(head.plan_ref!==ref) throw new ShapeError('plan_ref');
    const materials=list(doc,'materials',material),sources=list(row,'sources',resolved);
    const keys=new Set(materials.map(m=>m.id));
    if (sources.length!==keys.size || materials.length!==keys.size || materials.some(m=>!sources.some(s=>s.material_id===m.id))) throw new ShapeError('sources');
    const paragraphs=list(doc,'paragraphs',p=>{
      const material_id=optStr(p,'material_id');
      if(material_id!==null&&!keys.has(material_id))throw new ShapeError('material_id');
      return {id:id(p,'id'),text:str(p,'text'),material_id};
    });
    for(const [k,v] of Object.entries(obj(doc,'layout'))){
      if(!keys.has(k)||!isRecord(v))throw new ShapeError('layout');
      layout[k]={x:num(v,'x'),y:num(v,'y')};
    }
    const expression_pins = row.expression_pins == null ? undefined : list(row, 'expression_pins', expressionPin);
    if (expression_pins && (
      new Set(expression_pins.map(pin => pin.material_id)).size !== expression_pins.length ||
      expression_pins.some(pin => !materials.some(item => item.id === pin.material_id && item.source.kind === 'work'))
    )) throw new ShapeError('expression_pins');
    return {...head,document:{paragraphs,materials,layout},sources,expression_pins};
  });
}
export async function listPlans(domain:string,cursor?:string|null,signal?:AbortSignal,removed=false){
  const params = new URLSearchParams({domain_ref:domain});
  if(cursor)params.set('cursor',cursor);
  if(removed)params.set('removed','true');
  return decode(await requestJson(endpoint+'?'+params,{signal}),row=>{
    const items=list(row,'items',summary);
    if(items.some(item=>item.domain_ref!==domain))throw new ShapeError('domain_ref');
    return {items,next_cursor:optStr(row,'next_cursor')};
  });
}
export async function setPlanVisibility(domain:string, ref:string, removed:boolean) {
  const result = await requestJson(endpoint+'/'+encodeURIComponent(ref)+'/visibility',{
    method:'PUT', body:{domain_ref:domain,removed},
  });
  return decode(result,row=>{
    if (id(row,'plan_ref') !== ref || bool(row,'removed') !== removed) throw new ShapeError('visibility');
    return {ref,removed};
  });
}
export async function getPlan(ref:string,signal?:AbortSignal){
  return parsePlan(await requestJson(endpoint+'/'+encodeURIComponent(ref),{signal}),ref);
}
export async function createPlan(domain:string,title:string,document=emptyDocument(),ref:string=crypto.randomUUID(), expression_pins?:ExpressionPin[]){
  return parsePlan(await requestJson(endpoint,{method:'POST',body:{plan_ref:ref,domain_ref:domain,title,document,expression_pins}}),ref);
}
export async function savePlan(plan:Plan) {
  const {title,document,plan_ref,revision,expression_pins}=plan;
  return parsePlan(await requestJson(endpoint+'/'+encodeURIComponent(plan_ref),{method:'PUT',body:{title,document,expected_revision:revision,expression_pins}}),plan_ref);
}

export type Receipt = { work: string; plan: string; revision: number };

export function decodeReceipts(input: unknown): Receipt[] {
  return decode(input, root => list(root, 'items', item => {
    const revision = num(item, 'revision');
    if (!Number.isSafeInteger(revision) || revision < 1) throw new ShapeError('handoff');
    return { work: id(item, 'work'), plan: id(item, 'plan'), revision };
  }));
}

export async function getHandoffs(domain: string, signal?: AbortSignal) {
  const query = new URLSearchParams({ domain_ref: domain });
  return decodeReceipts(await requestJson('/api/insights/writing-handoffs?' + query, { signal }));
}
