import { useRef, useState, type ReactNode } from 'react';
import { useQueryClient, type QueryClient } from '@tanstack/react-query';
import { Link } from 'react-router';
import { COMMENTS_PATH } from '../../../app/pages';
import { ActionButton } from '../../../shared/ActionButton';
import { ApiError } from '../../../shared/api';
import { opportunityCommandError, readV2ErrorCode, sendV2Command } from './api';
import { Commands, type Replacement } from './commandContext';
import { OpportunityCommandDialog, type CommandDialog } from './OpportunityCommandDialog';
import type { CommandReceipt, OpportunityCommand, OpportunityDetail, TopicItemDetail, WeekPage } from './types';
import styles from './OpportunityV2.module.css';

type Attempt = { command: OpportunityCommand; requestRef: string };
type Feedback = { message: string; archive?: { href: string; decisionRef: string }; owner?: string };
type Surface = WeekPage | OpportunityDetail | TopicItemDetail;

function availableDialog(surface: Surface, target: CommandDialog): CommandDialog | null {
  if (target.type === 'dispute') {
    if ('picks' in surface || !('existing' in surface) || surface.problemRef !== target.problemRef) return null;
    const work = surface.existing.external?.find(item => item.workRef === target.workRef && item.disputable);
    return work ? { ...target, title: work.title ?? '这篇作品' } : null;
  }
  const card = 'picks' in surface ? surface.picks.find(item => item.pickRef === target.pickRef) : surface.pick;
  if (card?.pickRef !== target.pickRef || card.problem === '来源已撤回') return null;
  return card.actions.includes(target.published ? 'record_wrong' : 'mark_wrong') ? { ...target, title: card.problem } : null;
}

function correctionVisible(surface: Surface, decisionRef: string) {
  return 'handled' in surface
    ? surface.handled.some(event => event.decisionRef === decisionRef && event.problem !== '来源已撤回')
    : surface.history.some(item => item.corrections.some(event => event.decisionRef === decisionRef));
}

function appliedFeedback(command: OpportunityCommand, receipt: CommandReceipt, domain: string, hideAdminLinks: boolean): Feedback {
  switch (command.type) {
    case 'claim': return { message: receipt.code === 'already_claimed_by_you' ? '这张机会卡已由你领取。' : '已领取。' };
    case 'undo': return { message: '已撤销纠正。' };
    case 'dispute': return { message: receipt.effectiveWeek ? `已提交判错，下周一起生效（${receipt.effectiveWeek}）。` : '已提交判错。' };
    case 'correct': {
      const pick = receipt.pick;
      const message = receipt.shortfall ? '已标记选错。候补已用完，本周少 1 个。'
        : receipt.backfill !== null ? '已标记选错，候补已递补。'
          : pick?.status === 'withdrawn' ? '已标记选错。' : '已提交纠正。';
      if (hideAdminLinks || command.reason !== 'wrong_merge' || !receipt.decisionRef || !pick || pick.problem === '来源已撤回' || (pick.sourceKind ?? 'comment_problem') !== 'comment_problem') return { message };
      const query = new URLSearchParams({ domain, view: 'problems', detail: 'problem', problemRef: pick.problemRef });
      return { message, archive: { href: `${COMMENTS_PATH}?${query}`, decisionRef: receipt.decisionRef } };
    }
  }
}

function updateCaches(client: QueryClient, domain: string, week: string, receipt: CommandReceipt) {
  const { pick, backfill } = receipt;
  if (!pick) return;
  client.setQueriesData<WeekPage>({ queryKey: ['opportunity', 'v2', 'week', domain] }, page => {
    if (!page || page.week.week !== week) return page;
    const picks = page.picks.flatMap(item =>
      item.pickRef !== pick.pickRef ? [item] : pick.status === 'withdrawn' ? [] : [pick]);
    return { ...page, picks, queue: page.queue.filter(item => item.problemRef !== backfill?.problemRef) };
  });
  client.setQueriesData<OpportunityDetail>({ queryKey: ['opportunity', 'v2', 'detail', domain] }, data => {
    if (!data || data.week !== week || data.pick?.pickRef !== pick.pickRef) return data;
    return { ...data, pick };
  });
  client.setQueriesData<TopicItemDetail>({ queryKey: ['opportunity', 'v2', 'item-detail', domain] }, data => {
    if (!data || data.week !== week || data.pick?.pickRef !== pick.pickRef) return data;
    return { ...data, pick };
  });
}

export function OpportunityCommands({ domain, week, surface, readFailed, hideAdminLinks = false, children }: {
  domain: string; week: string; surface: Surface; readFailed: boolean; hideAdminLinks?: boolean; children: ReactNode;
}) {
  const client = useQueryClient();
  const active = useRef(false);
  const announcement = useRef<HTMLDivElement>(null);
  const [busy, setBusy] = useState(false);
  const [dialog, setDialog] = useState<CommandDialog | null>(null);
  const [retry, setRetry] = useState<Attempt | null>(null);
  const [feedback, setFeedback] = useState<Feedback | null>(null);
  const [replacement, setReplacement] = useState<Replacement | null>(null);
  const visibleDialog = dialog && !readFailed ? availableDialog(surface, dialog) : null;
  if (dialog && !visibleDialog) setDialog(null);

  const archive = feedback?.archive;
  const archiveVisible = archive && !readFailed && (busy || correctionVisible(surface, archive.decisionRef));

  async function send(attempt: Attempt) {
    if (active.current) return;
    active.current = true;
    setBusy(true);
    setRetry(null);
    setFeedback(null);
    try {
      const receipt = await sendV2Command(attempt.command, attempt.requestRef);
      if (receipt.outcome === 'rejected') {
        const owner = receipt.code === 'claimed_by_other' ? receipt.pick?.owner?.displayName : null;
        setFeedback({ message: opportunityCommandError(receipt.code), owner: owner ?? undefined });
        if (receipt.code === 'opportunity_command_busy') setRetry(attempt);
        return;
      }
      const queries = ['week', 'detail', 'item-detail'].map(surface => ({ queryKey: ['opportunity', 'v2', surface, domain] }));
      await Promise.all(queries.map(query => client.cancelQueries(query)));
      updateCaches(client, domain, week, receipt);
      setReplacement(receipt.pick?.status === 'withdrawn' ? receipt.backfill : null);
      setDialog(null);
      setFeedback(appliedFeedback(attempt.command, receipt, domain, hideAdminLinks));
      // The reload owns the full list, including the order and any indirect backfills.
      await Promise.all(queries.map(query => client.invalidateQueries(query)));
      setReplacement(null);
    } catch (error) {
      const code = readV2ErrorCode(error);
      const retryable = !(error instanceof ApiError) || error.failure.kind !== 'http'
        || error.failure.status === 503 || code === 'opportunity_command_busy';
      setFeedback({ message: opportunityCommandError(code) });
      if (retryable) setRetry(attempt);
    } finally {
      active.current = false;
      setBusy(false);
    }
  }

  function run(command: OpportunityCommand) {
    if (!active.current && retry === null) void send({ command, requestRef: crypto.randomUUID() });
  }

  const retrySize = visibleDialog ? 'default' : 'compact';
  const notice = <div className={feedback || (retry && !readFailed) ? styles.feedback : undefined}>
    <div ref={visibleDialog ? undefined : announcement} role="status" aria-live="polite" tabIndex={-1}
      className={feedback ? styles.feedbackText : 'v7-sr-only'}>
      {feedback ? <span>{feedback.owner && !readFailed ? `这个机会已由${feedback.owner}领取。` : feedback.message}</span> : null}
      {archiveVisible ? <> <Link to={archive.href}>去评论研究核对归并</Link></> : null}
    </div>
    {retry && !readFailed ? <div className={styles.row}>
      <ActionButton size={retrySize} disabled={busy} onClick={() => void send(retry)}>重试操作</ActionButton>
      <ActionButton size={retrySize} variant="quiet" onClick={() => { setRetry(null); setFeedback(null); }}>关闭重试提示</ActionButton>
    </div> : null}
  </div>;
  // 正常时回执跟随页面工具栏或决策栏；读取失败时页面主体已换成错误区，回执留在错误区上方。
  const slot = visibleDialog || readFailed ? null : notice;

  return <Commands.Provider value={{ blocked: busy || retry !== null, replacement, notice: slot, open: target => {
    if (active.current || retry !== null) return;
    setFeedback(null);
    setDialog(target);
  }, run }}>
    {!visibleDialog && readFailed ? notice : null}
    {children}
    {visibleDialog ? <OpportunityCommandDialog target={visibleDialog} busy={busy} retrying={retry !== null} notice={notice}
      close={() => setDialog(null)} fallback={() => announcement.current} submit={run} /> : null}
  </Commands.Provider>;
}
