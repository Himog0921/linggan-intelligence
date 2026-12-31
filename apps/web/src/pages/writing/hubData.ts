import { useInfiniteQuery, useMutation, useQuery } from '@tanstack/react-query';
import { useLocation, useNavigate } from 'react-router';
import { detail } from '../insights/api';
import { readTopics, readTopic, topicCanStart, type TopicDetail } from '../insights/topicsApi';
import type { SelectionPlan } from '../insights/selectionsApi';
import { readMaterialPage } from '../insights/materialsApi';
import { getPlan, listPlans, writingUrl, type Picked, type Summary } from './api';
import { useWritingSelection } from './selection';
import { readableParagraphs, writingError } from './presentation';

export type Scope = { domain: string; memberRef: string };
export const nav = { home: '我的创作', pool: '选题池', library: '素材库', records: '交付记录' };
export type HubPage = keyof typeof nav;
export const pages = Object.keys(nav) as HubPage[];

export function useHubNavigation(domain: string) {
  const { state } = useLocation();
  const navigate = useNavigate();
  return (tab: HubPage, topic?: string) => {
    const extra = new URLSearchParams();
    if (tab !== 'home') extra.set('hub', tab);
    if (topic) extra.set('topic', topic);
    void navigate(writingUrl(domain) + (extra.size ? '&' + extra : ''), { state });
  };
}

export function useHubPlans({ domain, memberRef }: Scope, removed = false) {
  return useInfiniteQuery({
    queryKey: ['writing', memberRef, 'plans', domain, ...(removed ? ['removed'] : [])], initialPageParam: null as string | null, gcTime: 0,
    queryFn: ({ pageParam, signal }) => listPlans(domain, pageParam, signal, removed), getNextPageParam: page => page.next_cursor,
  });
}

export function useHubPreview(memberRef: string, summary: Summary) {
  const { plan_ref: id, domain_ref: domain, revision } = summary;
  const query = useQuery({
    queryKey: ['writing',memberRef,'hub-preview',domain,id,revision], gcTime: 0, retry: false,
    queryFn: ({signal}) => getPlan(id,signal),
  });
  const plan = query.data?.domain_ref === domain && query.data.revision === revision ? query.data : null;
  const text = plan ? readableParagraphs(plan).map(p => p.text).join(' ') : null;
  return { plan, text, count: text == null ? null : Array.from(text.replace(/\s/g,'')).length, pending: query.isPending };
}

export function useWriteFrom({ domain, memberRef }: Scope) {
  const { state } = useLocation();
  const navigate = useNavigate();
  const selection = useWritingSelection(memberRef, domain);
  const action = useMutation({
    mutationFn: ({ title, picks, target }: { title: string; picks: Picked[]; target?: string }) =>
      selection.take(Array.from(title).slice(0,200).join(''), target, picks),
    onSuccess: ({ plan }) => { void navigate(writingUrl(domain, plan.plan_ref), { state }); },
  });
  return {
    launch: action.mutate, busy: action.isPending,
    error: action.isError ? writingError(action.error) : null,
  };
}

export function useProfile({ domain, memberRef }: Scope, profile: string | null) {
  return useQuery({
    queryKey: ['writing', memberRef, 'hub-profile', domain, profile], enabled: !!profile,
    queryFn: ({signal}) => detail(profile!, undefined, signal, domain), gcTime: 0, retry: false, staleTime: 60000,
  });
}

export function topicQuery({ domain, memberRef }: Scope, ref: string | null) {
  return {
    queryKey: ['insights', 'topics', memberRef, domain, 'detail', ref],
    queryFn: ({ signal }: { signal: AbortSignal }) => readTopic(ref!, domain, signal),
    enabled: !!ref, retry: false, staleTime: 30000, gcTime: 0,
  };
}
export function useTopic(scope: Scope, ref: string | null) {
  return useQuery(topicQuery(scope, ref));
}

export function useHubTopics({ domain, memberRef }: Scope, saved = false) {
  const query = useInfiniteQuery({
    queryKey: ['insights', 'topics', memberRef, domain, 'hub', saved],
    initialPageParam: null as string | null, gcTime: 0, retry: false,
    queryFn: ({ signal, pageParam }) => readTopics({ domain }, saved, pageParam, signal),
    getNextPageParam: page => page.next,
  });
  const list = query.data?.pages.flatMap(p => p.items).filter(t => topicCanStart(t) && (!saved || t.bookmarked)) ?? [];
  return { list, query };
}

type Entry = { item: Picked; text: string; profile: string | null; context?: string | null };
export function angleEntries(topic: TopicDetail, plan?: SelectionPlan): Entry[] {
  const result: Entry[] = [];
  const represented = new Set<string>();
  if (plan) {
    for (const part of plan.fragments) {
      if (!part.text.trim()) continue;
      const evidence = part.evidence.find(e => e.quote);
      part.evidence.forEach(e => represented.add(e.ref));
      result.push({
        text: part.text, context: evidence?.quote, profile: evidence?.profile || plan.profile,
        item: {
          source: { kind: 'selection_fragment', topic_ref: topic.ref, plan_ref: plan.ref, revision_ref: plan.revision,
            fragment_key: part.key, slot_key: part.slot },
          label: part.label, domain: topic.domain, expressionOnly: !part.evidence.some(e => e.role === 'support'),
        },
      });
    }
  }
  for (const e of topic.evidence) {
    if (!e.materialRef || !e.materialRevision || !e.quote || represented.has(e.ref)) continue;
    represented.add(e.ref);
    result.push({
      text: e.quote, context: e.context?.parentQuote, profile: e.profile,
      item: {
        domain: topic.domain, label: { support: '亲历', limit: '边界', counter: '反例', context: '语境', expression: '表达' }[e.role],
        source: { kind: 'reader_quote', material_ref: e.materialRef, revision_ref: e.materialRevision, evidence_ref: e.ref },
        expressionOnly: e.role !== 'support',
      },
    });
  }
  return result;
}

export function useHubReaders({ domain, memberRef }: Scope, q: string, saved: boolean, enabled = true) {
  return useInfiniteQuery({
    queryKey: ['writing',memberRef,'hub-reader',domain,q,saved],
    initialPageParam: null as string | null, gcTime: 0, enabled, retry: false,
    queryFn: ({signal,pageParam}) => readMaterialPage({ domain }, { q, field: '', bookmarked: saved, counter: false },pageParam,signal,12),
    getNextPageParam: data => data.next,
  });
}
