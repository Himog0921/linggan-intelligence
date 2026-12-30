import { topicEvidence } from './topicsApi';
import { requestJson } from '../../shared/api';
import { bool, decode, field, list, optObj, optStr, ShapeError, str, strList, type Json } from '../../shared/decode';

const root = '/api/insights/materials';
const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export const materialSearchFields = [
  { value: '', label: '综合查找' }, { value: 'quote', label: '原话' }, { value: 'action', label: '动作' },
  { value: 'scene', label: '场景' }, { value: 'topic', label: '主题' }, { value: 'work', label: '作品' },
] as const;
export type MaterialSearchField = typeof materialSearchFields[number]['value'];
export type MaterialFilters = { q: string; field: MaterialSearchField; bookmarked: boolean; counter: boolean };
export type MaterialScope = { domain: string; profile?: string };

export const materialCoverageLabels = {
  platform_total: '平台总评', collected: '已采发言', sampled: '已抽检', input_targets: '进入研究',
  reviewed: '已审发言', usable: '可用发言', recognizable_readers: '可辨读者',
  same_topic_support: '同题支持', waiting_context: '等待语境', failed: '处理失败',
} as const;
type Count = number | string | null;
type CoverageKey = keyof typeof materialCoverageLabels;
export const materialCoverageKeys = Object.keys(materialCoverageLabels) as CoverageKey[];

function requiredText(row: Json, key: string) {
  const value = str(row, key);
  if (!value.trim()) throw new ShapeError(key);
  return value;
}

function identity(row: Json, key: string) {
  const value = str(row, key);
  if (!uuid.test(value)) throw new ShapeError(key);
  return value;
}

function episode(row: Json) {
  return {
    trigger: optStr(row, 'trigger'), scene: optStr(row, 'scene'), action: optStr(row, 'action'),
    condition: optStr(row, 'condition'), outcome: optStr(row, 'outcome'), turn: optStr(row, 'turn'),
    occurredAt: optStr(row, 'occurred_at'),
  };
}
export type MaterialEpisode = ReturnType<typeof episode>;

function material(row: Json) {
  return {
    ref: identity(row, 'material_ref'), revision: identity(row, 'revision_ref'),
    profile: identity(row, 'profile_ref'), domain: identity(row, 'domain_ref'),
    kind: requiredText(row, 'material_kind'), statement: requiredText(row, 'statement'),
    relation: requiredText(row, 'relation_state'), workTitle: optStr(row, 'work_title'),
    participants: row.participants == null ? null : strList(row, 'participants'),
    ...episode(row), observedAt: optStr(row, 'observed_at'),
    bookmarked: bool(row, 'bookmarked'), counter: bool(row, 'counter'),
    quotes: list(row, 'quotes', quote => ({
      ref: identity(quote, 'evidence_ref'), text: requiredText(quote, 'quote'), context: optStr(quote, 'context'),
      ...(quote.evidence == null ? {} : { citation: topicEvidence(optObj(quote, 'evidence')!) }),
      ...episode(quote),
    })),
    uses: list(row, 'uses', use => ({
      topic: use.topic_ref == null ? null : identity(use, 'topic_ref'),
      decision: str(use, 'decision'), editorialUse: optStr(use, 'editorial_use'), limits: optStr(use, 'limits'),
      onHold: use.on_hold == null ? null : bool(use, 'on_hold'),
      evidence: use.evidence == null ? null : list(use, 'evidence', link => ({
        ref: identity(link, 'evidence_ref'), role: str(link, 'role'),
      })),
    })),
  };
}
export type ReaderMaterial = ReturnType<typeof material>;

export function supportsQuote(use: ReaderMaterial['uses'][number], ref: string) {
  if (use.onHold !== false || !use.evidence) return false;
  const links = use.evidence.filter(link => link.ref === ref);
  return links.length > 0 && links.every(link => link.role === 'support');
}

function matchesScope(item: ReaderMaterial, scope: MaterialScope) {
  return item.domain === scope.domain && (scope.profile === undefined || item.profile === scope.profile);
}

function count(row: Json, key: CoverageKey): Count {
  const value = row[key];
  if (value == null) return null;
  if (typeof value === 'number' && Number.isSafeInteger(value) && value >= 0) return value;
  if (typeof value === 'string' && /^\d+$/.test(value)) return value;
  throw new ShapeError(key);
}

export async function readMaterialPage(scope: MaterialScope, filters: MaterialFilters, cursor: string | null, signal: AbortSignal, limit = 20) {
  const params = new URLSearchParams({ domain_ref: scope.domain, limit: String(limit) });
  if (scope.profile) params.set('profile_ref', scope.profile);
  if (filters.q) {
    params.set('q', filters.q);
    if (filters.field) params.set('field', filters.field);
  }
  if (filters.bookmarked) params.set('bookmarked', 'true');
  if (filters.counter) params.set('counter', 'true');
  if (cursor) params.set('cursor', cursor);
  return decode(await requestJson(root + '?' + params, { signal }), row => {
    field(row, 'coverage');
    field(row, 'next_cursor');
    const coverage = optObj(row, 'coverage');
    const next = optStr(row, 'next_cursor');
    if (next !== null && (!next.trim() || next === cursor)) throw new ShapeError('next_cursor');
    const items = list(row, 'items', material);
    if (items.some(item => !matchesScope(item, scope))) throw new ShapeError('material scope');
    const counts = coverage ? Object.fromEntries(
      materialCoverageKeys.map(key => [key, count(coverage, key)]),
    ) as Record<CoverageKey, Count> : null;
    return { items, next, coverage: counts };
  });
}
export type MaterialCoverage = NonNullable<Awaited<ReturnType<typeof readMaterialPage>>['coverage']>;

type MaterialIdentity = MaterialScope & Pick<ReaderMaterial, 'ref' | 'revision'>;

function materialUrl(item: MaterialIdentity, bookmark = false) {
  const query = new URLSearchParams({ revision_ref: item.revision });
  return root + '/' + encodeURIComponent(item.ref) + (bookmark ? '/bookmark' : '') + '?' + query;
}

export async function readMaterial(item: MaterialIdentity, signal: AbortSignal) {
  return decode(await requestJson(materialUrl(item), { signal }), row => {
    const detail = material(row);
    if (detail.ref !== item.ref || detail.revision !== item.revision || !matchesScope(detail, item)) {
      throw new ShapeError('material identity');
    }
    return detail;
  });
}

export async function bookmarkMaterial(item: ReaderMaterial) {
  const desired = !item.bookmarked;
  return decode(await requestJson(materialUrl(item, true), { method: desired ? 'PUT' : 'DELETE' }), row => {
    if (identity(row, 'material_ref') !== item.ref || str(row, 'revision_ref') !== item.revision ||
        field(row, 'bookmarked') !== desired) throw new ShapeError('bookmark receipt');
    return desired;
  });
}
