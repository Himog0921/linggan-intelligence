import { createPlan, type Plan, type PlanDocument } from '../api';
import { readableParagraphs } from '../presentation';

export type EditorProps = {
  plan: Plan;
  save: () => Promise<boolean>;
  recheck: () => Promise<Plan | null>;
};

export const angles = {
  story: { name: '情绪共鸣', route: '故事现场 → 对照 → 邀请留言', goal: '评论互动', theme: 3 },
  contrast: { name: '反常识', route: '先举例外 → 拆开误区 → 补条件', goal: '点击表现', theme: 2 },
  list: { name: '清单图文', route: '封面 → 三个核对动作 → 互动', goal: '收藏表现', theme: 1 },
};
export type Angle = keyof typeof angles;
export type Edition = { id: string; kind: Angle | 'original' | 'copy' };
export const choices = Object.keys(angles) as Angle[];
export const label = (kind: Edition['kind']) => kind === 'original' ? '原稿' : kind === 'copy' ? '副本' : angles[kind].name + '版';

type Identity = Pick<Plan, 'domain_ref' | 'plan_ref'>;
export function key(plan: Identity, field: string) {
  return ['writing.v13', plan.domain_ref, plan.plan_ref, field].join(':');
}

export function readLocal<T>(name: string, fallback: T): T {
  try {
    const value = localStorage.getItem(name);
    return value === null ? fallback : JSON.parse(value);
  } catch { return fallback; }
}

export function editions(plan: Identity): Edition[] {
  const first = readLocal(key(plan, 'original'), plan.plan_ref);
  return readLocal(key({ ...plan, plan_ref: first }, 'editions'), [{ id: plan.plan_ref, kind: 'original' }]);
}

export function remember(plan: Identity, item: Edition) {
  const group = editions(plan);
  if (group.some(row => row.id === item.id)) return;
  const first = group[0]!.id;
  localStorage.setItem(key({ ...plan, plan_ref: first }, 'editions'), JSON.stringify([...group, item]));
  localStorage.setItem(key({ ...plan, plan_ref: item.id }, 'original'), JSON.stringify(first));
}

const prompts = {
  action: '【补一个当时的动作】', surprise: '【写下和预想不同的地方】',
  exception: '【举一个例外】', condition: '【写清误区和适用条件】',
};

export function missingPrompt(text: string) {
  return [...Object.values(prompts), '【空位】', '【待补】', '【待填】', '【】'].find(prompt => text.includes(prompt));
}

export function template(plan: Plan, kind: Angle) {
  const topic = Array.from(plan.title.trim() || '这件事').slice(0, 10).join('');
  const ending = '你会先从哪一步开始？';
  switch (kind) {
    case 'story': return {
      title: topic + '，最难的那一刻',
      lines: ['说起' + topic + '，你最先想起哪个瞬间？', prompts.action, prompts.surprise, '你也遇到过这样的时刻吗？'],
    };
    case 'contrast': return {
      title: topic + '，也有另一种情况',
      lines: ['关于' + topic + '，有一个前提值得再看一眼。', prompts.exception, prompts.condition, ending],
    };
    case 'list': return {
      title: topic + '，先看这三件事',
      lines: ['遇到' + topic + '，可以先从这三个问题开始。', '还原现场。最近一次发生在什么时候？',
        '核对条件。具体卡在哪里，谁可以帮忙？', '记录变化。下次只调整一步，观察哪处变化？', ending],
    };
  }
}

// A new angle takes the source bindings as candidates. Only a full copy
// carries the readable text and its adopted links.
export async function createEdition(plan: Plan, kind: Angle | 'copy', id: string, omitted: string[] = []) {
  const available = new Set(plan.sources.filter(row => row.state === 'available' && (kind === 'copy' || !omitted.includes(row.material_id))).map(row => row.material_id));
  const content = kind === 'copy' ? null : template(plan, kind);
  const paragraphs = content ? content.lines.map(text => ({ id: crypto.randomUUID(), text, material_id: null })) : readableParagraphs(plan);
  const adopted = new Set(paragraphs.map(row => row.material_id));
  const document: PlanDocument = {
    paragraphs,
    materials: plan.document.materials.filter(row => available.has(row.id)).map(row =>
      row.usage === 'adopted' && !adopted.has(row.id) ? { ...row, usage: 'candidate' } : row),
    layout: Object.fromEntries(Object.entries(plan.document.layout).filter(([id]) => available.has(id))),
  };
  const pins = plan.expression_pins?.filter(pin => available.has(pin.material_id));
  return createPlan(plan.domain_ref, content?.title ?? Array.from(plan.title).slice(0, 196).join('') + '（副本）', document, id, pins);
}
