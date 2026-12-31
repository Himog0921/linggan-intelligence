import { useEffect, useState } from 'react';
import { Link, useNavigate, useSearchParams } from 'react-router';
import { useDiscoveryReturn } from '../insights/discoveryReturn';
import { writingUrl } from './api';
import { HubDrafts } from './HubDrafts';
import { HubTopics } from './HubTopics';
import { HubLibrary, PickDraft } from './HubLibrary';
import { HubRecords } from './HubRecords';
import { nav, pages, useHubNavigation, useHubReaders, type Scope } from './hubData';
import { HubDialog } from './HubShared';
import { StudioSearch } from './StudioSearch';
import { StudioIcon } from './StudioIcon';
import { readerItems, type LibraryItem } from './library/model';
import { usePocket } from './library/pocket';
import s from './WritingHub.module.css';

type Choices = { name: string; ref: string }[];
export function WritingHub({ scope, choices }: { scope: Scope; choices: Choices }) {
  const [params] = useSearchParams();
  const active = pages.find(page => params.get('hub') === page) || 'home';
  const navigate = useNavigate();
  const { domain } = scope;
  const go = useHubNavigation(domain);
  const [panel, open] = useState<'help' | 'search'>();
  const [card, pick] = useState<LibraryItem>();
  const close = () => open(undefined);
  const history = writingUrl(domain) + '&hub=history';
  const discovery = useDiscoveryReturn(domain);
  useEffect(() => {
    document.title = nav[active] + ' · 灵感';
  }, [active]);
  useEffect(() => {
    function shortcut(event: KeyboardEvent) {
      if (event.isComposing || event.keyCode === 229 || document.querySelector('dialog[open]')) return;
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault();
        open('search');
      }
    }
    window.addEventListener('keydown',shortcut);
    return () => window.removeEventListener('keydown',shortcut);
  }, []);
  return <div className={s.scope + ' ' + s.app}>
    <header className={s.header}>
      <button className={s.brand} onClick={() => go('home')}><i>LI</i><span>灵感 Intelligence<small>本地语义创作工作台</small></span></button>
      <nav className={s.nav} aria-label="创作导航">
        {pages.map(page => <button key={page} className={active === page ? s.active : ''}
          aria-current={active === page ? 'page' : undefined} onClick={() => go(page)}>{nav[page]}</button>)}
      </nav>
      <div className={s.toptools}>
        <button className={s.cmdPill} onClick={() => open('search')} aria-label="全局指令与语义搜索">
          <StudioIcon name="search" /><span>速搜</span><kbd>⌘K</kbd>
        </button>
        <button className={s.guide} onClick={() => open('help')}><StudioIcon name="help" /> 指南</button>
      </div>
    </header>
    <div className={s.sub}>
      <div className={s.crumb}>
        <Link to={'/ops/creation?' + new URLSearchParams({ domain })} title="回到运营工作台">工作台</Link><em>/</em>
        <select aria-label="切换领域" value={domain} onChange={e => void navigate(writingUrl(e.target.value))}>
          {choices.map(c => <option key={c.ref} value={c.ref}>{c.name}</option>)}
        </select>
        <em>/</em><b>{nav[active]}</b>
      </div>
      <div className={s.saved}><Link to={history}>历史稿件与已发布</Link><em>·</em><Link {...discovery}>去发现</Link></div>
    </div>
    {active === 'pool' ? <HubTopics key={params.get('topic')} scope={scope} /> :
      <main key={active} className={s.scroll} aria-label="个人写作"><div className={s.wrap}>
        {active === 'home' ? <HubDrafts scope={scope} /> : active === 'library' ? <HubLibrary scope={scope} /> :
          <HubRecords scope={scope} />}
      </div></main>}
    {panel === 'search' && <HubSearchPanel scope={scope} close={close} pick={pick} />}
    {panel === 'help' && <HubDialog title="快捷键与使用指南" close={close}>
      <h3>写作</h3><p>从选题池选讲法、带原话开稿，也可以空白起稿。写作时点击左上角「我的创作」切换稿件。</p>
      <div className={s.helpLine}>查评论、积累、稿件与选题 <kbd>⌘ / Ctrl + K</kbd></div>
      <div className={s.helpLine}>专注写作与展开参考 <kbd>⌘ / Ctrl + Shift + Enter</kbd></div>
      <div className={s.helpLine}>在正文找原话或积累 <kbd>/ @</kbd></div>
      <div className={s.helpLine}>沉浸刷对标 <kbd>Alt</kbd></div>
      <p className={s.hint}>文字稿保存在账号下。图页设置保存在当前浏览器，请在交付前下载图文包。</p>
      <div className={s.between}><Link to={history} className={s.text}>历史稿件与已发布</Link>
        <Link className={s.text} to={'/ops/creation?' + new URLSearchParams({ domain,section:'assets' })}>写作资产</Link></div>
    </HubDialog>}
    {card && (card.candidate ? <PickDraft scope={scope} title={card.title} close={() => pick(undefined)}
      item={{ source:card.candidate.material.source,label:card.label,domain,pin:card.candidate.pin,
        expressionOnly:card.candidate.material.usage === 'reference_only' }} /> :
      <HubDialog title={card.label} close={() => pick(undefined)}><p className={s.pre}>{card.text}</p>
        <Link className={s.text} to={'/ops/creation?' + new URLSearchParams({domain,section:'assets'})}>打开我的积累</Link>
      </HubDialog>)}
  </div>;
}

function HubSearchPanel({ scope, close, pick }: { scope: Scope; close: () => void; pick: (item: LibraryItem) => void }) {
  const { domain, memberRef } = scope;
  const go = useHubNavigation(domain);
  const [query,setQuery] = useState('');
  const readers = useHubReaders(scope,query,false);
  const pocket = usePocket(memberRef,domain);
  const navigate = useNavigate();
  const items = [...pocket.manual,...(readers.data?.pages.flatMap(page => page.items.flatMap(readerItems)) ?? [])];
  return <StudioSearch canInsert={false} domain={domain} memberRef={memberRef} close={close} text=""
    choose={item => pick(item)} library={{ items, loading: readers.isPending || pocket.loading, search: setQuery }}
    actions={[
      ...pages.map(page => ({ title: nav[page], sub: '打开' + nav[page], tag:'工作台', icon:'grid' as const, run: () => go(page) })),
      { title:'历史稿件与已发布', sub:'个人写案、运营稿件和已发布作品',tag:'检索',icon:'note',
        run:() => void navigate(writingUrl(domain)+'&hub=history') },
    ]} />;
}
