import { requestJson } from '../../shared/api';
import { bool, decode, field, list, num, obj, optNum, optObj, optStr, ShapeError, str, type Json } from '../../shared/decode';

export type EvidenceKind = 'comments' | 'works' | 'creators';
export type ProblemStatus = 'candidate' | 'formal';
export interface CollectionProtocol { version: number; sortMode: string | null; singleRunLimit?: number | null; triggerSource: string | null }
export interface Voice { commentRef: { contentRef: string; commentExternalId: string }; text: string | null; likes: number | null; workId: string; tombstone: boolean; collectionProtocol: CollectionProtocol | null }
export interface AuthorMention { creatorId: string; name: string | null; mentioners: number; works: number }
interface EvidenceSummary { problemStatus: ProblemStatus | null; works: number; authors: AuthorMention[] }
export interface HomeCard {
  problem: { id: string; statement: string };
  mentionersTotal: number | null;
  evidenceSummary: EvidenceSummary | null;
  flags: string[];
}
export interface Card {
  problem: HomeCard['problem'] & { redirectedFrom: string | null };
  asOf: string;
  versions: { taxonomy: number; metricDef: number };
  demand: { mentionersTotal: number | null; sampleVoices: Voice[]; userMethods: { status: string; items: { label: string; mentioners: number }[] }; importance: { status: string } };
  supply: { state: string; judgmentStatus: string | null };
  evidenceSummary: EvidenceSummary | null;
  flags: string[];
  exclusions: { reason: string; comments: number }[];
}
interface Page { nextCursor: string | null; hasMore: boolean; asOf: string }
interface CardList { items: HomeCard[]; page: Page }
export interface EvidenceReply { items: (Voice | { workId: string; basis: string } | AuthorMention)[]; page: Page; cardAsOf: string; excluded: Json }

function strings(row: Json, key: string): string[] {
  const value = field(row, key);
  if (!Array.isArray(value) || value.some(item => typeof item !== 'string')) throw new ShapeError(key);
  return value as string[];
}
function choice<T extends string>(row: Json, key: string, values: readonly T[]): T {
  const value = str(row, key);
  if (!values.some(item => item === value)) throw new ShapeError(key);
  return value as T;
}
function nullableString(row: Json, key: string) {
  field(row, key);
  return optStr(row, key);
}
function author(row: Json): AuthorMention {
  const mentioners = num(row, 'mentioners');
  const works = num(row, 'works');
  if (!Number.isInteger(mentioners) || mentioners < 1 || !Number.isInteger(works) || works < 1) throw new ShapeError('authorEvidence');
  return { creatorId: str(row, 'creatorId'), name: nullableString(row, 'name'), mentioners, works };
}
function evidenceSummary(row: Json): EvidenceSummary | null {
  const summary = optObj(row, 'evidenceSummary');
  if (!summary) return null;
  const status = nullableString(summary, 'problemStatus');
  if (status !== null && status !== 'candidate' && status !== 'formal') throw new ShapeError('problemStatus');
  const works = num(summary, 'works');
  const authors = list(summary, 'authors', author);
  if (!Number.isInteger(works) || works < 0 || new Set(authors.map(item => item.creatorId)).size !== authors.length) throw new ShapeError('evidenceSummary');
  return { problemStatus: status, works, authors };
}
function voice(row: Json): Voice {
  const ref = obj(row, 'commentRef');
  const protocol = optObj(row, 'collectionProtocol');
  const result = { commentRef: { contentRef: str(ref, 'contentRef'), commentExternalId: str(ref, 'commentExternalId') }, text: nullableString(row, 'text'), likes: optNum(row, 'likes'), workId: str(row, 'workId'), tombstone: bool(row, 'tombstone'),
    collectionProtocol: protocol ? { version: num(protocol, 'version'), sortMode: optStr(protocol, 'sortMode'), ...(Object.hasOwn(protocol, 'singleRunLimit') ? { singleRunLimit: optNum(protocol, 'singleRunLimit') } : {}), triggerSource: optStr(protocol, 'triggerSource') } : null };
  if (result.tombstone && result.text !== null) throw new ShapeError('tombstone');
  return result;
}
function homeCard(root: Json): HomeCard {
  const problem = obj(root, 'problem');
  return { problem: { id: str(problem, 'id'), statement: str(problem, 'statement') }, mentionersTotal: optNum(root, 'mentionersTotal'), evidenceSummary: evidenceSummary(root), flags: strings(root, 'flags') };
}
function card(root: Json): Card {
  const problem = obj(root, 'problem');
  const versions = obj(root, 'versions');
  const demand = obj(root, 'demand');
  const methods = obj(demand, 'userMethods');
  const supply = obj(root, 'supply');
  const methodStatus = choice(methods, 'status', ['available', 'unavailable']);
  return {
    problem: { id: str(problem, 'id'), statement: str(problem, 'statement'), redirectedFrom: nullableString(problem, 'redirectedFrom') },
    asOf: str(root, 'asOf'), versions: { taxonomy: num(versions, 'taxonomy'), metricDef: num(versions, 'metricDef') },
    demand: { mentionersTotal: optNum(demand, 'mentionersTotal'), sampleVoices: list(demand, 'sampleVoices', voice),
      userMethods: { status: methodStatus, items: methodStatus === 'available' ? list(methods, 'items', item => ({ label: str(item, 'label'), mentioners: num(item, 'mentioners') })) : [] },
      importance: { status: choice(obj(demand, 'importance'), 'status', ['not_calibrated', 'calibrated']) } },
    supply: { state: choice(supply, 'state', ['not_evaluated', 'awaiting_understanding', 'insufficient_coverage', 'covered', 'suspected_gap']), judgmentStatus: nullableString(supply, 'judgmentStatus') },
    evidenceSummary: evidenceSummary(root), flags: strings(root, 'flags'), exclusions: list(root, 'exclusions', item => ({ reason: str(item, 'reason'), comments: num(item, 'comments') })),
  };
}
function page(row: Json): Page {
  const result = { nextCursor: nullableString(row, 'nextCursor'), hasMore: bool(row, 'hasMore'), asOf: str(row, 'asOf') };
  if (result.hasMore !== (result.nextCursor !== null)) throw new ShapeError('nextCursor');
  return result;
}

export const LIST_PAGE_SIZE = 48;
export async function readCards(domain: string, cursor: string | null, signal: AbortSignal): Promise<CardList> {
  const query = new URLSearchParams({ summary: 'true', limit: String(LIST_PAGE_SIZE) });
  if (cursor) query.set('cursor', cursor);
  const value = await requestJson(`/api/local/opportunity/domains/${encodeURIComponent(domain)}/opportunities?${query}`, { signal });
  return decode(value, root => {
    if (str(root, 'domainRef') !== domain) throw new ShapeError('domainRef');
    return { items: list(root, 'items', homeCard), page: page(obj(root, 'page')) };
  });
}
export async function readCard(domain: string, problem: string, signal: AbortSignal): Promise<Card> {
  return decode(await requestJson(`/api/local/opportunity/domains/${encodeURIComponent(domain)}/problems/${encodeURIComponent(problem)}/card?summary=true`, { signal }), card);
}
export async function readEvidence(domain: string, problem: string, kind: EvidenceKind, cursor: string | null, signal: AbortSignal): Promise<EvidenceReply> {
  const requestKind = kind === 'creators' ? 'creator_mentions' : kind;
  const query = new URLSearchParams({ kind: requestKind, limit: '30' });
  if (cursor) query.set('cursor', cursor);
  return decode(await requestJson(`/api/local/opportunity/domains/${encodeURIComponent(domain)}/problems/${encodeURIComponent(problem)}/evidence?${query}`, { signal }), root => {
    if (str(root, 'kind') !== requestKind) throw new ShapeError('kind');
    return { items: list(root, 'items', item => kind === 'comments' ? voice(item) : kind === 'works' ? { workId: str(item, 'workId'), basis: str(item, 'basis') } : author(item)), page: page(obj(root, 'page')), cardAsOf: str(root, 'cardAsOf'), excluded: obj(root, 'excluded') };
  });
}
