import type { DomainEntry, DomainsRead } from './managementApi';

/** `new` selects the create form; any other value is a domainRef. */
export type DomainSelection = string | null;
/** `all`, `unassigned`, or `kind:<kindLabel>` as the read reports it. */
export type TargetFilter = string;
export interface MatrixRow { targetRef: string; name: string; kindLabel: string }

export const isPaused = (status: string) => status === 'paused';
export const roleText = { primary: '主研究', reference: '参照' } as const;
export const roleLabel = (role: string) => role === 'reference' ? roleText.reference : roleText.primary;
export const unknown = (value: number | null) => value === null ? '未知' : String(value);
export function latest(domain: DomainEntry) {
  return domain.lastReadable ? domain.lastObservation ?? '暂无接纳回执' : '未知';
}

/** Rows are the formal target list; when it is unreadable, only targets known through relations can be shown. */
export function matrixRows(read: DomainsRead): MatrixRow[] {
  if (read.targetsReadable) return read.targets;
  if (!read.relationsReadable) return [];
  const seen = new Map<string, MatrixRow>();
  for (const row of read.relations) if (!seen.has(row.targetRef)) seen.set(row.targetRef, { targetRef: row.targetRef, name: row.name, kindLabel: row.kindLabel });
  return [...seen.values()];
}
export function kindLabels(read: DomainsRead) { return [...new Set(matrixRows(read).map(row => row.kindLabel))]; }
/** Unknown unless both the target list and the relations were read: a missing read is never "no unassigned target". */
export function unassignedCount(read: DomainsRead): number | null {
  if (!read.targetsReadable || !read.relationsReadable) return null;
  const related = new Set(read.relations.map(row => row.targetRef));
  return read.targets.filter(row => !related.has(row.targetRef)).length;
}
