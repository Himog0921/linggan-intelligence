import { expect, it } from 'vitest';
import { emptyDocument, parsePlan, type Picked, type Plan, type Resolved } from './api';
import { combination, orderedMaterials, organize } from './organize';
import { findPick, preparePicks } from './selection';

const id = (value: number) => `10000000-0000-4000-8000-${String(value).padStart(12, '0')}`;
const domain = id(1);
const work = { kind: 'work', profile_ref: id(4), evaluation_ref: id(5) } as const;
const title = { source: work, domain, label: '标题借法', pin: { revision_ref: id(6), fragment_key: 'headline' }, slot: 'title' } satisfies Picked;
const shape = { ...title, label: '结构借法', pin: { ...title.pin, fragment_key: 'structure' }, slot: 'body' } satisfies Picked;
const quote = { source: { kind: 'reader_quote', material_ref: id(7), revision_ref: id(8), evidence_ref: id(9) },
  label: '原话', domain, slot: 'opening' } satisfies Picked;
const head = { plan_ref: id(2), domain_ref: domain, revision: 1, title: '城市河岸骑行路线', updated_at: '' };

function resolved(materialId: string, text: string, profile = id(3)): Resolved {
  return { material_id: materialId, state: 'available', title: text, text, context: null, profile_ref: profile };
}

it('同篇精确片段各有一张卡，同片段同位置再次取材时定位已有项', () => {
  const first = preparePicks(domain, [quote, title, shape, title], emptyDocument());
  expect(first.added).toHaveLength(3);
  expect(first.matches[0]).not.toBe(first.matches[1]);
  expect(first.matches[1]).not.toBe(first.matches[2]);
  expect(first.matches[3]).toBe(first.matches[1]);
  expect(first.document.paragraphs).toEqual([]);
  expect(first.expression_pins).toEqual([
    { material_id: first.matches[1], ...title.pin }, { material_id: first.matches[2], ...shape.pin },
  ]);
  const reopened = parsePlan({ ...head, document: first.document, expression_pins: first.expression_pins,
    sources: first.added.map(id => resolved(id, '已核对来源')) }, head.plan_ref);
  expect(findPick(reopened, title)?.id).toBe(first.matches[1]);
  expect(findPick(reopened, shape)?.id).toBe(first.matches[2]);
  const next = preparePicks(domain, [{ ...title, slot: 'ending' }], reopened.document, reopened.expression_pins);
  expect(next.added).toHaveLength(1);
  expect(next.document.materials.at(-1)?.slot).toBe('ending');
});

it('取材保持原布局、原段落和跨域参考限制', () => {
  const first = preparePicks(domain, [quote], emptyDocument());
  const before = { ...first.document, layout: { [first.added[0]!]: { x: 99, y: 102 } },
    paragraphs: [{ id: id(10), text: '我自己写的段落' }] };
  const next = preparePicks(domain, [{ ...shape, domain: id(70) }], before);
  expect(next.document.materials.at(-1)).toMatchObject({ usage: 'reference_only', slot: 'body' });
  expect(next.document.layout).toEqual(before.layout);
  expect(next.document.paragraphs).toEqual(before.paragraphs);
});

it('按写作方向排序备选，标示重复，保持采用项和原布局', () => {
  const picked = preparePicks(domain, [title, shape, quote], emptyDocument());
  const [rider, photographer, author] = picked.added as [string, string, string];
  const plan: Plan = {
    ...head,
    document: { ...picked.document, layout: { [rider]: { x: 200, y: 70 } },
      paragraphs: [{ id: id(30), text: '原有自写正文。' }],
      materials: picked.document.materials.map(material => material.id === author ? { ...material, usage: 'adopted' } : material),
    },
    sources: [resolved(rider, '城市河岸骑行路线经过两座桥。'), resolved(photographer, '街头摄影光线'), resolved(author, '原有正文依据')],
  };
  expect(organize(plan).map(option => option.materialId)).toEqual([rider, photographer]);
  const changed = { ...plan, title: '街头摄影光线' };
  expect(orderedMaterials(changed, organize(changed)).map(material => material.id)).toEqual([photographer, rider, author]);
  const duplicate = { ...plan, document: { ...plan.document, paragraphs: [{ id: id(30), text: plan.sources[0]!.text! }] } };
  expect(organize(duplicate).at(-1)).toMatchObject({ mode: 'duplicate', materialId: rider });
  expect(changed.document).toBe(plan.document);
});

it('优先填入空缺的位置，将同一位置已采用的同方法留作替换', () => {
  const picked = preparePicks(domain, [shape, { ...shape, source: { ...work, profile_ref: id(78) } }, title], emptyDocument());
  const [original, repeat, alternative] = picked.added as [string, string, string];
  const plan: Plan = { ...head,
    document: { ...picked.document, materials: picked.document.materials.map(material =>
      material.id === original ? { ...material, usage: 'adopted' } : material) },
    sources: [
      { ...resolved(original, '原有步骤'), text: null, editorial_use: '按路况分两段' },
      { ...resolved(repeat, '城市河岸骑行路线'), text: null, editorial_use: '按路况分两段。' },
      { ...resolved(alternative, '标题写法'), text: null, editorial_use: '标题写出路段起止点' },
    ],
  };
  expect(organize(plan).map(({ materialId, mode }) => [materialId, mode])).toEqual([
    [alternative, 'reuse'], [repeat, 'duplicate'],
  ]);
});

it('只用当前篇的可见来源给编排提示，撤回后收起建议', () => {
  const picked = preparePicks(domain, [quote, shape], emptyDocument());
  const [first, second] = picked.added as [string, string];
  const plan: Plan = { ...head, document: picked.document, sources: [resolved(first, '河堤入口', id(11)), resolved(second, '山道补水点', id(12))] };
  expect(combination(plan)).toBeNull();
  plan.document.materials[0]!.usage = 'adopted';
  expect(combination(plan)).toBeNull();
  plan.document.paragraphs = [{ id: id(56), text: '山道补水点', material_id: second }];
  expect(combination(plan)).toMatchObject({ materialIds: [first, second] });
  expect(combination({ ...plan, sources: [plan.sources[0]!, { ...plan.sources[1]!, state: 'unavailable' }] })).toBeNull();
});

it('达到 64 张素材卡时保留已有条目，拒绝第 65 张和非作品的表达关联', () => {
  const items = Array.from({ length: 64 }, (_, index) => ({
    ...quote, source: { ...quote.source, evidence_ref: id(index + 200) },
  }));
  const full = preparePicks(domain, items, emptyDocument());
  expect(full.document.materials).toHaveLength(64);
  expect(preparePicks(domain, [items[0]!], full.document).document.materials).toHaveLength(64);
  expect(() => preparePicks(domain, [title], full.document)).toThrow();
  const valid = { ...head, document: full.document,
    sources: full.added.map(id => resolved(id, '已核对来源')),
  };
  expect(parsePlan(valid, head.plan_ref).document.materials).toHaveLength(64);
  expect(() => parsePlan({ ...valid, expression_pins: [{ material_id: full.added[0], ...title.pin }] },
    head.plan_ref)).toThrow('返回内容无法解析');
});
