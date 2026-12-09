import { useId } from 'react';
import { Link } from 'react-router';
import { ActionButton, type ActionVariant } from '../../../shared/ActionButton';
import actionStyles from '../../../shared/ActionButton.module.css';
import cards from '../OpportunityHome.module.css';
import { useOpportunityCommands } from './commandContext';
import { opportunityDraftLink, opportunityV2Link } from './routes';
import type { PickAction, PickCard, PickStatus, Rules, WeekPage } from './types';
import { opportunityKinds, readout, whyBackfill, whyShort } from './why';
import styles from './OpportunityV2.module.css';

const statusLabels: Record<PickStatus, [string, string?]> = {
  awaiting_claim: ['待领取', 'unknown'], writing: ['写作中', 'info'], published: ['已发布', 'success'],
  hit: ['命中', 'success'], miss: ['未命中'], withdrawn: ['已撤回', 'warning'],
};
const actionLabels: Record<PickAction, [string, ActionVariant]> = {
  claim: ['领取', 'ink'], open_draft: ['打开草稿', 'outline'], mark_wrong: ['标记选错', 'quiet'],
  record_wrong: ['记为选错', 'quiet'], undo: ['撤销', 'quiet'],
};
const withdrawnSource = '来源已撤回';

export function OpportunityBadge({ tone, children }: { tone?: string; children: string }) {
  return <span className={styles.badge} data-tone={tone}>{children}</span>;
}

export function PickStatusBadge({ status }: { status: PickStatus }) {
  const [label, tone] = statusLabels[status];
  return <OpportunityBadge tone={tone}>{label}</OpportunityBadge>;
}

export function PickActions({ card, domain }: { card: PickCard; domain: string }) {
  const commands = useOpportunityCommands();
  if (card.problem === withdrawnSource) return null;
  return <span className={styles.row}>
    {card.actions.map(action => {
      const [label, variant] = actionLabels[action];
      if (action === 'open_draft') {
        const work = card.status === 'withdrawn' ? null : card.draft?.creationWorkRef;
        return work ? <Link key={action} to={opportunityDraftLink(domain, work)}
          className={`${actionStyles.action} ${actionStyles.outline}`} data-action-button="v8" data-lids-component="C09" data-variant="outline">
          <span className={actionStyles.label}>{label}</span>
        </Link> : null;
      }
      if (!commands || (action === 'undo' && !card.correction?.undoable)) return null;
      return <ActionButton key={action} variant={variant} disabled={commands.blocked} onClick={() => {
        if (action === 'claim') commands.run({ type: 'claim', pickRef: card.pickRef });
        else if (action === 'undo') {
          if (card.correction) commands.run({ type: 'undo', decisionRef: card.correction.decisionRef });
        } else commands.open({ type: 'correct', pickRef: card.pickRef, title: card.problem, published: action === 'record_wrong' });
      }}>{label}</ActionButton>;
    })}
  </span>;
}

function OpportunityCard({ card, domain, week, rules }: { card: PickCard; domain: string; week: string; rules: Rules }) {
  const heading = useId();
  const restricted = card.problem === withdrawnSource;
  const replaced = restricted ? null : whyBackfill(card.why.backfill);
  const showReads = card.reads !== null || card.status === 'published' || card.status === 'hit' || card.status === 'miss';
  return <li><article className={`${cards.card} ${styles.card}${restricted ? ` ${styles.withdrawn}` : ''}`} aria-labelledby={heading}>
    <div className={styles.cardHead}>
      <span className={cards.identifier} title={card.rank === null ? '排名未知' : `本周排名第 ${card.rank} 名`}>{card.rank === null ? '—' : String(card.rank).padStart(2, '0')}</span>
      <span className={styles.kind}>{card.kind === null ? '—' : opportunityKinds[card.kind]}</span>
      <span className={styles.tags}>
        {!restricted && card.backfill ? <OpportunityBadge tone="warning">递补</OpportunityBadge> : null}
        {restricted ? null : <PickStatusBadge status={card.status} />}
      </span>
    </div>
    <h3 className={styles.cardTitle} id={heading}>{restricted ? card.problem
      : <Link className={cards.cardLink} to={opportunityV2Link(domain, week, card.problemRef)}>{card.problem}</Link>}</h3>
    <p className={styles.cardNums}>
      <span><b>{readout(card.total)}</b>累计提及</span>
      <span><b>{card.recentNew === null ? '—' : `+${readout(card.recentNew)}`}</b>近 {rules.recentWindowDays} 天</span>
      {!restricted && card.sampleSmall === true ? <OpportunityBadge tone="warning">样本少</OpportunityBadge> : null}
    </p>
    <p className={styles.cardWhy}>{restricted ? '保留本周入选名额。' : whyShort(card.why, rules)}</p>
    {replaced ? <p className={styles.replaced}>{replaced}</p> : null}
    {!restricted ? <div className={styles.cardActions}>
      <span className={styles.owner}>{card.owner?.displayName ?? '—'}{showReads ? ` · 阅读 ${readout(card.reads)}` : ''}</span>
      <PickActions card={card} domain={domain} />
    </div> : null}
  </article></li>;
}

export function OpportunityCards({ page, picks, week, showReplacement }: { page: WeekPage; picks: PickCard[]; week: string; showReplacement: boolean }) {
  const replacement = useOpportunityCommands()?.replacement;
  const loadingReplacement = showReplacement && replacement && !page.picks.some(card => card.pickRef === replacement.pickRef);
  return <ul className={styles.cards} aria-label="本周入选">
    {picks.map(card => <OpportunityCard key={card.pickRef} card={card} rules={page.rules} domain={page.domain.domainRef} week={week} />)}
    {loadingReplacement ? <li><article className={`${cards.card} ${styles.card}`}>
      <div className={styles.cardHead}>
        <span className={cards.identifier}>{readout(replacement.rank)}</span>
        <OpportunityBadge tone="warning">递补</OpportunityBadge>
      </div>
      <h3 className={styles.cardTitle}>{replacement.problem === withdrawnSource ? replacement.problem
        : <Link className={cards.cardLink} to={opportunityV2Link(page.domain.domainRef, week, replacement.problemRef)}>{replacement.problem}</Link>}</h3>
    </article></li> : null}
  </ul>;
}

export function OpportunityPastWeek({ page, week }: { page: WeekPage; week: string }) {
  return <div className={styles.scroll}>
    <table className={styles.table} aria-label="往期入选">
      <thead><tr><th scope="col">问题</th><th scope="col">机会类型</th><th scope="col">负责运营</th><th scope="col">结果</th><th scope="col" className={styles.num}>阅读</th></tr></thead>
      <tbody>{page.picks.map(card => <tr key={card.pickRef}>
        <td>{card.problem === withdrawnSource ? card.problem : <Link to={opportunityV2Link(page.domain.domainRef, week, card.problemRef)}>{card.problem}</Link>}</td>
        <td>{card.kind === null ? '—' : opportunityKinds[card.kind]}</td>
        <td>{card.problem === withdrawnSource ? '—' : card.owner?.displayName ?? '—'}</td>
        <td>{card.problem === withdrawnSource ? <OpportunityBadge tone="unknown">来源已撤回</OpportunityBadge> : <PickStatusBadge status={card.status} />}</td>
        <td className={styles.num}>{readout(card.reads)}</td>
      </tr>)}</tbody>
    </table>
  </div>;
}

const ineligibleReasons = {
  cooling_down: '冷却中', guardrail_blocked: '草稿被内容护栏拦下', no_valid_angle: '没有合格角度',
  no_live_voice: '没有未撤回原声', handed_to_reuse: '已移交复用',
};

export function OpportunityQueue({ page, week }: { page: WeekPage; week: string }) {
  return <details className={cards.silent}>
    <summary>没有入选的问题：候补 {readout(page.queue.length)} 个，不符合资格 {readout(page.ineligibleTotal)} 个</summary>
    <div className={styles.scroll}>
      <table className={styles.table} aria-label="候补与不符合资格的问题">
        <thead><tr><th scope="col" className={styles.num}>排名</th><th scope="col">问题</th><th scope="col">状态</th><th scope="col" className={styles.num}>累计提及</th></tr></thead>
        <tbody>
          {page.queue.map(item => <tr key={item.problemRef}>
            <td className={styles.num}>{readout(item.rank)}</td>
            <td><Link to={opportunityV2Link(page.domain.domainRef, week, item.problemRef)}>{item.problem}</Link></td>
            <td>{item.nextBackfill ? '自动递补下一个' : '候补'}</td>
            <td className={styles.num}>{readout(item.total)}</td>
          </tr>)}
          {!page.queue.length ? <tr><td /><td colSpan={3}>当前没有候补。</td></tr> : null}
          {page.ineligible.map(item => <tr key={item.problemRef}>
            <td className={styles.num}>—</td><td>{item.problem}</td>
            <td colSpan={2}>{ineligibleReasons[item.reason]}{item.until === null ? '' : ` · 至 ${item.until}`}</td>
          </tr>)}
        </tbody>
      </table>
    </div>
    {page.ineligibleTotal > page.ineligible.length ? <p className={styles.note}>不符合资格列表显示前 {readout(page.ineligible.length)} 条。</p> : null}
  </details>;
}
