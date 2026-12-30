import { useMemo, useState } from 'react';
import { useInfiniteQuery, useQueries, useQuery } from '@tanstack/react-query';
import { detail } from '../../insights/api';
import { readDraft, type Workspace } from '../../workbench/memberWorkbenchApi';
import { listWorks, readWork } from '../../workbench/workbenchApi';
import { getPlan, listPlans } from '../api';
import { useHandoffs } from '../handoffHistory';
import { resolveClips } from './workClips';
import { compactTitle, publicationLines } from './extracts';
import { historyItems, sceneTerms, workItems, type LibraryItem } from './model';
import { creationPublicationHref, readPublication, readPublications, type Publication } from './publications';

export function publicationItems(row: Publication, domain: string): LibraryItem[] {
  if (row.deleted || (row.semanticDomainRef && row.semanticDomainRef !== domain)) return [];
  const { label, parts } = publicationLines(row.title, row.body);
  return parts.map(({ position, text, heading }) => ({
    id: ['published', row.ref, row.editVersion, position].join(':'), kind: 'work', historyKind: 'published',
    label: heading ? '已发布 · 标题' : '已发布 · 正文', text, title: label, referenceOnly: true,
    context: [row.account?.name, row.publisher, row.businessDate].filter(Boolean).join(' · '),
    href: creationPublicationHref(domain, row.ref),
    images: row.cover?.available && !row.cover.previous ? ['/ops/covers/' + encodeURIComponent(row.ref)] : undefined,
  }));
}

export async function draftItems(domain: string, ref: string, admin: boolean, signal: AbortSignal) {
  const work = admin ? await readWork(ref, signal) : await readDraft(ref, signal);
  if (work.workId !== ref || work.domainRef !== domain) return [];
  if ('revision' in work) {
    if (work.experienceResetRequired || work.sourceStatuses.some(s => s.state !== 'readable')) return [];
  } else if (work.sourceWithdrawn) return [];
  // The member endpoint redacts every restricted paragraph or raw quote before
  // returning the document. Other paragraphs remain individually readable.
  const document = 'revision' in work ? work.revision.document : work.document;
  const revision = 'revision' in work ? work.revision.id : work.revisionId;
  const href = '/ops/creation?' + new URLSearchParams({ domain, work: ref, view: 'body' });
  return document.paragraphs.flatMap<LibraryItem>(line =>
    line.text.trim() && !/\[(来源当前不可使用|受限原话)\]/.test(line.text) ? [{
      id: ['draft', ref, revision, line.id].join(':'), kind: 'work', historyKind: 'draft',
      label: '运营稿 · 当前版', text: line.text, title: document.title && !document.title.includes('[受限原话]') ? document.title : '未命名稿件',
      href, referenceOnly: true, date: 'revision' in work ? work.revision.savedAt : undefined,
    }] : []);
}

async function readSource(source: string, domain: string, admin: boolean, signal: AbortSignal, refs: string[]) {
  const [kind, ref, version] = source.split(':');
  if (!ref) return [];
  if (kind === 'plan') {
    const plan = await getPlan(ref, signal);
    return plan.domain_ref === domain && plan.plan_ref === ref ? historyItems(plan) : [];
  }
  if (kind === 'draft') return draftItems(domain, ref, admin, signal);
  if (kind === 'published') {
    const record = await readPublication(domain, ref, signal);
    return record ? publicationItems(record, domain) : [];
  }
  if (kind === 'work' && version) {
    const note = await detail(ref, version, signal, domain);
    if (note.ref === ref && note.evaluation === version && note.domain === domain && !note.own) {
      const lines = workItems(note, domain);
      return [...lines, ...resolveClips(note, lines, refs)];
    }
  }
  return [];
}

function sourceKey(id: string) {
  return id.split(':').slice(0, id.startsWith('work:') ? 3 : 2).join(':');
}

const queryDefaults = { gcTime: 0, retry: false };

type HistoryScope = {
  key: string[]; domain: string; owner?: string; admin: boolean;
  enabled: boolean; discover: boolean; works: Workspace['works'];
  planId: string; workId?: string; pins: string[]; topic: string; publication?: string | null;
};

export function useHistory({ key, domain, owner, enabled, discover, admin, works, planId, workId, pins, topic, publication }: HistoryScope) {
  const { receipts } = useHandoffs(owner, domain, enabled && discover);
  const origin = (work: string) => receipts.find(row => row.work === work)?.plan;
  const editing = planId || (workId && origin(workId));
  const [current, open] = useState('');
  const [limit, setLimit] = useState({ plan: 3, draft: 3 });
  const [visited, setVisited] = useState<string[]>([]);
  const plans = useInfiniteQuery({
    ...queryDefaults, queryKey: [...key, 'history'], enabled: enabled && discover,
    initialPageParam: null as string | null,
    queryFn: ({ pageParam, signal }) => listPlans(domain, pageParam, signal),
    getNextPageParam: page => page.next_cursor,
  });
  const operations = useQuery({
    ...queryDefaults, queryKey: [...key, 'operations'], enabled: enabled && discover && admin,
    queryFn: ({ signal }) => listWorks(domain, signal),
  });
  const publications = useInfiniteQuery({
    ...queryDefaults, queryKey: [...key, 'publications'], enabled: enabled && discover,
    initialPageParam: 1, queryFn: ({ pageParam, signal }) => readPublications(domain, pageParam, '', signal),
    getNextPageParam: page => page.page < page.totalPages ? page.page + 1 : undefined,
  });
  const original = useQuery({
    ...queryDefaults, queryKey: [...key, 'original', publication], enabled: enabled && !!publication,
    queryFn: ({ signal }) => readPublication(domain, publication!, signal),
  });
  const originalItems = original.isSuccess && original.data ? publicationItems(original.data, domain) : [];
  const published = useMemo(() => publications.isSuccess
    ? publications.data.pages.flatMap(p => p.items.flatMap(row => row.ref === publication ? [] : publicationItems(row, domain))) : [],
  [publications.data, publications.isSuccess, publication, domain]);
  const choices = plans.isSuccess ? plans.data.pages.flatMap(p => p.items
    .filter(item => item.plan_ref !== editing && item.domain_ref === domain)) : [];
  const drafts = (admin ? (operations.isSuccess ? operations.data : []).filter(item =>
    item.domainRef === domain && item.listSummary?.state !== 'legacy_reference_unavailable' &&
    item.listSummary?.hasBody !== false) : works.filter(item => !item.sourceWithdrawn))
    .filter(item => item.workId !== workId && (!editing || origin(item.workId) !== editing));
  const options = [
    ...choices.map(plan => ({ value: 'plan:' + plan.plan_ref, label: compactTitle(plan.title) || '未命名写案' })),
    ...drafts.map(work => ({ value: 'draft:' + work.workId, label: '运营稿 · ' + (compactTitle(work.title) || '未命名稿件') })),
  ];
  // Read in small batches. Never fan out across the entire domain on editor open.
  const terms = useMemo(() => sceneTerms(topic), [topic]);
  const score = (title: string) => terms.filter(term => title.includes(term)).length;
  const byTopic = (a: { title: string }, b: { title: string }) => score(b.title) - score(a.title);
  const recent = owner && discover ? [
    ...[...choices].sort(byTopic).slice(0, limit.plan).map(plan => 'plan:' + plan.plan_ref),
    ...[...drafts].sort(byTopic).slice(0, limit.draft).map(work => 'draft:' + work.workId),
  ] : [];
  const known = useMemo(() => new Set(published.map(row => row.id)), [published]);
  const saved = pins.filter(id => /^(plan|draft|published|work):/.test(id) && !known.has(id) && !originalItems.some(item => item.id === id));
  const sources = [...new Set([...visited, ...recent, ...saved.map(sourceKey)])]
    .filter(value => value !== 'plan:' + planId && value !== 'draft:' + workId);
  const entries = useQueries({ queries: sources.map(source => ({
    ...queryDefaults, enabled, queryKey: [...key, 'source', source, source.startsWith('work:') && pins.filter(id => id.startsWith(source + ':') && id.includes('.'))],
    queryFn: ({ signal }: { signal: AbortSignal }) => readSource(source, domain, admin, signal, pins),
  })) });
  const problem = entries.find(q => q.error)?.error;
  function channel(group: string) {
    const plan = group === '全部' || group === '个人写案';
    const draft = group === '全部' || group === '运营稿';
    const published = group === '全部' || group === '已发布';
    const readPlans = plan && limit.plan < choices.length;
    const readDrafts = draft && limit.draft < drafts.length;
    const nextPage = owner && (readPlans || readDrafts) ? () => setLimit(value => ({
      plan: value.plan + (readPlans ? 4 : 0), draft: value.draft + (readDrafts ? 4 : 0),
    })) : plan && plans.hasNextPage && !plans.error ? plans.fetchNextPage :
      published && publications.hasNextPage && !publications.error ? publications.fetchNextPage : undefined;
    const visible = (id: string) => group === '全部' || (plan && id.startsWith('plan:')) ||
      (draft && id.startsWith('draft:')) || (published && id.startsWith('published:'));
    const scoped = entries.filter((_, i) => visible(sources[i]!));
    const lists = [...(plan ? [plans] : []), ...(draft ? [operations] : []), ...(published ? [publications, original] : [])];
    return {
      plan, draft, published, nextPage,
      options: options.filter(option => visible(option.value)),
      fetching: scoped.some(q => q.isFetching) || lists.some(q => q.isFetching),
      loading: scoped.some(q => q.isLoading) || lists.some(q => q.isLoading),
      error: scoped.some(q => q.isError) || lists.some(q => q.isError),
      problem: scoped.some(q => q.isError),
      retry: () => scoped.forEach(q => { if (q.isError) void q.refetch(); }),
    };
  }
  return {
    replacements: entries.flatMap((q, index) => q.isSuccess && /^(plan|draft):/.test(sources[index]!) ? q.data : []),
    origin, editing, plans, channel, operations, publications, current, original, publication,
    originalAvailable: !!originalItems.length,
    items: [...originalItems, ...entries.flatMap((q, i) => q.isSuccess
      ? q.data.filter(item => recent.includes(sources[i]!) || visited.includes(sources[i]!) || pins.includes(item.id)) : []), ...published],
    loading: entries.some(q => q.isLoading) || plans.isLoading || publications.isLoading || operations.isLoading || original.isLoading,
    error: problem || plans.error || publications.error || operations.error || original.error,
    open(ref: string) {
      open(ref);
      if (ref) setVisited(previous => [ref, ...previous.filter(value => value !== ref)]);
    },
  };
}
