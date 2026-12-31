import { useVectorEngine } from '../evidence/useVectorQuery';
import { useDraftAccount } from './draftAccount';
import { useRail } from './rail';
import { usageLinks } from './lastUse';
import { useState } from 'react';
import { useInfiniteQuery, useMutation, useQueries, useQuery, useQueryClient } from '@tanstack/react-query';
import { detail, page, revoked, status, type Note } from '../../insights/api';
import { queryOf } from '../../insights/model';
import { bookmarkMaterial, readMaterial, readMaterialPage } from '../../insights/materialsApi';
import { readAccountAssets, readWorkspace } from '../../workbench/memberWorkbenchApi';
import type { Plan } from '../api';
import { resolveClips } from './workClips';
import { useHistory } from './history';
import { usePocket } from './pocket';
import { experienceItems, materialItems, mergeItems, readerItems, workItems, type LibraryItem } from './model';
import { noteKey, readNotes } from '../evidence/notes';
import { fromWork } from './candidate';
import { readableParagraphs } from '../presentation';

const paging = { initialPageParam: null as string | null, gcTime: 0, retry: false };

export function issue(error: unknown) {
  if (!error) return undefined;
  if (status(error) === 401) return '登录已失效，请重新登录。';
  if (revoked(error)) return '当前权限下不可见，请核对可读范围。';
  if (status(error) === 409) return '修订已变化，请重新读取。';
  return '读取失败，请重试。';
}

function useReaders(key: string[], domain: string, enabled: boolean, bookmarked: boolean) {
  return useInfiniteQuery({
    ...paging, queryKey: [...key, 'quotes', bookmarked], enabled,
    queryFn: ({ signal, pageParam }) => readMaterialPage({ domain },
      { q: '', bookmarked, field: '', counter: false }, pageParam, signal),
    getNextPageParam: page => page.next,
  });
}

// Each explicitly requested result page stays available to existing annotations.
function useSearch(key: string[], domain: string, enabled: boolean) {
  type Request = { q: string; cursor: string | null };
  const [requests, setRequests] = useState<Request[]>([]);
  const results = useQueries({ queries: requests.map(({ q, cursor }) => ({
    queryKey: [...key, 'quotes', q, cursor], enabled, retry: false, gcTime: 0,
    queryFn: ({ signal }: { signal: AbortSignal }) => readMaterialPage({ domain },
      { q, bookmarked: false, field: '', counter: false }, cursor, signal),
  })) });
  const current = results[0];
  const query = requests[0]?.q;
  function search(q: string, cursor: string | null = null) {
    setRequests(previous => [{ q, cursor }, ...previous.filter(item => item.q !== q || item.cursor !== cursor)]);
  }
  return {
    query, search, current,
    items: results.flatMap(result => result.isSuccess ? result.data.items.flatMap(readerItems) : []),
    more: current?.data?.next && query ? () => search(query, current.data.next) : undefined,
  };
}

function useFeed(key: string[], domain: string, enabled: boolean, openedFeed: boolean, refs: string[]) {
  const client = useQueryClient();
  const [finding, setFinding] = useState(false);
  const [albumError, setAlbumError] = useState('');
  const [frame, setFrame] = useState(0);
  const [selections, setSelections] = useState<string[]>([]);
  const [clips, setClips] = useState<string[]>([]);
  const [sort, setSort] = useState('event');
  const [index, setIndex] = useState(0);
  const [visited, setVisited] = useState<Note[]>([]);
  const works = useInfiniteQuery({
    ...paging, queryKey: [...key, 'works', sort], enabled: enabled && openedFeed,
    queryFn: ({ signal, pageParam }) => page(queryOf(new URLSearchParams({ view: 'peers', featured: 'false', sort }), domain), pageParam, signal),
    getNextPageParam: page => page.next,
  });
  const eligible = (n: Note) => !n.own && n.domain === domain && !!fromWork(n, domain);
  const notes = works.isSuccess ? works.data.pages.flatMap(p => p.notes.filter(eligible)) : [];
  const current = notes[index] ?? notes[0];
  // Keep already visited versions resolvable when a paragraph has a session annotation.
  const opened = current ? [current, ...visited.filter(n => n.ref !== current.ref || n.evaluation !== current.evaluation)] : [];
  const load = (note: Note) => ({
    queryKey: [...key, 'detail', note.ref, note.evaluation], retry: false, gcTime: 0,
    queryFn: async ({ signal }: { signal: AbortSignal }) => {
      const data = await detail(note.ref, note.evaluation, signal, domain);
      if (data.ref !== note.ref || data.evaluation !== note.evaluation || data.domain !== domain ||
          data.own || !fromWork(data, domain)) throw new Error();
      const referenceOnly = fromWork(note, domain)?.material.usage === 'reference_only';
      return { note: data, lines: referenceOnly ? [] : workItems(data, domain) };
    },
  });
  const entries = useQueries({ queries: opened.map(load) });
  const [extra, addPage] = useState<{profile: string; cursor: string | null}[]>([]);
  const profiles = [...new Set(opened.map(note => note.ref))].map(profile => ({profile, cursor: null}));
  const requests = [...profiles, ...extra];
  const voices = useQueries({ queries: requests.map(({profile, cursor}) => ({
    queryKey: [...key, 'quotes', 'profile', profile, cursor], enabled, retry: false, gcTime: 0,
    queryFn: ({ signal }: { signal: AbortSignal }) => readMaterialPage({ domain, profile },
      { q: '', bookmarked: false, field: '', counter: false }, cursor, signal),
  })) });
  function move(next: number) {
    setAlbumError('');
    setFrame(0);
    setVisited(opened);
    setIndex(next);
  }
  return {
    finding, albumError,
    async findAlbum() {
      setFinding(true);
      try {
        for (let i = 1; i <= notes.length; i++) {
          const next = (index + i) % notes.length;
          const work = await client.fetchQuery(load(notes[next]!));
          if (work.note.images.length > 1) { move(next); return; }
        }
        setAlbumError('已读作品中暂无多图原作。');
      } catch (error) { setAlbumError(issue(error) || '未能读取多图原作。'); }
      finally { setFinding(false); }
    },
    works, sort, notes, index: current ? notes.indexOf(current) : 0, current, query: entries[0],
    items: entries.flatMap(q => q.isSuccess ? [...q.data.lines,
      ...resolveClips(q.data.note, q.data.lines, [...refs, ...selections])] : []), move,
    voices: voices.flatMap(q => q.isSuccess ? q.data.items.flatMap(readerItems) : []),
    sourcePage(profile?: string) {
      return voices[requests.map(row => row.profile).lastIndexOf(profile ?? '')];
    },
    readSource(profile: string, cursor: string | null) {
      if (!requests.some(row => row.profile === profile && row.cursor === cursor)) {
        addPage(old => [...old, { profile, cursor }]);
      }
    },
    voicePage: voices[0], frame, setFrame, clips,
    select(id: string) { setSelections(old => old.includes(id) ? old : [...old, id]); },
    clip(id: string, saved: boolean) {
      setClips(rows => saved ? [id, ...rows.filter(row => row !== id)] : rows.filter(row => row !== id));
    },
    async nextPage() {
      const result = await works.fetchNextPage();
      if (result.isSuccess && result.data.pages.at(-1)?.notes.some(eligible)) move(notes.length);
    },
    order(value: string) { setSort(value); move(0); },
  };
}

export function useLibrary(draft: Plan | null, active = true, owner?: string, role = 'operator',
  options?: { workId?: string; collection?: boolean; hideExperiences?: boolean; publication?: string | null; focusAsset?: string }) {
  const client = useQueryClient();
  const rail = useRail(options?.workId ? 'history' : options?.collection ? 'personal' : 'reader');
  const domain = draft?.domain_ref ?? '';
  const plan = draft?.plan_ref ?? '';
  const key = ['writing-library', owner || '', domain, role, plan];
  const enabled = !!draft && active;
  // The engine creates its worker on first request. Titles can share it
  // without activating the reader, feed or historical manuscript queries.
  const titleVectors = useVectorEngine(draft ? JSON.stringify(key) : '');
  const vectors = enabled ? titleVectors : undefined;
  const [feedOpened, openFeed] = useState(false);
  const [historyOpened, openHistory] = useState(false);
  const [readersOpened, openReaders] = useState(false);
  const { accountId, setAccount } = useDraftAccount(owner ?? '', domain, options?.collection || options?.workId ? '' : plan);
  const pocket = usePocket(owner, domain);
  const [usage] = useState(() => options?.collection && owner ? usageLinks(owner,domain) : undefined);
  const [pinned] = useState(() => owner && plan ? readNotes(noteKey(owner, plan)).map(note => note.sourceId) : []);
  const readerPins = [...new Set([...pinned, options?.focusAsset || ''].filter(id => id.startsWith('reader_quote:'))
    .map(id => id.split(':').slice(1, 3).join(':')))];
  const restored = useQueries({ queries: readerPins.map(id => ({
    queryKey: [...key, 'quotes', 'pinned', id], enabled, retry: false, gcTime: 0,
    queryFn: async ({ signal }: { signal: AbortSignal }) => {
      const [ref, revision] = id.split(':');
      if (!ref || !revision) return [];
      return readerItems(await readMaterial({ ref, revision, domain }, signal));
    },
  })) });
  const readers = useReaders(key, domain, enabled && !options?.collection && (!options?.workId || readersOpened || feedOpened), false);
  const bookmarks = useReaders(key, domain, enabled, true);
  const found = useSearch(key, domain, enabled);
  // The native account menu opens before a focus-triggered request could finish.
  const workspace = useQuery({
    queryKey: [...key, 'accounts', !!options?.collection], enabled: !!draft && !options?.hideExperiences, retry: false, gcTime: 0,
    queryFn: ({ signal }) => readWorkspace(domain, !!options?.collection, signal),
  });
  const accounts = workspace.isSuccess && !options?.hideExperiences ? workspace.data.accounts : [];
  const account = accounts.find(item => item.ref === accountId);
  const assets = useQuery({
    queryKey: [...key, 'assets', account?.ref], enabled: enabled && !!account, retry: false, gcTime: 0,
    queryFn: ({ signal }) => readAccountAssets(account!.ref, signal),
  });
  const feed = useFeed(key, domain, enabled, feedOpened, [...pocket.refs, ...pinned]);
  const history = useHistory({
    key, domain, owner, enabled, admin: role === 'admin', discover: historyOpened || (!!owner && !options?.collection),
    works: workspace.isSuccess ? workspace.data.works : [], planId: plan, workId: options?.workId,
    pins: [...pinned, ...pocket.refs].filter(id => !id.startsWith('work:') || !feed.items.some(item => item.id === id)),
    topic: draft?.title ?? '', publication: options?.publication,
  });
  const bookmark = useMutation({
    mutationFn: bookmarkMaterial,
    onSettled: () => client.invalidateQueries({ queryKey: [...key, 'quotes'] }),
  });
  const items: LibraryItem[] = !draft ? [] : mergeItems([
    ...materialItems(draft),
    ...restored.flatMap(row => row.isSuccess ? row.data : []),
    ...found.items, ...feed.voices,
    ...[readers, bookmarks].flatMap(q => q.isSuccess ? q.data.pages.flatMap(p => p.items.flatMap(readerItems)) : []),
    ...(account && assets.isSuccess ? experienceItems(account, assets.data.experiences) : []),
    ...pocket.manual, ...history.items, ...feed.items,
  ]).map(item => {
    const saved = { ...item, saved: item.saved || pocket.refs.includes(item.id), held: item.held || feed.clips.includes(item.id) };
    return usage?.has(item.id) ? { ...saved, lastUse: usage.get(item.id) } : saved;
  });
  const readerLoading = readers.isLoading || restored.some(row => row.isLoading) || !!found.current?.isLoading;
  const readerError = issue(readers.error || found.current?.error);
  const personalLoading = pocket.loading || workspace.isLoading || assets.isLoading || bookmarks.isLoading || history.loading;
  const personalError = pocket.error ? '手记和摘录读取失败，请重新读取。' : issue(workspace.error || assets.error || bookmarks.error || history.error);
  return {
    rail, vectors, titleVectors, scope: {domain,owner,role}, title: draft?.title, items, readerLoading, readerError, personalLoading, personalError, loading: readerLoading || personalLoading,
    error: readerError || personalError, accounts, account, setAccount, workspace, assets,
    bookmarks, readers, found, search: found.search,
    topic: draft && [draft.title, readableParagraphs(draft)[0]?.text].filter(Boolean).join(' '),
    draftLines: draft ? [draft.title,...readableParagraphs(draft).map(p=>p.text)] : [],
    full: !!draft && draft.document.materials.length >= 64, feed, openFeed, history, openHistory, bookmark,
    pocket, openReaders,
    replacements: history.replacements,
    save(item: LibraryItem) {
      if (item.reader) bookmark.mutate(item.reader);
      else void pocket.toggle(item.id);
    },
    async clip(item: LibraryItem) {
      if (item.reader) {
        if (!item.saved) bookmark.mutate(item.reader, { onSuccess: () => feed.clip(item.id, true) });
        else feed.clip(item.id, true);
      } else if ((item.historyKind || item.id.startsWith('work:')) && await pocket.toggle(item.id)) {
        feed.clip(item.id, !item.saved);
      }
    },
    remember: pocket.remember,
  };
}

export type Library = ReturnType<typeof useLibrary>;
