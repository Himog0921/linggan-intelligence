import { expect, it } from 'vitest';
import { insertExtract, splitLines } from './draftFlow';
import type { Plan } from './api';
import type { LibraryItem } from './library/model';
import { printable } from './editions/graphics';
import { rankEvidence } from './evidence';
import { sceneTerms } from './library/model';

const plan: Plan = {
  plan_ref: 'draft', domain_ref: 'domain', revision: 3, updated_at: '', title: '周一早上赶作业',
  document: { paragraphs: [{ id: 'p', text: '周一😀出门' }], materials: [], layout: {} }, sources: [],
};
const item: LibraryItem = {
  id: 'q', kind: 'reader', label: '读者原话', title: '来源作品', text: '我家也漏了作业',
  candidate: {
    material: { id: 'original', source: { kind: 'reader_quote', material_ref: 'material', revision_ref: 'revision', evidence_ref: 'quote' }, usage: 'candidate' },
    source: { material_id: 'original', state: 'available', profile_ref: 'profile', title: '来源作品', context: null, text: '我家也漏了作业' },
  },
};

it('按光标在表情后插入，留存来源且交付仅包含落点前后的自写内容', () => {
  const next = insertExtract(plan, { id: 'p', start: 4, end: 4 }, item)!.plan;
  expect(next.document.paragraphs.map(p => p.text)).toEqual(['周一😀', item.text, '出门']);
  expect(next.document.paragraphs[1]!.material_id).toBe(next.document.materials[0]!.id);
  expect(printable(next).map(p => p.text)).toEqual(['周一😀', '出门']);
  expect(insertExtract(next, undefined, item)!.plan.document.materials).toHaveLength(1);
  expect(plan.document.paragraphs[0]!.text).toBe('周一😀出门');
});

it('禁止插入仅供表达和已失效的原话', () => {
  for (const patch of [{ expression_only: true }, { state: 'unavailable' as const }]) {
    expect(insertExtract(plan, undefined, { ...item, candidate: { ...item.candidate!, source: { ...item.candidate!.source!, ...patch } } })).toBeNull();
  }
});

it('粘贴空行分隔的内容不虚增段号，单独回车仍能另起一段', () => {
  const blank = {id: 'first', text: ''};
  expect(splitLines(blank, 0, 0, '场景\r\n \r\n转折\n\n建议').parts.map(p => p.text)).toEqual(['场景','转折','建议']);
  expect(splitLines(blank, 0, 0, '\n').parts).toHaveLength(2);
});

it('粘贴多行替换选区，仅保留一个原标识', () => {
  const split = splitLines(plan.document.paragraphs[0]!, 2, 4, '早上\r\n马上');
  expect(split.parts.map(p => p.text)).toEqual(['周一早上', '马上出门']);
  expect(split.parts[0]!.id).toBe('p');
  expect(split.id).not.toBe('p');
  expect(split.offset).toBe(2);
});

it('同源长短引文去重，首屏优先显示不同来源和作用的原声', () => {
  const related = [item, { ...item, text: item.text + '，到门口才发现。' },
    { ...item, title: '另一篇', text: '下班没时间陪做作业' },
    { ...item, title: '第三篇', text: '建议先对作业清单' }];
  const result = rankEvidence(related, '下一段', '周一早上孩子赶作业');
  expect(new Set(result.slice(0, 3).map(r => r.title)).size).toBe(3);
  expect(result).toHaveLength(3);
  expect(sceneTerms('周一早上赶作业，孩子周一写作业，如果已经拿到清单')).toContain('作业');
});

it('不会因为另一题提到孩子就推荐，也不把已写过的现场再列一次', () => {
  const irrelevant = { ...item, title: '别的事', text: '我孩子今天买鞋' };
  expect(rankEvidence([irrelevant, item], '下一段', '孩子说，我家也漏了作业')).toHaveLength(0);
});

it('儿童作业的自动配证区分成人工作经历、陪写做法和结果描述，保留主动相似检索', () => {
  const adult = { ...item, text: '也是工作拖到下午三点才开始做，但是通常也可以完成', title: '周一补作业' };
  const parent = { ...item, text: '我加班回家晚，让孩子先把作业列出来' };
  expect(rankEvidence([adult, parent], '下一段', '周一补作业')).toEqual([parent]);
  expect(rankEvidence([adult, parent], '做法', '周一补作业')).toEqual([parent]);
  expect(rankEvidence([adult], '做法', '工作')).toEqual([]);
  expect(rankEvidence([adult], '相似', '周一补作业')).toEqual([adult]);
});
