import { excludeDraftCopies, fromDraft, rankEvidence } from '../evidence/model';
import { expect, it } from 'vitest';
import { type Plan } from '../api';
import { deliveryMemories, loadDelivery, saveDelivery, snapshot } from './delivered';
import { encodeMemory, readMemory } from '../library/memory';
import { empty, splitDeck, storeDeck } from './graphics';

const plan: Plan = {domain_ref:'d',plan_ref:'p',revision:8,title:'晚饭后收书包',updated_at:'2026-12-31T00:00:00Z',
  document:{materials:[],layout:{},paragraphs:[
    {id:'1',text:'书本都在，签名还空着。'},
    {id:'2',text:'不带走这条引用',material_id:'private'},
    {id:'3',text:'你家最容易漏哪一项？'},
  ]},sources:[]};
it('交付按账号、原稿版本及运营稿件固定图页和正文，后来改稿不改变快照',()=>{
  const r={work:'w',plan:'p',revision:8};
  storeDeck(plan,splitDeck(plan,{...empty,tags:'亲子 亲子 书包'}));
  const value=snapshot(plan,'甲');
  expect(value.tags).toBe('#亲子 #书包');
  expect(JSON.stringify(value)).not.toContain('不带走');
  expect(saveDelivery('owner','d',r,value)).toBe(true);
  storeDeck(plan,{...empty,heading:'新版'});
  expect(loadDelivery('owner','d',r)?.images[0]).toMatchObject({title:plan.title,account:'甲'});
  expect(loadDelivery('other','d',r)).toBeNull();
  expect(loadDelivery('owner','d',{...r,revision:7})).toBeNull();
  expect(loadDelivery('owner','d',{...r,work:'other'})).toBeNull();
});
it('沉淀标题与首尾，保留用途和出处，不重复保存已有文字或长段',()=>{
  const value=snapshot(plan);
  const rows=deliveryMemories(value,[]);
  expect(rows.map(x=>x.reason)).toEqual(['标题','开头','结尾']);
  expect(readMemory(encodeMemory(rows[2]!))).toMatchObject({text:'你家最容易漏哪一项？',label:'旧稿',context:'结尾',title:'我交付的 · 晚饭后收书包'});
  expect(deliveryMemories(value,rows)).toEqual([]);
  expect(deliveryMemories({...value,body:'一段'},[])).toHaveLength(2);
  expect(deliveryMemories({...value,body:'甲'.repeat(261)},[])).toHaveLength(1);
});

it('账号积累回读后的交付片段可在旧稿分组和行内旧稿检索找到',()=>{
  const row=deliveryMemories(snapshot(plan),[])[1]!;
  const item={id:'saved',kind:'personal' as const,saved:true,...readMemory(encodeMemory(row))};
  const note={...item,label:'手记'};
  expect(excludeDraftCopies([item,note],['  '+item.text])).toEqual([note]);
  expect(excludeDraftCopies([item],[item.text+'新内容'])).toEqual([item]);
  expect(fromDraft(item)).toBe(true);
  expect(fromDraft({...item,label:'手记'})).toBe(false);
  expect(rankEvidence([item],'旧稿',item.text)).toContain(item);
});
