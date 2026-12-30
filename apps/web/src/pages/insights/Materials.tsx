import { ReaderUses } from './ReaderUses';
import { useContext, useId, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from 'react';
import { useInfiniteQuery, useMutation, useQuery, useQueryClient, type InfiniteData } from '@tanstack/react-query';
import { Link } from 'react-router';
import { useTeamSession } from '../../app/useTeamSession';
import { ActionButton } from '../../shared/ActionButton';
import { decode, obj, str } from '../../shared/decode';
import { FindField, type FindFieldHandle } from '../../shared/FindField';
import { InlineNotice } from '../../shared/InlineNotice';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { SelectField } from '../../shared/SelectField';
import { readTopics } from './topicsApi';
import { status } from './api';
import { label, quantity } from './model';
import { Moment } from './Notes';
import {
  bookmarkMaterial, materialCoverageKeys, materialCoverageLabels, materialSearchFields, readMaterial, readMaterialPage, supportsQuote,
  type MaterialCoverage, type MaterialEpisode, type MaterialFilters, type MaterialScope, type MaterialSearchField, type ReaderMaterial,
} from './materialsApi';
import { ConfirmTopic } from './ConfirmTopic';
import { PickWritingSource } from './WritingEntry';
import { WritingEntryContext } from './writingEntryContext';
import s from './Materials.module.css';

const emptyFilters: MaterialFilters = { q: '', field: '', bookmarked: false, counter: false };
const kinds = { quote: '原话片段', experience: '读者经历', need: '读者需求', scene: '场景线索' };
const relations = {
  separate: '单独呈现这条发言', direct: '已核对直接回复', verified: '已核对关系',
  thread_only: '同一讨论串，回复关系未确认', waiting: '直接回复语境待补', unknown: '发言关系待核',
};

type MaterialProps = MaterialScope & {
  lost: (error: Error) => void;
  openSource: (profile: string) => void;
  escapeRef?: RefObject<(() => boolean) | null>;
  collection?: boolean; preview?: boolean; more?: () => void;
};
type MaterialPage = Awaited<ReturnType<typeof readMaterialPage>>;
type Picked = { item: ReaderMaterial; trigger: HTMLButtonElement };

export function MaterialSection(props: MaterialProps) {
  const [expanded, setExpanded] = useState(false);
  const id = useId();
  return <section className={s.section} aria-labelledby={id + '-toggle'}>
    <h3><ActionButton variant="quiet" id={id + '-toggle'} className={s.toggle}
      aria-expanded={expanded} aria-controls={id} onClick={() => setExpanded(value => !value)}>
      <IntelligenceIcon name={expanded ? 'chevron' : 'next'} size={16}/>读者补充材料
    </ActionButton></h3>
    <div id={id} hidden={!expanded}>
      {expanded && <MaterialBrowser {...props}/>}
    </div>
  </section>;
}

function sessionMember(value: unknown) {
  try { return decode(value, row => {
    const session = obj(row, 'member');
    return { ref: str(session, 'ref'), canConfirm: session.role === 'admin' };
  }); }
  catch { return null; }
}

export function MaterialBrowser(props: MaterialProps) {
  const { domain, profile, lost } = props;
  const session = useTeamSession(['insights-materials', domain, profile ?? 'all']);
  const member = !session.isError && session.data ? sessionMember(session.data) : null;
  const section = useId();

  useLayoutEffect(() => {
    if (session.error && status(session.error) === 401) lost(session.error);
  }, [session.error, lost]);

  return <section className={[s.surface, profile ? '' : s.library, props.preview ? s.preview : ''].filter(Boolean).join(' ')} aria-labelledby={section}>
    {profile ? <h4 id={section}>这篇作品的读者材料</h4> : <header className={s.previewHeading}>
      <h2 id={section}>{props.preview ? '读者原话' : '读者材料'}</h2>
      {props.more && <ActionButton size="compact" variant="quiet" onClick={props.more}>查看更多原话</ActionButton>}
    </header>}
    {session.isPending ? <p role="status" className={s.muted}>正在核对材料访问权限…</p>
      : member ? <MaterialResults key={JSON.stringify([member, domain, profile])}
        {...props} member={member.ref} canConfirm={member.canConfirm} verifying={session.isFetching} verifiedAt={session.dataUpdatedAt}/>
        : <InlineNotice action={<ActionButton size="compact" onClick={() => void session.refetch()}>重试</ActionButton>}>
          暂时无法核对材料访问权限。
        </InlineNotice>}
  </section>;
}

function Coverage({ coverage }: { coverage: MaterialCoverage | null }) {
  return <details>
    <summary>读者材料处理进度</summary>
    <p className={s.muted}>按当前作品的发言统计。已审只计已核实的处理结果，收藏和搜索不会改变这些数字。</p>
    {coverage ? <dl className={s.facts}>
      {materialCoverageKeys.map(key => <div key={key}>
        <dt>{materialCoverageLabels[key]}</dt>
        <dd className={s.numeric}>{coverage[key] === null ? '待核' : quantity(String(coverage[key]), true)}</dd>
      </div>)}
    </dl> : <p className={s.muted}>当前范围的读者材料处理进度待核。</p>}
  </details>;
}

function MaterialResults({ domain, profile, lost, openSource, escapeRef, collection = false, preview = false, member, canConfirm, verifying, verifiedAt }:
  MaterialProps & { member: string; canConfirm: boolean; verifying: boolean; verifiedAt: number }) {
  const [field, setField] = useState<MaterialSearchField>('');
  const [filters, setFilters] = useState(() => ({ ...emptyFilters, bookmarked: collection }));
  const [picked, pick] = useState<Picked | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [blocked, block] = useState<string | null>(null);
  const client = useQueryClient();
  const scope = { domain, profile };
  const browserKey = ['insights', 'materials', member] as const;
  const key = [...browserKey, domain, profile, filters, preview] as const;
  const input = useRef<FindFieldHandle>(null);
  const query = useInfiniteQuery({
    queryKey: key, queryFn: ({ pageParam, signal }) => readMaterialPage(scope, filters, pageParam, signal),
    initialPageParam: null as string | null, getNextPageParam: last => last.next,
    gcTime: 0, retry: false, networkMode: 'always', refetchOnWindowFocus: false, refetchOnReconnect: false,
  });
  const { refetch } = query;
  const checkedAt = useRef(verifiedAt);
  useLayoutEffect(() => {
    if (checkedAt.current === verifiedAt) return;
    checkedAt.current = verifiedAt;
    void refetch({ cancelRefetch: false });
  }, [verifiedAt, refetch]);

  const response = query.data;
  const checking = verifying || query.isRefetching;
  const code = status(query.error);
  const invalidPage = [401, 403, 404, 409, 422].some(value => value === code);
  const canRead = !!response && !checking && (!query.isError || (query.isFetchNextPageError && !invalidPage));
  const loaded = canRead ? response.pages.flatMap(page => page.items) : [];
  const primary = preview ? loaded.filter((m,i) => loaded.findIndex(v => v.profile === m.profile) === i) : [];
  const items = preview ? [...primary, ...loaded.filter(m => !primary.includes(m))].slice(0,3) : loaded;
  const current = picked && items.find(item => item.ref === picked.item.ref && item.revision === picked.item.revision);
  const active = current && current.ref !== blocked ? current : null;
  const stale = canRead && picked && !current;
  const unavailable = code === 403 || code === 404 || code === 405 || code === 501;

  useLayoutEffect(() => {
    if (query.error && code === 401) lost(query.error);
  }, [code, lost, query.error]);

  useLayoutEffect(() => {
    if (!escapeRef || !picked || !active) return;
    escapeRef.current = () => {
      pick(null);
      if (picked.trigger.isConnected) picked.trigger.focus();
      return true;
    };
    return () => { escapeRef.current = null; };
  }, [escapeRef, picked, active]);

  useLayoutEffect(() => {
    if (picked && !active && document.activeElement === document.body) input.current?.focus();
  }, [picked, active]);

  function hideSelection() {
    pick(null);
    if (picked?.trigger.isConnected) picked.trigger.focus({ preventScroll: true });
    else input.current?.focus();
  }

  function rejectItem(error: Error, item: ReaderMaterial) {
    if (status(error) === 401) {
      lost(error);
      return;
    }
    block(item.ref);
    hideSelection();
    setNotice(status(error) === 409 ? '材料版本已更新，请从当前结果重新核对。' : '这条材料当前不可查看。');
    void refetch({ cancelRefetch: false }).then(result => { if (result.isSuccess) block(null); });
  }

  const bookmark = useMutation({
    mutationFn: bookmarkMaterial, networkMode: 'always',
  });

  function save(item: ReaderMaterial) {
    setNotice(null);
    bookmark.mutate(item, {
      onSuccess: bookmarked => {
        client.setQueryData<InfiniteData<MaterialPage, string | null>>(key, data => data && ({
          ...data, pages: data.pages.map(page => ({
            ...page, items: page.items.flatMap(entry => {
              if (entry.ref !== item.ref || entry.revision !== item.revision) return [entry];
              return filters.bookmarked && !bookmarked ? [] : [{ ...entry, bookmarked }];
            }),
          })),
        }));
        if (filters.bookmarked && !bookmarked) {
          pick(null);
          input.current?.focus();
        }
        setNotice(bookmarked ? '已收入本人材料收藏。' : '已从本人材料收藏移除。');
        void client.invalidateQueries({ queryKey: browserKey, predicate: entry => entry.queryHash !== queryHash });
      },
      onError: error => {
        if ([401, 403, 404, 409].some(value => status(error) === value)) rejectItem(error, item);
        else setNotice('收藏状态未确认，请刷新核对。');
      },
    });
  }

  const queryHash = client.getQueryCache().find({ queryKey: key, exact: true })?.queryHash;

  function apply(change: Partial<MaterialFilters>) {
    if (bookmark.isPending) return;
    pick(null);
    block(null);
    setNotice(null);
    bookmark.reset();
    setFilters(old => ({ ...old, ...change }));
  }

  function findUses(quote: string) {
    setField('quote');
    apply({ q: quote, field: 'quote', counter: false, bookmarked: false });
    input.current?.focus();
  }

  return <>
    {!preview && <>
    <FindField className={s.search} label="查找评论材料" placeholder="输入关键词"
      value={filters.q} onCommit={q => apply({ q, field })} trigger="submit" maxLength={200}
      disabled={bookmark.isPending} handle={input} submitLabel="查找" clearLabel="清除查找"
      scope={<SelectField compact label="查找范围" options={materialSearchFields} value={field}
        disabled={bookmark.isPending} onChange={setField}/>}/>
    <div className={s.actions}>
      <ActionButton size="compact" variant={filters.counter ? 'ink' : 'outline'}
        disabled={bookmark.isPending} aria-pressed={filters.counter} onClick={() => apply({ counter: !filters.counter })}>找相反情况</ActionButton>
      {!collection && <ActionButton size="compact" variant={filters.bookmarked ? 'ink' : 'outline'}
        disabled={bookmark.isPending} aria-pressed={filters.bookmarked} onClick={() => apply({ bookmarked: !filters.bookmarked })}>本人材料收藏</ActionButton>}
    </div>
    </>}
    {notice && <InlineNotice action={bookmark.isError && ![401, 403, 404, 409].some(value => status(bookmark.error) === value)
      ? <ActionButton size="compact" onClick={() => { bookmark.reset(); void refetch(); }}>刷新材料</ActionButton> : undefined}>{notice}</InlineNotice>}
    {stale && <InlineNotice>材料已变化，请从当前结果重新打开可用材料。</InlineNotice>}
    {query.isPending || checking ? <p className={s.muted} role="status">正在核对读者材料…</p> : null}
    {unavailable && <InlineNotice action={<ActionButton size="compact" onClick={() => void refetch()}>重新核对</ActionButton>}>
      当前无法查看读者材料。你可以继续阅读可访问的原作。
    </InlineNotice>}
    {query.isError && !unavailable && code !== 401 && <InlineNotice
      action={<ActionButton size="compact" onClick={() => {
        if (query.isFetchNextPageError && code !== 409 && code !== 422) void query.fetchNextPage();
        else if (code === 409 || code === 422) client.resetQueries({ queryKey: key, exact: true });
        else void refetch();
      }}>{code === 409 || code === 422 ? '刷新首屏' : '重试'}</ActionButton>}>
      {code === 409 || code === 422 ? '查找范围或当前版本已变化，请刷新首屏。' : '暂时无法读取材料，请重试。'}
    </InlineNotice>}
    {canRead && <>
      {!preview && <Coverage coverage={response.pages[0]?.coverage ?? null}/>}
      {items.length === 0 && !query.hasNextPage && <p className={s.muted} role="status">
        {filters.bookmarked ? '当前范围没有可查看的本人材料收藏。'
          : filters.counter ? '当前范围未找到可查看的相反情况。'
            : '当前范围未找到可查看的读者材料。'}
      </p>}
      {profile && !active && <ReaderUses profile={profile} items={items.filter(item => item.ref !== blocked)}/>}
      <ul className={preview ? s.previewList : s.list}>
        {items.filter(item => item.ref !== blocked).map(item => <li key={item.ref} className={item === active ? s.expanded : undefined}>
          <MaterialCard item={item} active={item === active} saving={bookmark.isPending}
            open={event => { setNotice(null); pick({ item, trigger: event }); }} close={hideSelection}
            onBookmark={() => save(item)} openSource={profile === item.profile ? undefined : openSource}>
            {item === active && <MaterialDetail key={item.ref + item.revision} member={member} canConfirm={canConfirm} item={item}
              findUses={preview ? undefined : findUses} saving={bookmark.isPending} unavailable={error => rejectItem(error, item)}/>}
          </MaterialCard>
        </li>)}
      </ul>
      {!preview && query.hasNextPage && !query.isFetchNextPageError && <ActionButton size="compact" busy={query.isFetchingNextPage}
        onClick={() => void query.fetchNextPage()}>继续加载材料</ActionButton>}
    </>}
  </>;
}

function MaterialCard({ item, active, saving, open, close, onBookmark, openSource, children }: {
  item: ReaderMaterial; active: boolean; saving: boolean; open: (element: HTMLButtonElement) => void;
  close: () => void; onBookmark: () => void; openSource?: (profile: string) => void; children: ReactNode;
}) {
  const id = useId();
  const work = item.workTitle || '作品标题待核';
  return <article className={s.card} aria-labelledby={id + '-work'}>
    <p className={s.muted}>{item.counter ? '相反情况' : label(kinds, item.kind, '评论材料')}</p>
    {!active && (item.quotes[0] ? <blockquote className={s.quote}>{item.quotes[0].text}</blockquote>
      : <p className={s.muted}>当前原话待核。</p>)}
    <h4 id={id + '-work'} className={s.source}>
      {openSource ? <button type="button" title="查看来源作品" aria-label="查看来源作品" onClick={() => openSource(item.profile)}>
        <span>{item.workTitle ? '来自作品 ↗' : '核对来源作品 ↗'}</span>{work}
      </button> : work}
    </h4>
    <div className={s.actions}>
      <ActionButton size="compact" variant={item.workTitle || active ? 'quiet' : 'outline'} aria-expanded={active} aria-controls={active ? id : undefined}
        onClick={event => active ? close() : open(event.currentTarget)}>
        {active ? '收起经历与原声' : '看完整经历与原声'}
      </ActionButton>
      {!active && item.quotes[0] && <QuotePick item={item} quote={item.quotes[0]}/>}
      {item.quotes.length > 0 && <ActionButton size="compact" variant="quiet" aria-pressed={item.bookmarked}
        title={item.bookmarked ? '取消收藏这份素材' : '收藏这份素材'}
        disabled={saving} onClick={onBookmark}>{item.bookmarked ? '取消收藏原话' : '收藏原话'}</ActionButton>}
    </div>
    <div id={id} hidden={!active}>{children}</div>
  </article>;
}

function QuotePick({ item, quote }: { item: ReaderMaterial; quote: ReaderMaterial['quotes'][number] }) {
  return <PickWritingSource item={{
    source: { kind: 'reader_quote', material_ref: item.ref, revision_ref: item.revision, evidence_ref: quote.ref },
    expressionOnly: item.counter, label: Array.from(quote.text).slice(0, 45).join(''), domain: item.domain,
    topicHints: item.uses.flatMap(use => use.topic && use.decision && supportsQuote(use, quote.ref)
      ? [{ ref: use.topic, decision: use.decision }] : []),
  }} label="加入待用" selectedLabel="已加入待用"/>;
}

function EpisodeFields({ episode }: { episode: MaterialEpisode }) {
  const facts = [
    ['场景', episode.scene], ['触发', episode.trigger], ['行动', episode.action],
    ['条件', episode.condition], ['转折', episode.turn], ['结果', episode.outcome],
  ];
  return <>
    {facts.filter(([, value]) => value).map(([name, value]) =>
      <div key={name}><dt>{name}</dt><dd>{value}</dd></div>)}
    {episode.occurredAt && <div>
      <dt>发生时间</dt><dd className={s.numeric}><Moment at={episode.occurredAt}/></dd>
    </div>}
  </>;
}

function MissingFacts({ item }: { item: ReaderMaterial }) {
  const missing = [
    ['参与者', item.participants?.length], ['场景', item.scene], ['触发', item.trigger], ['行动', item.action],
    ['条件', item.condition], ['转折', item.turn], ['结果', item.outcome], ['发生时间', item.occurredAt], ['观测时间', item.observedAt],
  ].filter(([, value]) => !value).map(([name]) => name);
  return missing.length ? <p className={s.muted}>未提供 · {missing.join('、')}</p> : null;
}

const roleLabels: Readonly<Record<string, string>> = {
  support: '支持', context: '语境补充', limit: '适用限制', counter: '反例',
};

function MaterialDetail({ item, member, unavailable, findUses, saving, canConfirm }: {
  canConfirm: boolean;
  item: ReaderMaterial; member: string; saving: boolean; unavailable: (error: Error) => void; findUses?: (quote: string) => void;
}) {
  const focus = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => { focus.current?.focus(); }, []);
  const query = useQuery({
    queryKey: ['insights', 'material-detail', member, item.domain, item.profile, item.ref, item.revision],
    queryFn: ({ signal }) => readMaterial(item, signal),
    gcTime: 0, retry: false, networkMode: 'always', refetchOnWindowFocus: false, refetchOnReconnect: false,
  });
  const code = status(query.error);
  const lost = [401, 403, 404, 409].some(value => code === value);

  useLayoutEffect(() => {
    if (query.error && lost) unavailable(query.error);
  }, [query.error, lost, unavailable]);

  const detail = query.isSuccess ? query.data : null;
  const firstQuote = detail?.quotes[0]?.text;
  const writing = useContext(WritingEntryContext);
  const related = useQuery({
    queryKey: ['insights', 'material-topics', member, item.domain, item.profile],
    queryFn: ({ signal }) => readTopics({ domain: item.domain, profile: item.profile }, false, null, signal),
    enabled: !!writing && !!detail?.uses.some(use => use.topic),
    staleTime: 60000, retry: false, refetchOnWindowFocus: false,
  });
  return <section className={s.detail}>
    <h5 tabIndex={-1} ref={focus}>完整经历与原声</h5>
    {query.isPending && <p className={s.muted} role="status">正在核对原话与经历…</p>}
    {query.isError && !lost && <InlineNotice action={<ActionButton size="compact" onClick={() => void query.refetch()}>重试详情</ActionButton>}>
      暂时无法读取这一条材料。
    </InlineNotice>}
    {detail && <>
      <section>
        <h5>原声与证据</h5>
        <p className={s.muted}>{label(relations, detail.relation, '发言关系待核')}</p>
        {detail.quotes.length === 0 && <p className={s.muted}>目前没有可回查的原话。</p>}
        {detail.quotes.length > 0 && <ol className={s.evidenceList}>
          {detail.quotes.map((quote, i) => <li key={quote.ref + i}>
            <blockquote className={s.quote}>{quote.text}</blockquote>
            <QuotePick item={detail} quote={quote}/>
            {quote.context && <p className={s.context}><strong>必要语境</strong> · {quote.context}</p>}
            {(quote.scene || quote.trigger || quote.action || quote.condition || quote.turn || quote.outcome || quote.occurredAt) &&
              <dl className={s.facts}><EpisodeFields episode={quote}/></dl>}
          </li>)}
        </ol>}
        <details>
          <summary>核对来源编号</summary>
          <dl className={s.identifiers}>
            {detail.quotes.map((quote, i) => <div key={quote.ref + i}>
              <dt>原话 {i + 1} 证据编号</dt><dd className={s.version}>{quote.ref}</dd>
            </div>)}
            <div><dt>材料版本</dt><dd className={s.version}>{detail.revision}</dd></div>
          </dl>
        </details>
      </section>
      {!detail.quotes.some(quote => quote.text === detail.statement) && <p><strong>研究整理</strong> · {detail.statement}</p>}
      <dl className={s.facts}>
        {!!detail.participants?.length && <div><dt>参与者</dt><dd>{detail.participants.join('、')}</dd></div>}
        <EpisodeFields episode={detail}/>
        {detail.observedAt && <div><dt>观测时间</dt><dd className={s.numeric}><Moment at={detail.observedAt}/></dd></div>}
      </dl>
      <MissingFacts item={detail}/>
      {detail.uses.some(use => use.topic) && <section>
        <h5>引用这条材料的选题</h5>
        {detail.uses.map((use, index) => {
          if (!use.topic || index !== detail.uses.findIndex(item => item.topic === use.topic)) return null;
          const params = new URLSearchParams({ domain_ref: detail.domain, topics: 'true', topic: use.topic });
          if (writing?.selection.active) {
            params.set('writing_plan', writing.selection.active);
            params.set('writing_domain', writing.targetDomain);
          }
          const href = '/insights/discovery?' + params;
          const known = related.data?.items.find(topic => topic.ref === use.topic);
          const state = !known ? '查看进度' : known.status === 'archived' ? '已归档' : known.onHold ? '暂缓动笔' : '可选讲法';
          return <p key={use.topic}>{writing && <strong>{state} · </strong>}{writing
            ? <Link className={s.relatedTopic} to={href} state={{ topicReturn: true }}>{use.decision} · 查看讲法与组合</Link>
            : <a className={s.relatedTopic} target="_blank" rel="noopener noreferrer" href={href}>{use.decision} · 查看讲法与组合</a>}
          </p>;
        })}
      </section>}
      {canConfirm && !detail.counter && detail.quotes.length > 0 &&
        <ConfirmTopic item={detail} unavailable={unavailable}/>}
      <section>
        <details>
          <summary>找其他用法</summary>
          {detail.uses.length === 0 ? <p className={s.muted}>当前没有可核对的用法记录。</p> : <ul className={s.evidenceList}>
            {detail.uses.map((use, i) => <li key={i}>
              {use.decision && <p><strong>对应决定</strong> · {use.decision}{use.onHold && ' · 待核'}</p>}
              {use.evidence?.map(link => {
                const index = detail.quotes.findIndex(quote => quote.ref === link.ref);
                const role = roleLabels[link.role];
                return index >= 0 && role ? <p key={link.ref + link.role}>原话 {index + 1} · {role}</p> : null;
              })}
              {use.editorialUse && <p><strong>选题的写法</strong> · {use.editorialUse}</p>}
              {use.limits && <p><strong>使用边界</strong> · {use.limits}</p>}
            </li>)}
          </ul>}
          {firstQuote && findUses && <ActionButton size="compact" variant="quiet" disabled={saving}
            onClick={() => findUses(Array.from(firstQuote).slice(0, 200).join(''))}>用这句查找材料</ActionButton>}
        </details>
      </section>
    </>}
  </section>;
}
