import { useRef, useState, type ReactNode } from 'react';
import { useQueryClient, type QueryClient } from '@tanstack/react-query';
import { Link } from 'react-router';
import { COMMENTS_PATH } from '../../../app/pages';
import { ActionButton } from '../../../shared/ActionButton';
import { ApiError } from '../../../shared/api';
import { opportunityCommandError, readV2ErrorCode, sendV2Command } from './api';
import { Commands, type Replacement } from './commandContext';
import { OpportunityCommandDialog, type CommandDialog } from './OpportunityCommandDialog';
import type { CommandReceipt, OpportunityCommand, OpportunityDetail, WeekPage } from './types';
import styles from './OpportunityV2.module.css';

type Attempt = { command: OpportunityCommand; requestRef: string };
type Feedback = { message: string; archive?: string };
function appliedFeedback(command: OpportunityCommand, receipt: CommandReceipt, domain: string): Feedback {
  switch (command.type) {
    case 'claim': return { message: receipt.code === 'already_claimed_by_you' ? '这张机会卡已由你领取。' : '已领取。' };
    case 'undo': return { message: '已撤销纠正。' };
    case 'dispute': return { message: receipt.effectiveWeek ? `已提交判错，下周一起生效（${receipt.effectiveWeek}）。` : '已提交判错。' };
    case 'correct': {
      const pick = receipt.pick;
      const message = receipt.shortfall ? '已标记选错。候补已用完，本周少 1 个。'
        : receipt.backfill !== null ? '已标记选错，候补已递补。'
          : pick?.status === 'withdrawn' ? '已标记选错。' : '已提交纠正。';
      if (command.reason !== 'wrong_merge' || !pick || pick.problem === '来源已撤回') return { message };
      const query = new URLSearchParams({ domain, view: 'problems', detail: 'problem', problemRef: pick.problemRef });
      return { message, archive: `${COMMENTS_PATH}?${query}` };
    }
  }
}

function updateCaches(client: QueryClient, domain: string, week: string, command: OpportunityCommand, receipt: CommandReceipt) {
  const { pick, backfill } = receipt;
  if (!pick) return;
  client.setQueriesData<WeekPage>({ queryKey: ['opportunity', 'v2', 'week', domain] }, page => {
    if (!page || page.week.week !== week) return page;
    const known = page.picks.some(item => item.pickRef === pick.pickRef);
    const picks = page.picks
      .filter(item => !(command.type === 'undo' && item.why.backfill?.replacedPickRef === pick.pickRef))
      .flatMap(item => item.pickRef !== pick.pickRef ? [item] : pick.status === 'withdrawn' ? [] : [pick]);
    if (!known && command.type === 'undo' && pick.status !== 'withdrawn') {
      const next = picks.findIndex(item => item.rank !== null && pick.rank !== null && item.rank > pick.rank);
      picks.splice(next < 0 ? picks.length : next, 0, pick);
    }
    return { ...page, picks, queue: page.queue.filter(item => item.problemRef !== backfill?.problemRef) };
  });
  client.setQueriesData<OpportunityDetail>({ queryKey: ['opportunity', 'v2', 'detail', domain] }, data => {
    if (!data || data.week !== week || data.pick?.pickRef !== pick.pickRef) return data;
    return { ...data, pick };
  });
}

export function OpportunityCommands({ domain, week, children }: { domain: string; week: string; children: ReactNode }) {
  const client = useQueryClient();
  const active = useRef(false);
  const announcement = useRef<HTMLDivElement>(null);
  const [busy, setBusy] = useState(false);
  const [dialog, setDialog] = useState<CommandDialog | null>(null);
  const [retry, setRetry] = useState<Attempt | null>(null);
  const [feedback, setFeedback] = useState<Feedback | null>(null);
  const [replacement, setReplacement] = useState<Replacement | null>(null);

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
        setFeedback({ message: owner ? `这个机会已由${owner}领取。` : opportunityCommandError(receipt.code) });
        if (receipt.code === 'opportunity_command_busy') setRetry(attempt);
        return;
      }
      const queries = ['week', 'detail'].map(surface => ({ queryKey: ['opportunity', 'v2', surface, domain] }));
      await Promise.all(queries.map(query => client.cancelQueries(query)));
      updateCaches(client, domain, week, attempt.command, receipt);
      setReplacement(receipt.pick?.status === 'withdrawn' ? receipt.backfill : null);
      setDialog(null);
      setFeedback(appliedFeedback(attempt.command, receipt, domain));
      void Promise.all(queries.map(query => client.invalidateQueries(query, { throwOnError: true })))
        .then(() => setReplacement(current => current?.pickRef === receipt.backfill?.pickRef ? null : current), () => undefined);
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

  const notice = <><div ref={dialog ? undefined : announcement} role="status" aria-live="polite" tabIndex={-1}
    className={feedback ? undefined : 'v7-sr-only'}>
    {feedback ? <span>{feedback.message}</span> : null}
    {feedback?.archive ? <> <Link to={feedback.archive}>去评论研究核对归并</Link></> : null}
  </div>
    {retry ? <div className={styles.row}>
      <ActionButton disabled={busy} onClick={() => void send(retry)}>重试操作</ActionButton>
      <ActionButton variant="quiet" onClick={() => { setRetry(null); setFeedback(null); }}>关闭重试提示</ActionButton>
    </div> : null}</>;

  return <Commands.Provider value={{ blocked: busy || retry !== null, replacement, open: target => {
    if (active.current || retry !== null) return;
    setFeedback(null);
    setDialog(target);
  }, run }}>
    {dialog ? null : notice}
    {children}
    {dialog ? <OpportunityCommandDialog target={dialog} busy={busy} retrying={retry !== null} notice={notice}
      close={() => setDialog(null)} fallback={() => announcement.current} submit={run} /> : null}
  </Commands.Provider>;
}
