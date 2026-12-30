import { useMemo, useState } from 'react';
import { useInfiniteQuery, useQueries, useQuery } from '@tanstack/react-query';
import { Link, useLocation } from 'react-router';
import { ActionButton } from '../../shared/ActionButton';
import { actionClassName } from '../../shared/actionClassName';
import { ContextTabs } from '../../shared/ContextTabs';
import { EmptyState } from '../../shared/EmptyState';
import { FindField } from '../../shared/FindField';
import { InlineNotice } from '../../shared/InlineNotice';
import { LoadingState } from '../../shared/LoadingState';
import { SelectField } from '../../shared/SelectField';
import { formatCountBoundary, humanMoment } from '../../shared/formatting';
import { checkSavedDrafts } from '../workbench/draftChecks';
import { readWorkspace } from '../workbench/memberWorkbenchApi';
import { checkDraft } from '../workbench/assets/assetsApi';
import { listWorks, readWork } from '../workbench/workbenchApi';
import { PublicationPreview, PublicationCover } from '../ops/PublicationDetail';
import { getPlan, listPlans, writingUrl } from './api';
import { creationRows, lastEditor, matches, rememberEditor, sections, workHref,
  type CreationRow, type Manuscript, type Section } from './creationRows';
import { useHandoffs } from './handoffHistory';
import { creationPublicationHref, readPublications } from './library/publications';
import { StartPlanAction } from './StartPlanAction';
import styles from './CreationList.module.css';

type Scope = { memberRef: string; domain: string };
const views = Object.keys(sections) as Section[];
const count = (n: number) => formatCountBoundary(n).exact;

function options(all: string, names: Array<string | undefined | null>) {
  return [{ label: all, value: '' }, ...Array.from(new Set(names.filter((name): name is string => !!name)),
    name => ({ label: name, value: name }))];
}

export function CreationList({ memberRef, domain, role }: Scope & { role: string }) {
  const admin = role === 'admin';
  const [section, setSection] = useState<Section>('all');
  const [mine, setMine] = useState(true);
  const [keyword, setKeyword] = useState('');
  const [account, setAccount] = useState('');
  const [publisher, setPublisher] = useState('');
  const [recent] = useState(() => lastEditor(memberRef, domain));
  const { receipts } = useHandoffs(memberRef, domain);

  const plans = useInfiniteQuery({
    queryKey: ['writing', memberRef, 'plans', domain], initialPageParam: null as string | null, gcTime: 0,
    queryFn: ({ pageParam, signal }) => listPlans(domain, pageParam, signal), getNextPageParam: page => page.next_cursor,
  });
  const works = useQuery({
    queryKey: ['writing', memberRef, 'manuscripts', domain, role, mine], gcTime: 0,
    queryFn: async ({ signal }): Promise<Manuscript[]> =>
      admin ? listWorks(domain, signal) : (await readWorkspace(domain, mine, signal)).works,
  });
  const ledger = useInfiniteQuery({
    queryKey: ['writing', memberRef, 'publications', domain, role], initialPageParam: 1, gcTime: 0,
    queryFn: ({ pageParam, signal }) => readPublications(domain, pageParam, '', signal),
    getNextPageParam: page => page.page < page.totalPages ? page.page + 1 : undefined,
  });

  const { rows, publications, planIds, byWork, batches, lastOpened } = useMemo(() => {
    const privatePlans = plans.data?.pages.flatMap(page => page.items) ?? [];
    const drafts = works.data ?? [];
    const publications = ledger.data?.pages.flatMap(page => page.items) ?? [];
    const rows = creationRows(domain, privatePlans, drafts, publications);
    const planIds = new Set(rows.flatMap(row => row.plan ? [row.plan.plan_ref] : []));
    const byWork = new Map(drafts.map(work => [work.workId, work]));
    const lastOpened = rows.find(row => row.key === recent) ??
      rows.find(row => row.work && 'work:' + row.work.workId === recent);
    if (lastOpened) {
      rows.splice(rows.indexOf(lastOpened), 1);
      rows.unshift(lastOpened);
    }
    const unchecked = rows.flatMap(row => row.kind === 'delivery' && row.work && 'domainRef' in row.work ? [row.work] : []);
    const batches = Array.from({ length: Math.ceil(unchecked.length / 25) }, (_, i) => unchecked.slice(i * 25, i * 25 + 25));
    return { rows, publications, planIds, byWork, batches, lastOpened };
  }, [domain, plans.data, works.data, ledger.data, recent]);
  const checks = useQueries({ queries: batches.map(batch => ({
    queryKey: ['creation-assets', 'draft-checks', memberRef, domain, batch.map(work => [work.workId, work.revisionId])],
    queryFn: ({ signal }: { signal: AbortSignal }) => checkSavedDrafts(batch, signal),
    enabled: section === 'all' || section === 'delivery', retry: false, gcTime: 0,
  })) });
  const byDraft = new Map(checks.flatMap(check => Object.entries(check.data ?? {})));
  const previews = useQueries({ queries: rows.flatMap(row => row.plan ? [row.plan] : []).slice(0, 6).map(plan => ({
    queryKey: ['writing', memberRef, domain, 'preview', plan.plan_ref, plan.revision],
    enabled: section === 'all' || section === 'writing',
    retry: false, refetchOnWindowFocus: false, gcTime: 0,
    queryFn: async ({ signal }: { signal: AbortSignal }) => {
      const full = await getPlan(plan.plan_ref, signal);
      if (full.domain_ref !== domain || full.revision !== plan.revision) return null;
      const paragraph = full.document.paragraphs.find(p => !p.material_id && p.text.trim());
      return paragraph ? { id: plan.plan_ref, text: Array.from(paragraph.text.trim()).slice(0, 120).join('') } : null;
    },
  })) });
  const excerpts = new Map(previews.flatMap(p => p.isSuccess && p.data ? [[p.data.id, p.data.text] as const] : []));

  const terms = keyword.toLowerCase().split(/\s+/u).filter(Boolean);
  const published = section === 'published';
  const items = rows.map(row => row.plan && excerpts.has(row.plan.plan_ref)
    ? { ...row, summary: excerpts.get(row.plan.plan_ref)! } : row).filter(row => (section === 'all' || row.kind === section) &&
    (!published || ((!account || row.publication?.account?.name === account) &&
      (!publisher || row.publication?.publisher === publisher))) && (!terms.length || matches(row, terms)));
  const sources = [
    { name: '个人写案', source: plans, visible: section === 'all' || section === 'writing' },
    { name: '运营稿件', source: works, visible: section !== 'writing' },
    { name: '发布记录', source: ledger, visible: section === 'all' || published },
  ].filter(item => item.visible);
  const loading = sources.some(item => item.source.isPending);
  const errors = sources.filter(item => item.source.isError);
  const showPlans = (section === 'all' || section === 'writing') && plans.hasNextPage;
  const showPublished = (section === 'all' || published) && ledger.hasNextPage;
  const filtered = keyword || (published && (account || publisher));
  return <>
    <div className={styles.bar}>
      <ContextTabs label="创作状态">
        {views.map(view => <button type="button" key={view} aria-current={section === view ? 'page' : undefined}
          onClick={() => setSection(view)}>{sections[view]}</button>)}
      </ContextTabs>
      <FindField className={styles.find} value={keyword} label="搜索创作" placeholder="搜索标题、摘要或发布正文"
        shortcut trigger="debounce_250" onCommit={setKeyword} />
    </div>
    <div className={styles.tools}>
      <span role="status" className={styles.info}>
        {loading ? '正在读取创作…' : (items.length > 0 || !errors.length) &&
          <>{filtered ? '已读内容中匹配' : '当前显示'} {count(items.length)} 篇</>}
        {(showPlans || showPublished) && ' · 可继续读取更早内容'}
        {section !== 'writing' && byWork.size >= 200 && ' · 运营稿限最近 200 篇'}
      </span>
      {!admin && section === 'all' && <SelectField compact label="运营稿范围" value={mine ? 'mine' : 'team'}
        options={[{ label: '我的运营稿', value: 'mine' }, { label: '含团队运营稿', value: 'team' }]}
        onChange={value => setMine(value === 'mine')} />}
      {published && <><SelectField compact label="发布账号" value={account} onChange={setAccount}
        options={options('全部账号', publications.map(item => item.account?.name))} />
        <SelectField compact label="发布人" value={publisher} onChange={setPublisher}
          options={options('全部发布人', publications.map(item => item.publisher))} /></>}
    </div>
    {errors.map(({ name, source }) => <InlineNotice key={name} tone="error"
      action={<ActionButton onClick={() => void source.refetch()}>重新读取{name}</ActionButton>}>
      {name}暂时无法读取，其他内容仍可使用。
    </InlineNotice>)}
    {!items.length && (loading ? <LoadingState phase="initial" subject="创作" /> : !errors.length &&
      <EmptyState title={filtered ? '已读内容中没有匹配的创作' : '当前没有' + (section === 'all' ? '创作' : sections[section] + '的稿件')}>
        {filtered ? '可以调整搜索词或筛选条件。' : '可以自己起题，或从发现挑一条素材开始。'}
      </EmptyState>)}
    {items.length > 0 && <ul className={styles.list}>
      {items.map(row => <CreationItem key={row.key} row={row} memberRef={memberRef} domain={domain}
        recent={lastOpened?.key === row.key} terms={terms} planIds={planIds} byWork={byWork} receipts={receipts}
        check={row.kind === 'delivery' && row.work ? byDraft.get(row.work.workId) : undefined} />)}
    </ul>}
    {(showPlans || showPublished) && <div className={styles.more}>
      {showPlans && <ActionButton busy={plans.isFetchingNextPage} onClick={() => void plans.fetchNextPage()}>继续读取写案</ActionButton>}
      {showPublished && <ActionButton busy={ledger.isFetchingNextPage} onClick={() => void ledger.fetchNextPage()}>继续读取发布记录</ActionButton>}
    </div>}
  </>;
}

function CreationItem({ row, memberRef, domain, recent, planIds, byWork, receipts, check, terms }: Scope & {
  receipts: ReturnType<typeof useHandoffs>['receipts']; check?: { must: number; warn: number; notRun: number };
  row: CreationRow; terms: string[]; recent: boolean; planIds: Set<string>; byWork: Map<string, Manuscript>;
}) {
  const { state } = useLocation();
  const { work, plan, publication, kind } = row;
  const [reasons, setReasons] = useState(false);
  const [cover, setCover] = useState(false);
  const source = work && receipts.find(receipt => receipt.work === work.workId)?.plan;
  const transfers = plan ? receipts.filter(receipt => receipt.plan === plan.plan_ref && byWork.has(receipt.work)) : [];
  const handed = source && planIds.has(source);
  const focus = kind === 'delivery' && !source;
  const to = publication ? creationPublicationHref(domain, publication.ref) :
    plan ? writingUrl(domain, plan.plan_ref) : workHref(domain, work!, focus);
  const action = publication ? '查看发布' : plan ? '继续写' : focus ? '继续编辑' :
    kind === 'delivery' ? '检查与交付' : '查看稿件';
  const summary = row.summary.toLowerCase();
  const hit = terms.find(term => summary.includes(term));
  const from = hit ? summary.indexOf(hit) : 0;
  return <li className={styles.row}>
    <div className={styles.type}>
      {publication?.cover?.available && <PublicationPreview publication={publication} onOpen={() => setCover(true)} />}
      {publication?.cover?.available && cover && <PublicationCover publication={publication} close={() => setCover(false)} />}
      <span className={styles.status} data-kind={kind}>{kind === 'unknown' ? '待核对' : sections[kind]}</span>
    </div>
    <div className={styles.details}>
      <div className={styles.name}>
        {!publication && <span className={styles.kind}>{plan ? transfers.length ? '原写案' : '个人写案' : source ? '交付副本' : '运营稿'}</span>}
        <Link className={styles.title} state={plan ? state : undefined} to={to}>{row.title}</Link>
      </div>
      {check && (check.must > 0 || check.notRun > 0 || check.warn > 0) && <div className={styles.check}>
        {check.must > 0 && <strong>必改 {count(check.must)}</strong>}
        {check.warn > 0 && <span>提醒 {count(check.warn)}</span>}
        {check.notRun > 0 && <span>未检查 {count(check.notRun)}</span>}
        {work && 'domainRef' in work && <>
          <button type="button" aria-expanded={reasons} onClick={() => setReasons(value => !value)}>
            {reasons ? '收起原因' : '查看原因'}
          </button>
          {reasons && <CheckReasons memberRef={memberRef} domain={domain} id={work.workId} revision={work.revisionId}/>}
        </>}
      </div>}
      {row.summary && <p className={styles.summary}>
        {hit ? <>{from > 12 && '…'}{row.summary.slice(Math.max(0, from - 12), from)}
          <mark>{row.summary.slice(from, from + hit.length)}</mark>{row.summary.slice(from + hit.length)}</> : row.summary}
      </p>}
      <div className={styles.meta}>
        {recent && <strong>上次打开</strong>}
        {!plan && row.note !== '运营稿件' && <span className={styles.note} title={row.note}>{row.note}</span>}
        {plan && <span>第 {count(plan.revision)} 版</span>}
        {!publication && work && 'listSummary' in work && work.listSummary?.state === 'available' &&
          <span>{count(work.listSummary.wordCount)} 字 · {count(work.listSummary.innerPageCount)} 张内页</span>}
        {work && 'ownership' in work && work.publishedRevisionId && <span>登记后版本未核对</span>}
        {row.date ? <time dateTime={row.date}>{publication ? row.date : humanMoment(row.date)}</time> : <span>修改时间未知</span>}
        {publication?.dateState === 'suspect_year' && <span>年份待核对</span>}
        {transfers.map(({ work: id, revision }, index) =>
          <Link key={id} title={byWork.get(id)?.title} to={workHref(domain, byWork.get(id)!, false)}>
            查看交接稿{transfers.length > 1 ? ' ' + (index + 1) : ''} · 写案第 {revision} 版
          </Link>)}
        {source && handed && <Link to={writingUrl(domain, source)}>回原写案</Link>}
      </div>
    </div>
    <div className={styles.links}>
      {publication && work && <Link to={workHref(domain, work, false)}>关联稿件</Link>}
      <Link state={plan ? state : undefined} to={to} className={actionClassName('outline', 'compact')}
        onClick={() => { if (focus) rememberEditor(memberRef, domain, row.key); }}>{action}</Link>
      {publication && <StartPlanAction domain={domain} publication={publication} />}
    </div>
  </li>;
}

function CheckReasons({ memberRef, domain, id, revision }: Scope & { id: string; revision: string }) {
  const report = useQuery({
    queryKey: ['creation-assets', 'draft-checks', memberRef, domain, id, revision],
    gcTime: 0, retry: false,
    queryFn: async ({ signal }) => {
      const draft = await readWork(id, signal);
      if (draft.domainRef !== domain || draft.revision.id !== revision || draft.experienceResetRequired) return null;
      const result = await checkDraft(draft.revision.document, signal, id);
      return [
        ...result.findings.filter(item => item.level === 'must').map(item => '必改 · ' + item.message),
        ...result.findings.filter(item => item.level === 'warn').map(item => '提醒 · ' + item.message),
        ...result.notRun.map(item => '未检查 · ' + item.reason),
      ];
    },
  });
  return <div className={styles.reasons} role="status">
    {report.isPending ? '正在核对这版稿件…' : report.isError ? '暂时无法读取原因，请打开稿件核对。'
      : !report.data?.length ? '稿件或检查结果已变化，请打开稿件核对。'
        : report.data.map((line, index) => <p key={index}>{line}</p>)}
  </div>;
}
