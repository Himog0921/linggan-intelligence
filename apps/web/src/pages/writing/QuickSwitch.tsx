import { useState } from 'react';
import { Link, useLocation } from 'react-router';
import { formatCountBoundary } from '../../shared/formatting';
import { writingUrl, type Plan, type Summary } from './api';
import { nav, pages, useHubNavigation, useHubPlans, useHubPreview, useTopic, useWriteFrom, type Scope } from './hubData';
import { HubDialog, HubTime } from './HubShared';
import { QuickTopics } from './HubTopics';
import { StudioIcon } from './StudioIcon';
import s from './WritingHub.module.css';

function RecentRow({ memberRef, row, close }: { memberRef: string; row: Summary; close: () => void }) {
  const { state } = useLocation();
  const { count } = useHubPreview(memberRef,row);
  return <Link className={s.choose} to={writingUrl(row.domain_ref, row.plan_ref)} state={state} onClick={close}>
    <span>{row.title || '未命名写案'}</span>
    <small>{count != null && formatCountBoundary(count).exact + ' 字　'}<HubTime at={row.updated_at} /></small>
  </Link>;
}

function Recent({ scope, close }: { scope: Scope; close: () => void }) {
  const [limit, expand] = useState(8);
  const recent = useHubPlans(scope);
  const rows = recent.data?.pages.flatMap(page => page.items) ?? [];
  const go = useHubNavigation(scope.domain);
  const write = useWriteFrom(scope);
  return <HubDialog title="我的创作" close={close} busy={write.busy}>
    <div className={s.navBtns}>{pages.map(page => <button type="button" key={page}
      className={s.btn + ' ' + s.sm} onClick={() => go(page)}>{nav[page]}</button>)}</div>
    <div className={s.between}><h3>最近编辑</h3>
      <button className={s.text} disabled={write.busy} onClick={() => write.launch({ title: '', picks: [] })}>
        <StudioIcon name="plus" /> 空白稿
      </button>
    </div>
    {write.error && <p role="alert" className={s.error}>{write.error}</p>}
    {recent.isPending && <small>正在读取…</small>}
    {recent.isError && <button className={s.text} onClick={() => void recent.refetch()}>重新读取最近写案</button>}
    {rows.slice(0, limit).map(row => <RecentRow key={row.plan_ref} row={row} memberRef={scope.memberRef} close={close} />)}
    {(recent.hasNextPage || rows.length > limit) && <button className={s.quiet} disabled={recent.isFetchingNextPage}
      onClick={() => { if (rows.length <= limit) void recent.fetchNextPage(); expand(limit + 8); }}>更早的稿件</button>}
  </HubDialog>;
}

export function QuickSwitch({ plan, memberRef }: { plan: Plan; memberRef: string }) {
  const [menu, setMenu] = useState<'docs' | 'topics'>();
  const close = () => setMenu(undefined);
  const scope = { domain: plan.domain_ref, memberRef };
  const source = plan.document.materials.find(item => item.source.kind === 'selection_fragment')?.source;
  const topic = useTopic(scope, source?.kind === 'selection_fragment' ? source.topic_ref : null);
  const label = source ? topic.data?.scene || plan.title || '选题' : '自拟选题';
  return <>
    <button className={s.mark} aria-label="切换稿件与选题" title="切换稿件与选题" aria-haspopup="dialog"
      aria-expanded={menu === 'docs'} onClick={() => setMenu('docs')}>
      <i aria-hidden>LI</i><span>我的创作</span><StudioIcon name="right" size={12} />
    </button>
    <span className={s.sep} />
    <button className={s.topicSwitch} aria-label="换题或新建" title="换题或新建" aria-haspopup="dialog"
      aria-expanded={menu === 'topics'} onClick={() => setMenu('topics')}><em>{label}</em> <span>⌄</span></button>
    {menu === 'docs' && <Recent scope={scope} close={close} />}
    {menu === 'topics' && <QuickTopics scope={scope} close={close} />}
  </>;
}
