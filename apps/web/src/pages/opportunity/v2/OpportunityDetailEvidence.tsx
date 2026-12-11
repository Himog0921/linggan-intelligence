import { useEffect, useState, type ReactNode } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Link } from 'react-router';
import { ActionButton } from '../../../shared/ActionButton';
import { EmptyState } from '../../../shared/EmptyState';
import { SelectField } from '../../../shared/SelectField';
import { opportunityV2ErrorMessage, readV2Comments, readV2ErrorCode, readV2Works } from './api';
import { AnswerBadge } from './OpportunityDetailHistory';
import { opportunityCommentLink, opportunityWorkLink } from './routes';
import type { CommentScope, CommentSort, MentionedWork, OpportunityDetail, SourcePage, Voice } from './types';
import { readout } from './why';
import styles from './OpportunityV2Detail.module.css';

const pageSize = 10;
type EvidenceProps = { domain: string; problem: string; onEvidence: (asOf: string) => void; onUnavailable: () => void };

function EvidencePages<T>({ scopeKey, load, onEvidence, onUnavailable, noun, empty, children }: {
  scopeKey: string;
  load: (cursor: string | null, signal: AbortSignal) => Promise<SourcePage<T>>;
  onEvidence: EvidenceProps['onEvidence'];
  onUnavailable: () => void;
  noun: string;
  empty: string;
  children: (items: T[]) => ReactNode;
}) {
  const client = useQueryClient();
  const [cursors, setCursors] = useState<(string | null)[]>([null]);
  const cursor = cursors.at(-1) ?? null;
  const query = useQuery({
    queryKey: ['opportunity', 'v2', 'evidence', scopeKey, cursor],
    queryFn: async ({ signal }) => {
      const response = await load(cursor, signal);
      if (signal.aborted) return response;
      onEvidence(response.page.asOf);
      if (cursor !== null && response.page.restarted) {
        client.setQueryData(['opportunity', 'v2', 'evidence', scopeKey, null], response);
        setCursors(stack => stack.at(-1) === cursor ? [null] : stack);
      }
      return response;
    },
    refetchOnWindowFocus: true, retry: false, gcTime: 0,
  });
  const data = query.data;
  const missing = readV2ErrorCode(query.error) === 'problem_not_found';
  const restarted = cursor !== null && data?.page.restarted === true;
  useEffect(() => {
    if (missing) onUnavailable();
  }, [missing, onUnavailable]);
  if (missing) return null;
  if (query.isError) {
    return <div role="alert">
      <p>{opportunityV2ErrorMessage(query.error)}</p>
      <ActionButton variant="outline" onClick={() => void query.refetch()}>重试</ActionButton>
    </div>;
  }
  if (!data) return <p role="status">正在读取{noun}…</p>;

  const currentPage = restarted ? 1 : cursors.length;
  const next = data.page.nextCursor;
  return <>
    {data.items.length ? children(data.items) : <EmptyState title={empty} />}
    {currentPage > 1 || next !== null ? <div className={styles.pager}>
      <span role="status">第 {currentPage} 页 · 共 {readout(data.total)} {noun === '评论' ? '条' : '篇'}</span>
      <span className={styles.row}>
        <ActionButton variant="outline" disabled={currentPage === 1}
          onClick={() => setCursors(stack => stack.slice(0, -1))}>上一页</ActionButton>
        <ActionButton variant="outline" disabled={next === null}
          onClick={() => { if (next !== null) setCursors(stack => [...stack, next]); }}>下一页</ActionButton>
      </span>
    </div> : null}
  </>;
}

function CommentRows({ domain, items, hideAdminLinks }: { domain: string; items: Voice[]; hideAdminLinks: boolean }) {
  const columns = hideAdminLinks ? 4 : 5;
  return <div className={styles.scroll} role="region" aria-label="评论表格" tabIndex={0}>
    <table className={`${styles.table} ${styles.stack}`} aria-label="评论">
      <thead><tr>
        <th scope="col">原声</th><th scope="col" className={styles.num}>点赞</th><th scope="col">评论时间</th>
        <th scope="col">所在作品</th>{hideAdminLinks ? null : <th scope="col"><span className="v7-sr-only">操作</span></th>}
      </tr></thead>
      <tbody>{items.map(item => <tr key={JSON.stringify([item.commentRef.contentRef, item.commentRef.commentExternalId])}>
        {item.tombstone ? <td colSpan={columns} className={styles.muted}>已撤回</td> : <>
          <td className={styles.quote}>{item.text ?? '—'}</td>
          <td className={styles.num}>{readout(item.likes)}</td>
          <td className={styles.time}>{item.commentedOn === null ? '—' : <>
            <time dateTime={item.commentedOn}>{item.commentedOn}</time>
            <span className={styles.meta}>{item.timeBasis === 'platform' ? '平台时间' : item.timeBasis === 'first_observed' ? '首次入档' : '依据未知'}</span>
          </>}</td>
          <td className={styles.workCell}>{item.work.title ?? '—'}</td>
          {hideAdminLinks ? null : <td><Link className={styles.sourceLink} to={opportunityCommentLink(domain, item.commentRef)}>查看原评论</Link></td>}
        </>}
      </tr>)}</tbody>
    </table>
  </div>;
}

const commentSortOptions = [{ value: 'likes', label: '点赞最多' }, { value: 'newest', label: '最新' }] as const;

export function CommentsPanel({ domain, problem, scope, sort, onScope, onSort, recentDays, readouts, hideAdminLinks = false, onEvidence, onUnavailable }: EvidenceProps & {
  scope: CommentScope; sort: CommentSort; onScope: (value: CommentScope) => void; onSort: (value: CommentSort) => void;
  recentDays: number; readouts: OpportunityDetail['readouts']; hideAdminLinks?: boolean;
}) {
  const scopeKey = JSON.stringify([domain, problem, 'comments', scope, sort]);
  const recent = scope === 'recent';
  return <>
    <div className={styles.panelTools}>
      <div className={styles.field}>
        <SelectField label="评论范围" value={scope} onChange={onScope} compact
          options={[{ value: 'all', label: '全部评论' }, { value: 'recent', label: `近 ${recentDays} 天` }]} />
      </div>
      <div className={styles.field}>
        <SelectField label="排序" value={sort} onChange={onSort} compact options={commentSortOptions} />
      </div>
      <p className={styles.result}>{recent ? `近 ${recentDays} 天新增` : '累计'} {readout(recent ? readouts.recentNew : readouts.total)} 人提及</p>
    </div>
    <EvidencePages key={scopeKey} scopeKey={scopeKey}
      load={(cursor, signal) => readV2Comments(domain, problem, { cursor, scope, sort, limit: pageSize }, signal)}
      onEvidence={onEvidence} onUnavailable={onUnavailable} noun="评论" empty={recent ? `近 ${recentDays} 天暂无评论。` : '暂无评论。'}>
      {items => <CommentRows domain={domain} items={items} hideAdminLinks={hideAdminLinks} />}
    </EvidencePages>
  </>;
}

function WorkRows({ domain, items, hideAdminLinks }: { domain: string; items: MentionedWork[]; hideAdminLinks: boolean }) {
  return <div className={styles.scroll} role="region" aria-label="涉及作品表格" tabIndex={0}>
    <table className={styles.table} aria-label="涉及作品">
      <thead><tr>
        <th scope="col">作品</th><th scope="col">作者</th><th scope="col" className={styles.num}>作品点赞</th>
        <th scope="col" className={styles.num}>本问题提及</th><th scope="col">是否回答了这个问题</th>
        {hideAdminLinks ? null : <th scope="col"><span className="v7-sr-only">操作</span></th>}
      </tr></thead>
      <tbody>{items.map(item => <tr key={item.workRef}>
        <td>{item.title ?? '—'}</td><td>{item.author.name ?? '—'}</td>
        <td className={styles.num}>{readout(item.likes)}</td>
        <td className={styles.num}>{item.mentioners === null ? '—' : `${readout(item.mentioners)} 人`}</td>
        <td><AnswerBadge status={item.answer?.status ?? null} /></td>
        {hideAdminLinks ? null : <td><Link className={styles.sourceLink} to={opportunityWorkLink(domain, item.workRef)} reloadDocument>打开作品</Link></td>}
      </tr>)}</tbody>
    </table>
  </div>;
}

export function WorksPanel({ domain, problem, total, hideAdminLinks = false, onEvidence, onUnavailable }: EvidenceProps & {
  total: number | null; hideAdminLinks?: boolean;
}) {
  const scopeKey = JSON.stringify([domain, problem, 'works']);
  return <>
    <p className={styles.workResult}>共 {readout(total)} 篇作品的评论区提到这个问题</p>
    <EvidencePages scopeKey={scopeKey}
      load={(cursor, signal) => readV2Works(domain, problem, { cursor, limit: pageSize }, signal)}
      onEvidence={onEvidence} onUnavailable={onUnavailable} noun="作品" empty="暂无涉及作品。">
      {items => <WorkRows domain={domain} items={items} hideAdminLinks={hideAdminLinks} />}
    </EvidencePages>
  </>;
}
