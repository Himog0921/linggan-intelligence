import { authorOrUnknown } from '../../../shared/formatting';
import type { Detail } from '../../insights/api';
import type { ReaderMaterial } from '../../insights/materialsApi';
import type { Experience } from '../../workbench/assets/assetsModel';
import { sourceKey, writingUrl, type Plan, type Material } from '../api';
import type { EvidenceItem } from '../evidence/model';
import { readableParagraphs } from '../presentation';
import { fromQuote, fromWork } from './candidate';

export const LIBRARY_MIME = 'application/x-linggan-writing-item';

export type LibraryItem = EvidenceItem & {
  reader?: ReaderMaterial;
  saved?: boolean;
  date?: string | null;
  held?: boolean;
  heldMaterial?: Material;
  oldPlan?: string;
  manual?: boolean;
  lastUse?: { href: string; label: string };
};

export function readerItems(reader: ReaderMaterial): LibraryItem[] {
  return reader.quotes.flatMap<LibraryItem>(quote => {
    const citation = quote.citation;
    const counter = reader.counter || citation?.role === 'counter';
    if (!quote.text.trim()) return [];
    // A material can mix several voices. Only expose an explicitly cited counterexample,
    // and only as a read-only comparison, never as a supporting quotation.
    if (counter && (!citation || citation.role !== 'counter' || citation.ref !== quote.ref ||
        citation.profile !== reader.profile || citation.quote !== quote.text)) return [];
    const candidate = fromQuote(reader, quote);
    return [{
      id: sourceKey(candidate.material.source), kind: 'reader', label: counter ? '反例' : '读者原话', text: quote.text,
      title: reader.workTitle || '作品标题待补', context: quote.context ?? undefined,
      research: [reader.scene, reader.action, reader.trigger, reader.condition, reader.outcome, reader.statement]
        .filter(Boolean).join(' '),
      date: quote.occurredAt || reader.observedAt, candidate, reader, saved: reader.bookmarked,
      ...(counter ? {referenceOnly:true} : {}),
    }];
  });
}

export function materialItems(plan: Plan): LibraryItem[] {
  return plan.document.materials.flatMap<LibraryItem>(material => {
    const source = plan.sources.find(item => item.material_id === material.id);
    if (source?.state !== 'available' || source.expression_only || material.usage === 'reference_only') return [];
    const reader = material.source.kind === 'reader_quote';
    const text = source.text || (!reader && source.title);
    if (!text) return [];
    const pin = plan.expression_pins?.find(item => item.material_id === material.id);
    return [{
      id: reader ? sourceKey(material.source) : JSON.stringify([material.source, pin]),
      text, title: source.title || '作品标题待补', kind: reader ? 'reader' : 'work',
      label: reader ? '读者原话' : material.source.kind === 'work' ? '作品参考' : '选题素材',
      context: source.context ?? undefined, candidate: { material, source, pin }, held: true, heldMaterial: material,
    }];
  });
}

export function experienceItems(account: { ref: string; name: string }, rows: Experience[]): LibraryItem[] {
  return rows.flatMap<LibraryItem>(row =>
    row.accountRef === account.ref && row.currentPerson && row.state === 'confirmed' && row.body?.trim()
      ? [{ id: ['experience', account.ref, row.id, row.revision].join(':'), kind: 'personal', label: '本人经历',
        title: account.name + ' · ' + (row.title || row.code), text: row.body, date: row.confirmedAt,
        context: row.tags?.join(' · ') || undefined }]
      : []);
}

export function historyItems(plan: Plan): LibraryItem[] {
  return readableParagraphs(plan).flatMap<LibraryItem>(p => {
    if (!p.text.trim()) return [];
    const material = plan.document.materials.find(item => item.id === p.material_id);
    if (p.material_id && (!material || material.usage === 'reference_only')) return [];
    return [{
      id: ['plan', plan.plan_ref, plan.revision, p.id].join(':'), kind: 'personal', label: '个人写案',
      historyKind: 'plan', href: writingUrl(plan.domain_ref, plan.plan_ref),
      oldPlan: plan.plan_ref, title: plan.title || '未命名写案', text: p.text, date: plan.updated_at,
      candidate: material && { material: { id: material.id, usage: 'candidate', source: material.source },
        source: plan.sources.find(item => item.material_id === p.material_id),
        pin: plan.expression_pins?.find(item => item.material_id === p.material_id) },
    }];
  });
}

export function workItems(note: Detail, domain: string): LibraryItem[] {
  const candidate = fromWork(note, domain);
  if (!candidate || candidate.material.usage === 'reference_only') return [];
  const title = note.title || '作品标题待补';
  return [note.title, ...(note.body?.split(/\r?\n/) ?? [])].flatMap<LibraryItem>((line, index) => {
    if (!line?.trim()) return [];
    return [{
      id: ['work', note.ref, note.evaluation, index].join(':'), kind: 'work', label: index ? '对标正文' : '对标标题',
      text: line, title, context: authorOrUnknown(note.author), images: note.images, candidate, date: note.published,
    }];
  });
}

// A quote can be visible in the current plan, its collection and the reader list.
export function mergeItems(items: LibraryItem[]) {
  const unique = new Map<string, LibraryItem>();
  for (const item of items) {
    const previous = unique.get(item.id);
    unique.set(item.id, previous ? { ...previous, ...item } : item);
  }
  return [...unique.values()];
}

export function matches(item: LibraryItem, search: string) {
  const content = [item.title, item.text, item.context, item.label, item.reader?.statement, item.reader?.scene,
    item.reader?.action, item.reader?.condition, item.reader?.trigger, item.reader?.outcome]
    .filter(Boolean).join(' ').toLowerCase();
  return search.trim().toLowerCase().split(/\s+/).every(word => content.includes(word));
}

const segmenter = new Intl.Segmenter('zh', { granularity: 'word' });
const filler = new Set(['如果', '只有', '已经', '学校', '三年', '对照', '一个', '出来', '然后', '有些', '下去', '一下', '事情', '知道', '时候', '开始', '就是', '怎么', '早上', '孩子', '家长', '真的', '还是', '其实', '以前', '一直', '需要', '现在', '两个', '之后', '之前', '每天', '起来', '没有', '后来', '还有', '不是', '看看', '今天', '自己', '为什么', '什么', '这个', '这样', '我们', '他们', '可以', '如何']);

export function sceneTerms(text: string) {
  const terms = new Map<string, number>();
  for (const { segment, isWordLike } of segmenter.segment(text.slice(0, 360))) {
    if (isWordLike && segment.length >= 2 && segment.length <= 16 && !filler.has(segment)) {
      terms.set(segment, (terms.get(segment) ?? 0) + 1);
    }
  }
  return [...terms.keys()].sort((a, b) => terms.get(b)! - terms.get(a)!).slice(0, 5);
}
