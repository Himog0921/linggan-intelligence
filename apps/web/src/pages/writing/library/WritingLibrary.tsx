import { useVectorQuery } from '../evidence/useVectorQuery';
import { Link } from 'react-router';
import { displayLimits } from '../presentation';
import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState, type KeyboardEvent } from 'react';
import { ActionButton } from '../../../shared/ActionButton';
import { InlineNotice } from '../../../shared/InlineNotice';
import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import { SelectField } from '../../../shared/SelectField';
import { Frame, Moment } from '../../insights/Notes';
import { fromDraft, matchesPurpose, rankEvidence } from '../evidence/model';
import { Highlights } from './Highlights';
import { Handle } from './WorkStory';
import { Feed, type Actions } from './Feed';
import { compactTitle, previewText, searchItems } from './extracts';
import { sceneTerms, type LibraryItem } from './model';
import { issue, type Library } from './useLibrary';
import { StudioIcon } from '../StudioIcon';
import { rankComments, usePrimarySuggestion, type RailContext } from './rail';
import { Comment, Controls, Trace } from './Comments';
import { ArchiveCard } from './ArchiveCard';
import { MemoryForm } from './MemoryForm';
import railStyles from './Rail.module.css';
import styles from './Library.module.css';

const tabs = { feed: '对标', reader: '评论库', held: '本篇', personal: '积累', history: '旧稿', search: '速搜' };
type Tab = keyof typeof tabs;
const filters = ['全部', '现场', '反例', '边界', '追问', '做法', '数字'] as const;

function Progress({ query, label }: { label: string; query: {
  isLoading: boolean; error: unknown; refetch: () => unknown;
  hasNextPage?: boolean; fetchNextPage?: () => unknown; isFetchingNextPage?: boolean;
} }) {
  if (query.isLoading) return <p role="status">正在读取{label}…</p>;
  if (query.error) return <p role="status">{label} · {issue(query.error)}
    <button type="button" onClick={() => void query.refetch()}>重新读取{label}</button></p>;
  return query.hasNextPage && <button className={styles.more} type="button" disabled={query.isFetchingNextPage}
    onClick={() => void query.fetchNextPage?.()}>继续读取{label}</button>;
}

function HistoryScan({ channel, group }: { channel: ReturnType<Library['history']['channel']>; group: string }) {
  const [running, setRunning] = useState(false);
  const { nextPage, fetching } = channel;
  useEffect(() => {
    if (running && !fetching && nextPage) void nextPage();
  }, [running, fetching, nextPage]);
  if (!nextPage && !(running && fetching)) return null;
  return <button className={styles.more} type="button" disabled={!nextPage && !running} onClick={() => setRunning(!running)}>
    {running ? '正在分批读取 · 暂停' : group === '全部' ? '检索全部历史正文' : '检索全部' + group + '正文'}
  </button>;
}

function Personal({ library, reset }: { library: Library; reset: () => void }) {
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState('');
  return <>
    <div className={styles.between}>
      {library.accounts.length > 0 && <SelectField compact label="查看账号经历" value={library.account?.ref ?? ''}
        options={[{ value: '', label: '选择账号看经历' }, ...library.accounts.map(a => ({ value: a.ref, label: a.name }))]}
        onChange={library.setAccount} />}
      <button type="button" aria-expanded={editing} onClick={() => setEditing(!editing)}>{editing ? '收起手记' : '记一条'}</button>
    </div>
    {editing && <div className={styles.editor}>
      <textarea rows={3} aria-label="新手记" placeholder="记下一个场景、句式或写作想法…" value={text}
        onChange={event => setText(event.target.value)} />
      <button type="button" disabled={!text.trim() || library.pocket.disabled} onClick={async () => {
        if (!await library.remember(text)) return;
        reset();
        setText('');
        setEditing(false);
      }}>保存手记</button>
    </div>}

    <Progress query={library.workspace} label="账号" />
    {library.account && <Progress query={library.assets} label="本人经历" />}
    {library.account && library.assets.isSuccess && !library.items.some(item => item.label === '本人经历') &&
      <p>此账号暂无本人已确认的经历。</p>}
  </>;
}

type Standalone = 'collection' | 'picker';

function canInsert(item: LibraryItem, standalone?: Standalone) {
  if (item.referenceOnly || standalone === 'collection') return false;
  return !standalone || item.manual || (item.historyKind === 'plan' && !item.candidate);
}

function ItemCard({ item, selected, library, onInsert, onAttach, onPick, standalone, search, destination, words, purpose, edit }: Actions & {
  edit?: (item: LibraryItem) => void;
  item: LibraryItem; selected: boolean; standalone?: Standalone; search: string; destination?: string; words?: string[]; purpose: typeof filters[number];
}) {
  const { source } = item.candidate ?? {};
  const canSave = item.reader || item.manual || item.historyKind || item.id.startsWith('work:');
  const insertable = canInsert(item, standalone);
  const [expanded, expand] = useState(false);
  const preview = previewText(item.text, search);
  const visible = expanded ? item.text.trim() : preview;
  const quote = item.reader;
  const study = quote && [quote.scene, quote.statement].filter((part, i, values) =>
    part && part !== item.text && values.indexOf(part) === i).join(' · ');
  const picture = item.images?.[0];
  const collapsed = preview !== item.text.trim();
  const title = compactTitle(item.title);
  return <article className={styles.card} data-selected={selected} data-quote={!!quote}>
    <div className={styles.between}>
      <strong>{item.label}{item.held && ' · 本篇'}{study && words && ' · 有研究'}</strong>
      {item.date !== undefined && <Moment at={item.date} />}
    </div>
    <div className={styles.line}>
      {insertable && !standalone && <Handle item={item} insert={() => onInsert(item)} />}
      {picture && <Frame key={picture} url={picture} alt={item.label === '对标图片' ? '摘录图片' : '作品预览'} />}
      <span>{words ? <Highlights text={visible} marks={purpose === '追问' ? ['追问'] : purpose === '数字' ? ['时间数字'] : []} words={words} /> : visible}</span>
      {collapsed && <button type="button" aria-expanded={expanded} onClick={() => expand(!expanded)}>
        {expanded ? '收起' : '展开片段'}
      </button>}
    </div>
    {words && study && <div className={styles.study}><strong>研究</strong> {study}</div>}
    {words && source?.editorial_use && <small>写作用途 · {source.editorial_use}</small>}
    {item.manual && item.context && <small>{item.context}</small>}
    {item.manual && item.title !== '我的手记' && <small>出处 · {item.title}</small>}
    {!item.manual && <details>
      <summary title={title}>出处 · {title}</summary>
      {title !== item.title && <p>{item.title}</p>}
      {item.context && <p>{item.context}</p>}
      {item.reader && !words && <p>材料记录 · {item.reader.statement}</p>}
      {!words && source?.editorial_use && <p>写作用途 · {source.editorial_use}</p>}
      {source?.limits && <p>适用限制 · {displayLimits(source.limits)}</p>}
      {item.candidate?.material.source.kind === 'reader_quote' &&
        <small>证据编号 · {item.candidate.material.source.evidence_ref}</small>}
      {item.href && <a href={item.href} target="_blank" rel="noreferrer">查看原始记录 ↗</a>}
    </details>}
    {standalone === 'collection' && item.lastUse &&
      <Link className={styles.lastUse} to={item.lastUse.href}>上次用于 · {compactTitle(item.lastUse.label)}</Link>}
    <div className={styles.actions}>
      {destination && item.saved && <a className={styles.use} href={destination + '&collect=' + encodeURIComponent(item.id)}>用于写作 <IntelligenceIcon name="forward" /></a>}
      {onPick && item.candidate && !item.held && <button type="button" disabled={library.full}
        onClick={() => onPick(item.candidate!)}>{library.full ? '画布素材已满' : '加入画布'}</button>}
      {item.manual && edit && <button type="button" onClick={() => edit(item)}>编辑积累</button>}
      {canSave && <button type="button" disabled={item.reader ? library.bookmark.isPending : library.pocket.disabled}
        onClick={() => library.save(item)}>{item.saved ? item.reader ? '移除收藏' : '移除' : item.reader ? '收藏原话材料' : '加入积累'}</button>}
      {!standalone && <button type="button" onClick={() => onAttach(item)}>挂到本段</button>}
      {insertable && <button type="button" onClick={() => onInsert(item)}>插入</button>}
    </div>
  </article>;
}

export function WritingLibrary({ initialMode = 'reader', contextText, contextStage, onResearch, onCommand, onCanvas, onMethods, onDropHeld, adopted, onClose, standalone, onImmerse, focusAsset, destination, ...props }: Actions & RailContext & {
  standalone?: Standalone; initialMode?: 'reader' | 'search' | 'feed' | 'history' | 'collection'; onClose: () => void;
  onImmerse?: () => void; focusAsset?: string; destination?: string;
}) {
  const { library, onInsert, onAttach } = props;
  const { history, openHistory, openFeed, openReaders } = library;
  const { rail } = library;
  const [entry] = useState<Tab>(standalone === 'collection' || initialMode === 'collection' ? 'personal' :
    standalone === 'picker' ? 'history' : initialMode === 'reader' ? rail.tab : initialMode);
  const { search, setSearch, group, setGroup, limit, setLimit, offset, rememberOffset } = rail;
  const startTab = useEffectEvent(() => rail.navigate(entry));
  useLayoutEffect(() => { if (initialMode !== 'reader' || standalone) startTab(); }, [initialMode, standalone]);
  const tab = rail.tab;
  const [trace, inspect] = useState<string>();
  const [advanced, more] = useState(false);
  const [form, setForm] = useState<LibraryItem | 'new'>();
  const isReader = !standalone && tab === 'reader';
  const automatic = rail.lock?.stage || contextStage || '正文';
  const stage = rail.stage || automatic;
  const target = rail.lock?.text || (stage === '标题' ? library.title : contextText) || library.topic || '';
  const direct = library.items.filter(item => item.kind === 'reader' && item.held);
  function setTab(next: Tab) {
    setFilter('全部'); setFocus(undefined); setIndex(0);
    rail.navigate(next);
  }
  const [pick, setIndex] = useState(0);
  const [focus, setFocus] = useState(initialMode === 'collection' ? focusAsset : undefined);
  function setPick(index: number) { setFocus(undefined); setIndex(index); }
  const [filter, setFilter] = useState<typeof filters[number]>('全部');
  const list = useRef<HTMLDivElement>(null);
  const terms = sceneTerms(isReader ? target : [library.topic, contextText].filter(Boolean).join(' '));

  const channel = history.channel(group);
  const readerSearch = tab === 'search' || tab === 'reader';
  const archive = !standalone && !!onCommand && tab === 'personal';
  const showSearch = (!isReader && readerSearch) || (tab === 'personal' && (!archive || advanced)) || tab === 'history';
  const groups = tab === 'personal' ? (standalone ? ['全部', '手记', '对标', '旧稿', '已发布', '读者原话'] :
    ['全部', '原话', '句式', '结构', '摘录', '图片', '原作', '旧稿', '手记', '已发布']) :
    ['全部', '运营稿', '个人写案', '已发布', ...(standalone ? ['积累'] : [])];
  useEffect(() => {
    if (tab === 'feed' || (tab === 'reader' && onCommand)) openFeed(true);
    if (tab === 'history') openHistory(true);
    if (tab === 'reader') openReaders(true);
  }, [openFeed, openHistory, openReaders, tab, onCommand]);
  useEffect(() => {
    if (showSearch && search.trim()) list.current?.querySelector('[data-selected=true]')?.scrollIntoView?.({ block: 'nearest' });
  }, [pick, showSearch, search]);
  useLayoutEffect(() => {
    if (list.current) list.current.scrollTop = offset.current;
  }, [tab, offset, rail.lens]);
  let rows = library.items.filter(item => {
    switch (tab) {
      case 'reader': return item.kind === 'reader';
      case 'personal': return item.saved || (item.kind === 'personal' && !item.oldPlan);
      case 'history': return history.current ? item.id.startsWith(history.current + ':') : !!item.historyKind || (standalone && item.saved);
      case 'held': return item.held;
      case 'search': return true;
      default: return false;
    }
  });
  if (tab === 'search' || (tab === 'history' && group === '全部' && !history.current)) {
    const seen = new Set<string>();
    rows = rows.filter(row => {
      if (!row.historyKind || row.historyKind === 'published') return true;
      const ref = row.id.split(':')[1]!;
      const source = row.historyKind === 'draft' ? history.origin(ref) : ref;
      if (!source) return true;
      const key = source + ':' + row.text.trim();
      if (source === history.editing || seen.has(key)) return false;
      seen.add(key);
      return true;
    });
  }
  const reference = (tab === 'personal' || tab === 'history' || tab === 'search')
    ? [library.topic,contextText].filter(Boolean).join(' ') : '';
  const semantic = useVectorQuery(library,isReader ? (rail.lock ? target : [library.title,target].filter(Boolean).join('。')) :
    (showSearch && search.trim()) || reference || (tab === 'reader' ? contextText || '' : ''));
  if (showSearch && search.trim()) {
    const literal = searchItems(rows, search);
    const close = semantic.scores ? rankEvidence(rows, '相似', '', search.trim(), semantic.scores)
      .filter(item=>(semantic.scores!.get(item.id) ?? -1) >= .48) as LibraryItem[] : [];
    rows = [...new Set([...literal,...close])];
  }
  if (tab === 'personal' && filter !== '全部') rows = rows.filter(item => matchesPurpose(item.text, filter));
  if (isReader) {
    rows = rankComments(rows, target, stage, rail.lens, rail, direct, semantic.scores);
  } else if (tab === 'reader') {
    if (filter !== '全部') rows = rankEvidence(rows, filter, '');
    if (!search.trim() && contextText) rows = [...new Set([...rankEvidence(rows, '相似', contextText, '', semantic.scores), ...rows])];
  }
  if (tab === 'personal' || tab === 'history') {
    rows = rows.filter(item => {
      switch (group) {
        case '手记': return item.manual && (standalone ? !fromDraft(item) : item.label === '手记');
        case '原话': return !!item.reader || item.label === '原话';
        case '句式': case '结构': return item.label === group;
        case '摘录': return item.label === '摘录' || ['对标正文','对标摘录'].includes(item.label);
        case '图片': return item.label === '对标图片';
        case '原作': return item.label === '对标标题';
        case '对标': return item.id.startsWith('work:');
        case '旧稿': return fromDraft(item);
        case '个人写案': return item.historyKind === 'plan';
        case '运营稿': return item.historyKind === 'draft';
        case '已发布': return item.historyKind === 'published';
        case '读者原话': return !!item.reader;
        case '积累': return item.saved;
        default: return true;
      }
    });
  }
  const relevant = (tab !== 'history' || !history.current) && reference;
  if (relevant && !search.trim()) {
    const ranked = rankEvidence(rows, '相似', relevant, '', semantic.scores);
    const first = new Map<string, LibraryItem>();
    for (const item of ranked) {
      const source = item.historyKind ?? item.kind;
      if (!first.has(source)) first.set(source, item);
    }
    rows = [...new Set([...first.values(), ...ranked, ...rows])];
  }
  if (tab === 'history' && history.publication && !history.current && !search.trim()) {
    const prefix = 'published:' + history.publication + ':';
    rows = [...rows.filter(row => row.id.startsWith(prefix)), ...rows.filter(row => !row.id.startsWith(prefix))];
  }
  if (focus && tab === 'personal') rows = [...rows.filter(row => row.id === focus), ...rows.filter(row => row.id !== focus)];
  const index = pick < rows.length ? pick : 0;
  usePrimarySuggestion(rail, !standalone && tab!=='feed' ? rows[index] : undefined);
  function keyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.nativeEvent.isComposing) return;
    if (!rows.length || standalone === 'collection') return;
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      setPick((index + (event.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      const row = rows[index]!;
      if ((event.shiftKey || standalone) && canInsert(row, standalone)) onInsert(row);
      else if (!standalone) onAttach(row);
    }
  }
  const remote = library.found.query === search.trim() ? library.found.current : undefined;
  const loading = readerSearch ? library.readers.isLoading || remote?.isLoading :
    tab === 'personal' ? library.personalLoading : tab === 'history' && channel.loading;
  const error = readerSearch ? library.readers.error || remote?.error : tab === 'personal' ? library.personalError :
    tab === 'history' && channel.error;
  const traced = library.items.find(item => item.id === trace);
  const fromFeed = trace === 'feed';
  const profile = fromFeed ? library.feed.current?.ref : traced?.reader?.profile;
  const siblings = library.items.filter(item => (profile && item.reader?.profile === profile) || item === traced);
  return <div className={standalone ? styles.panel : styles.panel + ' ' + railStyles.rail} data-standalone={standalone} onKeyDown={event => {
    if (!standalone && event.key === 'Escape' && !event.nativeEvent.isComposing && !event.defaultPrevented &&
        !(event.target instanceof HTMLElement && event.target.closest('dialog,[role="listbox"]'))) {
      event.preventDefault();
      onClose();
    }
  }}>
    {form && <MemoryForm library={library} item={form === 'new' ? undefined : form}
      close={changed => { setForm(undefined); if (changed) setTab('personal'); }} />}
    {(fromFeed || traced) && <Trace {...props} item={traced} siblings={siblings} trace={inspect} stage={stage} close={() => inspect(undefined)} />}
    {standalone !== 'collection' && <nav aria-label="参考内容" className={styles.tabs}>
      {(Object.keys(tabs) as Tab[]).filter(mode => standalone ? ['feed', 'reader', 'history'].includes(mode) : mode !== 'search' &&
        (!onCommand || mode !== 'history' || tab === 'history')).map(mode =>
        <button type="button" key={mode} aria-label={tabs[mode]} aria-pressed={tab === mode}
          onClick={() => setTab(mode)}>
          {tabs[mode]}
          {mode === 'held' && library.items.some(row => row.held) && <small>{library.items.filter(row => row.held).length}</small>}
          {mode === 'personal' && library.items.some(row => row.saved) && !library.personalLoading && !library.personalError && <small>{library.items.filter(row => row.saved).length}</small>}
        </button>)}
      {!standalone && <div className={railStyles.tools}>
        <button type="button" title="全局速搜 ⌘K" aria-label="全局速搜 ⌘K" onClick={onCommand ?? (() => setTab('search'))}><StudioIcon name="search"/></button>
        <button type="button" title="记一条语料或句式" aria-label="记一条语料或句式" onClick={() => setForm('new')}><StudioIcon name="plus"/></button>
        <button type="button" title="专注写作" aria-label="关闭参考" onClick={onClose}><StudioIcon name="expand"/></button>
      </div>}
    </nav>}
    {standalone && library.pocket.importFailed && !library.pocket.error && <InlineNotice tone="warning"
      action={<ActionButton size="compact" disabled={library.pocket.disabled} onClick={library.pocket.retry}>重试导入</ActionButton>}>
      旧积累导入未完成，原内容仍保留在本机。
    </InlineNotice>}
    {library.pocket.error ? <InlineNotice tone="error"
      action={<ActionButton size="compact" onClick={library.pocket.retry}>重新读取积累</ActionButton>}>
      手记和摘录读取失败。
    </InlineNotice> : library.pocket.failed ? <InlineNotice tone="error">积累变更未确认，请重试刚才的操作。</InlineNotice> :
      library.pocket.loading && tab === 'personal' && <InlineNotice>正在读取手记和摘录…</InlineNotice>}
    {tab === 'feed' ? <Feed library={library} {...(standalone ? {} : props)}
      contextText={target} contextStage={automatic} trace={inspect} onResearch={onResearch}
      onVoices={standalone ? undefined : () => inspect('feed')} onImmerse={onImmerse} /> : <>
      {showSearch && <div className={styles.search}>
        <div className={styles.row}>
          <input key={tab} type="search" autoFocus={tab === 'search' || standalone === 'picker'} aria-label="搜索材料"
            placeholder={tab === 'personal' ? '搜索手记、摘录或原话…' : tab === 'history' ? '搜索已读标题、正文或账号…' :
              tab === 'search' ? '搜已读原话、积累和对标…' : '搜索读者原话和场景…'} value={search}
            onChange={event => { setSearch(event.target.value); setPick(0); }} onKeyDown={keyDown} />
          {tab === 'personal' && <SelectField label="按写作用途筛选" compact value={filter}
            options={filters.map(value => ({value,label:value === '全部' ? '全部用途' : value}))}
            onChange={value => { setFilter(value); setPick(0); setLimit(12); }} />}
          {readerSearch && <button type="button" disabled={!search.trim() || library.found.current?.isFetching}
            onClick={() => library.search(search.trim())}>查全库原话</button>}
        </div>
        {readerSearch && !!terms.length && <div className={styles.filters}><small>按场景查原话</small>
          {terms.map(term => <button type="button" key={term} aria-pressed={term === search}
            onClick={() => { setPick(0); setSearch(term); library.search(term); }}>{term}</button>)}
        </div>}
        {readerSearch && remote && <Progress query={remote} label="全库原话" />}
        {tab === 'reader' && contextText?.trim() && <div className={styles.context}><strong>跟随光标</strong><span>{contextText}</span></div>}
        {tab === 'reader' && <div className={styles.filters}>
          {filters.map(value => <button type="button" key={value} aria-pressed={filter === value}
            onClick={() => { setFilter(value); setPick(0); }}>{value}</button>)}
        </div>}
        {!readerSearch && !archive && <div className={styles.filters}>
          {groups.map(value => <button key={value} type="button" aria-label={tab === 'personal' && (value === '对标' || value === '旧稿') ? '已存' + value : undefined} aria-pressed={group === value}
            onClick={() => { setGroup(value); setPick(0); setLimit(12); history.open(''); }}>{value}</button>)}
        </div>}
        {tab === 'search' && <small>↑ ↓ 选择 · 回车挂证 · ⇧ 回车插入可用片段</small>}
        {standalone === 'picker' && <small>自己的手记和自写段落可以插入。其他内容仅供参考。</small>}
      </div>}
      <div key={tab} className={styles.scroll} ref={list} onScroll={e => rememberOffset(e.currentTarget.scrollTop)}>
        {isReader && <Controls semantic={semantic} library={library} context={contextText || ''} stage={automatic} direct={direct} onResearch={onResearch} />}
        {!standalone && tab === 'held' && <div className={railStyles.held}><strong>本篇已摘录</strong>
          {onCanvas && <button type="button" onClick={onCanvas}><StudioIcon name="grid" /> 去画布排顺序</button>}
        </div>}
        {archive && <div className={railStyles.filters}>
          {groups.slice(0,advanced ? undefined : 8).map(value => <button key={value} type="button" aria-pressed={group === value}
            onClick={() => { setGroup(value); setPick(0); setLimit(12); }}>{value}</button>)}
          <button type="button" aria-label="更多积累筛选" aria-expanded={advanced} title="搜索、账号经历与更多筛选"
            onClick={() => { more(!advanced); if (advanced) { setGroup('全部'); setFilter('全部'); setSearch(''); } }}>···</button>
        </div>}
        {!standalone && tab === 'personal' && <div className={railStyles.batch}>
          <button type="button" onClick={() => setForm('new')}><StudioIcon name="plus"/> 记一条或批量粘贴</button>
          {advanced && onCommand && <button type="button" onClick={() => setTab('history')}>浏览旧稿</button>}
          {advanced && onMethods && <button type="button" onClick={onMethods}>写法库</button>}
        </div>}
        {focus && !library.personalLoading && !library.readerLoading && !rows.some(row => row.id === focus) &&
          <p role="status">这条积累暂不可用，请核对收藏和来源。</p>}
        {tab === 'personal' && (!archive || advanced) && <Personal library={library} reset={() => { setFilter('全部'); setGroup('全部'); setPick(0); setSearch(''); }} />}
        {tab === 'history' && <div className={styles.historyTools}>
          {history.publication && !history.current && !search.trim() && ['全部', '已发布'].includes(group) && <>
            <Progress query={history.original} label="本次改写原作" />
            {history.original.isSuccess && <small>{history.originalAvailable ?
              '原作已置顶，仅供参考。挂证不会写入正文。' : '未能读取原作，请核对发布记录。'}</small>}
          </>}
          {channel.options.length > 0 && <SelectField compact label="选择旧稿" value={history.current}
            onChange={value => { history.open(value); setSearch(''); setPick(0); }}
            options={[{ value: '', label: '全部已读稿件' }, ...channel.options]} />}
          {channel.plan && history.plans.isError && <Progress query={history.plans} label="旧稿清单" />}
          {channel.draft && history.operations.isError && <Progress query={history.operations} label="运营稿清单" />}
          {channel.published && history.publications.isError && <Progress query={history.publications} label="已发布作品" />}
          {!history.current && <HistoryScan key={group} channel={channel} group={group} />}
          {channel.loading && <p role="status">正在读取可用片段…</p>}
          {channel.problem && <button type="button" onClick={channel.retry}>重试未能读取的片段</button>}
        </div>}
        {tab === 'personal' && !library.personalLoading && library.pocket.refs
          .filter(id => !library.items.some(item => item.id === id)).map(id =>
            <div className={styles.between} key={id}><small>摘录暂不可用，原记录可能已变更或受限。</small>
              <button type="button" disabled={library.pocket.disabled} onClick={() => void library.pocket.toggle(id)}>移除摘录</button></div>)}
        {library.bookmark.isError && <p role="status">收藏变更未确认，请重新核对本人收藏。</p>}
        {tab === 'held' && !rows.length && <div className={railStyles.emptyHeld}>
          刷到打动你的原话，点「摘录」或拖入正文，就会自动收在这里。
        </div>}
        {!loading && !error && rows.length === 0 && tab !== 'held' && <p role="status">
          {semantic.state === 'pending' ? '正在本机查找相关材料…' : tab === 'personal' ? '暂无可用积累。' :
            tab === 'history' ? '暂无可读旧稿内容。' : '已读取的材料里没有匹配项，请换个词或继续读取。'}
        </p>}
        {isReader && !rows.length && library.readerLoading && <div aria-hidden="true">{[0,1,2].map(i =>
          <div className={railStyles.skeleton} key={i}><i/><i/><i/></div>)}</div>}
        <div className={styles.results}>
          {rows.slice(0, Math.max(limit, index + 1)).map((item, i) => isReader ?
            <Comment similarity={semantic.scores?.get(item.id)} key={item.id} highlight={!!onCommand} terms={terms} {...props} item={item} trace={inspect} stage={stage} /> :
            (archive && !advanced && !focus) || (tab === 'held' && onCommand) ?
            <ArchiveCard key={item.id} item={item} {...props} context={target} edit={setForm} trace={inspect} onDropHeld={onDropHeld} adopted={adopted} /> :
            <ItemCard key={item.id} item={item} {...props} edit={standalone === 'picker' ? undefined : setForm}
            destination={destination} purpose={filter} words={tab === 'reader' ? (search.trim() ? search.trim().split(/\s+/u) : terms) : undefined}
            standalone={standalone} search={search} selected={standalone !== 'collection' && showSearch && (tab === 'search' || !!search.trim() || !!focus) && i === index} />)}
        </div>
        {rows.length > limit && <button className={styles.more} type="button" onClick={() => setLimit(limit + 12)}>显示更多片段</button>}
        {readerSearch && <>
          {library.found.more && library.found.query === search.trim() &&
            <button type="button" onClick={library.found.more}>继续读取全库原话</button>}
          <Progress query={library.readers} label="读者原话" />
        </>}
        {(tab === 'personal' || tab === 'search') && <Progress query={library.bookmarks} label="原话收藏" />}
      </div>
    </>}
  </div>;
}
