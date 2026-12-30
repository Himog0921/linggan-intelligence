import { authorOrUnknown, humanMoment } from '../../shared/formatting';
import type { Summary } from './api';
import type { Publication } from './library/publications';
import type { Workspace } from '../workbench/memberWorkbenchApi';
import type { WorkSummary } from '../workbench/workbenchModel';

export const sections = { all: '全部', writing: '写作中', delivery: '待交付', published: '已发布' };
export type Section = keyof typeof sections;
export type Manuscript = WorkSummary | Workspace['works'][number];

export type CreationRow = {
  key: string;
  kind: 'writing' | 'delivery' | 'published' | 'unknown';
  title: string;
  summary: string;
  date: string | null;
  note: string;
  plan?: Summary;
  work?: Manuscript;
  publication?: Publication;
};

export function workHref(domain: string, work: Manuscript, focus: boolean) {
  const editable = !('ownership' in work && work.ownership !== 'mine') && !restricted(work);
  return '/ops/creation?' + new URLSearchParams({ domain, work: work.workId, view: 'body', ...(editable && focus ? {focus: '1'} : {}) });
}

function restricted(work: Manuscript) {
  return 'ownership' in work ? work.sourceWithdrawn : work.listSummary?.state === 'legacy_reference_unavailable';
}

function manuscriptRow(work: Manuscript): CreationRow {
  const summary = 'listSummary' in work && work.listSummary?.state === 'available' ? work.listSummary : null;
  const unknown = 'ownership' in work ? work.ownership !== 'mine' : work.publicationUnavailable || work.publishedRevisionId === undefined;
  const published = work.publishedRevisionId && !unknown;
  const changed = published && 'revisionId' in work && work.revisionId !== work.publishedRevisionId;
  return {
    key: 'work:' + work.workId, kind: unknown || restricted(work) ? 'unknown' : published && !changed ? 'published' : 'delivery',
    title: work.title.trim() || '未命名稿件', date: work.savedAt, work,
    summary: restricted(work) ? '关联来源已撤回或无法核验' :
      summary?.firstParagraphPreview || summary?.angle || summary?.outlinePreview.join(' · ') || '',
    note: 'ownership' in work ? (work.ownership === 'team' ? '团队稿件' : work.ownership === 'unknown' ? '创建人未知' : '我的稿件')
      : unknown ? '发布关联不可用' : changed ? '登记后修改过' :
        work.copiedRevisionId === work.revisionId ? '已复制' : '运营稿件',
  };
}

// Some ledger imports put the entire note in the title. Keep its full text searchable.
export function publicationTitle(publication: Publication) {
  const title = publication.title?.trim() || '';
  const line = title.split(/[\r\n]/u, 1)[0]?.trim() || '';
  if (Array.from(line).length <= 20) return line;
  if (publication.source !== 'imported' && Array.from(line).length <= 40) return line;
  const opening = line.match(/^.+?[。！？!?]/u)?.[0] || line;
  return Array.from(opening).slice(0, 20).join('').trim();
}

export function creationRows(domain: string, plans: Summary[], works: Manuscript[], publications: Publication[]) {
  const rows: CreationRow[] = plans.filter(plan => plan.domain_ref === domain).map(plan => ({
    key: 'plan:' + plan.plan_ref, kind: 'writing', title: plan.title.trim() || '未命名写案',
    summary: '', date: plan.updated_at, plan, note: '个人写案',
  }));
  const byId = new Map(works.filter(work => !('domainRef' in work) || work.domainRef === domain)
    .map(work => [work.workId, work]));
  const attached = new Set<string>();
  for (const publication of publications) {
    if (publication.deleted) continue;
    const link = publication.creation;
    // Only the ledger's explicit link identifies the manuscript. A shared title isn't evidence.
    const work = link?.domainRef === domain ? byId.get(link.workId) : undefined;
    const changed = work && 'revisionId' in work && work.revisionId !== work.publishedRevisionId;
    if (work && link && !changed && work.publishedRevisionId === link.revisionId) attached.add(work.workId);
    const title = publicationTitle(publication);
    const overflow = publication.title?.trim().slice(title.length).trim();
    rows.push({
      key: 'published:' + publication.ref, kind: 'published', title: title || '发布标题未记录',
      date: publication.businessDate, summary: publication.body || overflow || '',
      note: [publication.account?.name || '账号待核对', authorOrUnknown(publication.publisher)].join(' · '),
      publication, work,
    });
  }
  for (const work of byId.values()) {
    if (!attached.has(work.workId)) rows.push(manuscriptRow(work));
  }
  // Preserve the source order for equal timestamps and place undated items last.
  const timestamps = new Map(rows.map(row => [row, row.date ? humanMoment(row.date) : '']));
  return rows.sort((a, b) => timestamps.get(b)!.localeCompare(timestamps.get(a)!));
}

export function matches(row: CreationRow, terms: string[]) {
  const text = [row.title, row.summary, row.note, row.work?.title, row.plan?.plan_ref, row.work?.workId,
    row.publication?.title, row.publication?.ref].join(' ').toLowerCase();
  return terms.every(term => text.includes(term));
}

const lastKey = (owner: string, domain: string) => ['writing', owner, domain, 'last-editor'].join(':');
export function rememberEditor(owner: string, domain: string, key: string) {
  try { sessionStorage.setItem(lastKey(owner, domain), key); } catch { /* Sorting by date still works. */ }
}
export function lastEditor(owner: string, domain: string) {
  try { return sessionStorage.getItem(lastKey(owner, domain)); } catch { return null; }
}
