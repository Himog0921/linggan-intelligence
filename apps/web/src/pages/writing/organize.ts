import type { Material, Plan, Resolved, Slot } from './api';
import { readableParagraphs } from './presentation';

export interface Suggestion {
  materialId: string;
  slot: Slot | null;
  title: string;
  text: string;
  reason: string;
  mode: 'reuse' | 'reference' | 'duplicate';
}

function normalized(text: string) {
  return text.toLocaleLowerCase().replace(/[^\p{L}\p{N}]+/gu, '');
}

function similarity(candidate: string, target: string) {
  const left = Array.from(normalized(candidate)), right = normalized(target);
  if (!left.length || !right) return 0;
  if (right.includes(left.join(''))) return 1;
  const pairs = new Set(left.slice(1).map((char, index) => left[index] + char));
  return pairs.size ? [...pairs].filter(pair => right.includes(pair)).length / pairs.size : 0;
}

function proposal(card: Material, source: Resolved, duplicate: string | null): Suggestion {
  const reference = card.usage === 'reference_only' || source.expression_only;
  const excerpt = reference ? source.editorial_use : source.text || source.editorial_use;
  return {
    materialId: card.id,
    slot: card.slot ?? null,
    title: duplicate ?? (reference ? '表达参考' : '备选素材'),
    text: excerpt?.trim() ?? '',
    reason: source.limits?.trim() || (duplicate ? '可作为替换项比较。' : reference ? '保留为表达参考。' : ''),
    mode: duplicate ? 'duplicate' : reference ? 'reference' : 'reuse',
  };
}

export function organize(plan: Plan): Suggestion[] {
  const paragraphs = readableParagraphs(plan);
  const body = paragraphs.map(paragraph => paragraph.text).join('\n');
  const focus = plan.title.trim() || body;
  const used = new Set(paragraphs.map(paragraph => paragraph.material_id));
  const sources = new Map(plan.sources.map(source => [source.material_id, source]));
  const placed = plan.document.materials.filter(card =>
    card.slot && sources.get(card.id)?.state === 'available' && (card.usage === 'adopted' || used.has(card.id)));
  return plan.document.materials.flatMap(card => {
    const source = sources.get(card.id);
    if (source?.state !== 'available' || card.usage === 'adopted' || used.has(card.id)) return [];
    const atPosition = placed.filter(item => item.slot === card.slot);
    const action = normalized(source.editorial_use ?? '');
    const repeatedMethod = !!action && atPosition.some(item => normalized(sources.get(item.id)?.editorial_use ?? '') === action);
    const repeatedContent = card.usage !== 'reference_only' && !source.expression_only
      && !!source.text && similarity(source.text, body) > 0.74;
    const repeated = repeatedMethod ? '这一位置已采用相同写法' : repeatedContent ? '正文已有相似内容' : null;
    const suggestion = proposal(card, source, repeated);
    const relevance = Math.max(...[source.title, source.editorial_use, source.text].map(value => similarity(focus, value ?? '')));
    return [{ suggestion, occupied: atPosition.length > 0, relevance }];
  }).sort((left, right) =>
    Number(left.suggestion.mode === 'duplicate') - Number(right.suggestion.mode === 'duplicate')
    || Number(left.occupied) - Number(right.occupied)
    || right.relevance - left.relevance
  ).map(entry => entry.suggestion);
}

export function orderedMaterials(plan: Plan, suggestions: Suggestion[]) {
  const rank = new Map(suggestions.map((suggestion, index) => [suggestion.materialId, index]));
  const sorted = plan.document.materials.filter(material => rank.has(material.id))
    .sort((left, right) => rank.get(left.id)! - rank.get(right.id)!);
  const remaining = sorted.values();
  return plan.document.materials.map(material => rank.has(material.id) ? remaining.next().value! : material);
}

export function combination(plan: Plan): { text: string; materialIds: string[] } | null {
  const sources = new Map(plan.sources.map(source => [source.material_id, source]));
  // A saved candidate is an option. Only compare sources the writer chose to use.
  const linked = new Set(readableParagraphs(plan).map(paragraph => paragraph.material_id));
  const ready = plan.document.materials.filter(material => {
    if (material.usage !== 'adopted' && !linked.has(material.id)) return false;
    const source = sources.get(material.id);
    return material.usage !== 'reference_only' && source?.state === 'available' && !!source.profile_ref && !source.expression_only && !!source.text?.trim();
  });
  if (new Set(ready.map(material => sources.get(material.id)?.profile_ref).filter(Boolean)).size < 2) return null;
  return { text: '分别写明每个来源说了什么，再比较相同点、差异和适用条件。', materialIds: ready.map(material => material.id) };
}
