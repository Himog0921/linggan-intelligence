import { useId } from 'react';
import { Link } from 'react-router';
import { ActionButton, type ActionVariant } from '../../../shared/ActionButton';
import { actionClassName } from '../../../shared/actionClassName';
import actionStyles from '../../../shared/ActionButton.module.css';
import { formatCountBoundary } from '../../../shared/formatting';
import cards from '../OpportunityHome.module.css';
import { useOpportunityCommands } from './commandContext';
import { opportunityDraftLink, opportunityV2Link } from './routes';
import type { PickAction, PickCard, PickStatus, Rules, WeekPage } from './types';
import {
  cardSourceKind,
  cardSourceRef,
  correctionReasons,
  formatClaimOwners,
  formatPercent,
  metaBool,
  metaNumber,
  metaString,
  opportunityKinds,
  readout,
  sourceKindLabels,
  sourceKindShortLabels,
  sourceKindTones,
  whyBackfill,
  whyShort,
} from './why';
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

/** 已记为选错的说明行；撤销跟在说明后面，用户知道撤销的是哪一条纠正。 */
export function CorrectionLine({ card, className }: { card: PickCard; className?: string }) {
  const commands = useOpportunityCommands();
  const correction = card.correction;
  if (!correction || card.problem === withdrawnSource) return null;
  return <p className={className ?? styles.correction}>
    <span>已记为选错 · {correctionReasons[correction.reason]}</span>
    {correction.undoable && card.actions.includes('undo') && commands ? <ActionButton size="compact" variant="quiet" disabled={commands.blocked}
      onClick={() => commands.run({ type: 'undo', decisionRef: correction.decisionRef })}>撤销</ActionButton> : null}
  </p>;
}

/** 卡片与决策栏共用的动作组：紧凑尺寸；撤销由 CorrectionLine 承载。 */
export function PickActions({ card, domain }: { card: PickCard; domain: string }) {
  const commands = useOpportunityCommands();
  if (card.problem === withdrawnSource) return null;
  const actions = card.actions.filter(action => action !== 'undo');
  if (!actions.length) return null;
  return <span className={styles.row}>
    {actions.map(action => {
      const [label, variant] = actionLabels[action];
      if (action === 'open_draft') {
        const work = card.status === 'withdrawn' ? null : card.draft?.creationWorkRef;
        return work ? <Link key={action} to={opportunityDraftLink(domain, work)}
          className={actionClassName('outline', 'compact')} data-action-button="v8" data-lids-component="C09" data-variant="outline" data-size="compact">
          <span className={actionStyles.label}>{label}</span>
        </Link> : null;
      }
      if (!commands) return null;
      return <ActionButton key={action} size="compact" variant={variant} disabled={commands.blocked} onClick={() => {
        if (action === 'claim') commands.run({ type: 'claim', pickRef: card.pickRef });
        else commands.open({ type: 'correct', pickRef: card.pickRef, title: card.problem, published: action === 'record_wrong' });
      }}>{label}</ActionButton>;
    })}
  </span>;
}

function CardMetrics({ card, rules, restricted }: { card: PickCard; rules: Rules; restricted: boolean }) {
  const source = cardSourceKind(card);
  const meta = card.sourceMeta;
  if (source === 'own_hit') {
    const views = formatCountBoundary(metaNumber(meta, 'views') ?? card.reads);
    const ctr = metaNumber(meta, 'coverClickRate');
    return <p className={styles.cardNums}>
      <span><b title={views.exact ?? undefined}>{views.display}</b>浏览量</span>
      <span><b>{formatPercent(ctr)}</b>封面点击率</span>
    </p>;
  }
  if (source === 'external_hit') {
    const likes = formatCountBoundary(metaNumber(meta, 'likes'));
    const comments = formatCountBoundary(metaNumber(meta, 'comments'));
    const hasUnderstanding = metaBool(meta, 'hasUnderstanding');
    return <p className={styles.cardNums}>
      <span><b title={likes.exact ?? undefined}>{likes.display}</b>点赞</span>
      <span><b title={comments.exact ?? undefined}>{comments.display}</b>评论</span>
      {!restricted && hasUnderstanding ? <OpportunityBadge tone="info">L1 理解</OpportunityBadge> : null}
    </p>;
  }
  if (source === 'manual_seed') {
    const priorityWeek = restricted ? null : metaString(meta, 'priorityWeek');
    return <p className={styles.cardNums}>
      <span><b>{restricted ? '—' : (priorityWeek ?? '待排期')}</b>优先周次</span>
    </p>;
  }
  return <p className={styles.cardNums}>
    <span><b>{readout(card.total)}</b>累计提及</span>
    <span><b>{card.recentNew === null ? '—' : `+${readout(card.recentNew)}`}</b>近 {rules.recentWindowDays} 天</span>
    {!restricted && card.sampleSmall === true ? <OpportunityBadge tone="warning">样本少</OpportunityBadge> : null}
  </p>;
}

function OpportunityCard({ card, domain, week, rules }: { card: PickCard; domain: string; week: string; rules: Rules }) {
  const heading = useId();
  const restricted = card.problem === withdrawnSource;
  const source = cardSourceKind(card);
  const sourceRef = cardSourceRef(card);
  const replaced = restricted ? null : whyBackfill(card.why.backfill);
  const showReads = source === 'comment_problem'
    ? (card.reads !== null || card.status === 'published' || card.status === 'hit' || card.status === 'miss')
    : (card.status === 'published' || card.status === 'hit' || card.status === 'miss');
  const ownersText = formatClaimOwners(card);
  const meta = [ownersText, showReads ? `阅读 ${readout(card.reads)}` : null].filter(Boolean).join(' · ');
  return <li><article className={`${cards.card} ${styles.card}${restricted ? ` ${styles.withdrawn}` : ''}`} aria-labelledby={heading}>
    <div className={styles.cardHead}>
      <span className={cards.identifier} title={card.rank === null ? '排名未知' : `本周排名第 ${card.rank} 名`}>{card.rank === null ? '—' : String(card.rank).padStart(2, '0')}</span>
      <OpportunityBadge tone={sourceKindTones[source]}>{sourceKindLabels[source]}</OpportunityBadge>
      {source === 'comment_problem' && card.kind !== null ? <span className={styles.kind}>{opportunityKinds[card.kind]}</span> : null}
      <span className={styles.tags}>
        {!restricted && source === 'manual_seed' && metaBool(card.sourceMeta, 'extraSeat')
          ? <OpportunityBadge tone="warning">额外名额</OpportunityBadge> : null}
        {!restricted && card.fallbackFrom ? <OpportunityBadge tone="unknown">{`替补 ${sourceKindShortLabels[card.fallbackFrom]} 缺口`}</OpportunityBadge> : null}
        {!restricted && card.backfill ? <OpportunityBadge tone="warning">递补</OpportunityBadge> : null}
        {restricted ? null : <PickStatusBadge status={card.status} />}
      </span>
    </div>
    <h3 className={styles.cardTitle} id={heading}>{restricted ? card.problem
      : <Link className={cards.cardLink} to={opportunityV2Link(domain, week, sourceRef, source)}>{card.problem}</Link>}</h3>
    <CardMetrics card={card} rules={rules} restricted={restricted} />
    <p className={styles.cardWhy}>{restricted ? '保留本周入选名额。' : whyShort(card.why, rules, card)}</p>
    {replaced ? <p className={styles.replaced}>{replaced}</p> : null}
    {restricted ? null : <div className={styles.cardFoot}>
      <CorrectionLine card={card} />
      {meta ? <p className={styles.owner}>{meta}</p> : null}
      <PickActions card={card} domain={domain} />
    </div>}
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
        : <Link className={cards.cardLink} to={opportunityV2Link(page.domain.domainRef, week, replacement.sourceRef ?? replacement.problemRef, replacement.sourceKind)}>{replacement.problem}</Link>}</h3>
    </article></li> : null}
  </ul>;
}

export function OpportunityPastWeek({ page, week }: { page: WeekPage; week: string }) {
  return <div className={styles.scroll}>
    <table className={styles.table} aria-label="往期入选">
      <thead><tr><th scope="col">选题</th><th scope="col">来源</th><th scope="col">机会类型</th><th scope="col">负责运营</th><th scope="col">结果</th><th scope="col" className={styles.num}>阅读</th></tr></thead>
      <tbody>{page.picks.map(card => {
        const source = cardSourceKind(card);
        const sourceRef = cardSourceRef(card);
        return <tr key={card.pickRef}>
          <td>{card.problem === withdrawnSource ? card.problem : <Link to={opportunityV2Link(page.domain.domainRef, week, sourceRef, source)}>{card.problem}</Link>}</td>
          <td><OpportunityBadge tone={sourceKindTones[source]}>{sourceKindLabels[source]}</OpportunityBadge>
            {source === 'manual_seed' && metaBool(card.sourceMeta, 'extraSeat') ? ' · 额外名额' : null}</td>
          <td>{card.kind === null ? '—' : opportunityKinds[card.kind]}</td>
          <td>{card.problem === withdrawnSource ? '—' : formatClaimOwners(card) ?? '—'}</td>
          <td>{card.problem === withdrawnSource ? <OpportunityBadge tone="unknown">来源已撤回</OpportunityBadge> : <PickStatusBadge status={card.status} />}</td>
          <td className={styles.num}>{readout(card.reads)}</td>
        </tr>;
      })}</tbody>
    </table>
  </div>;
}

const monthDayFormat = new Intl.DateTimeFormat('zh-CN', { timeZone: 'Asia/Shanghai', month: 'long', day: 'numeric' });
/** 日期统一写成“12月28日”；无法识别时原样显示。 */
function monthDay(value: string): string {
  const time = Date.parse(`${value}T00:00:00+08:00`);
  return Number.isFinite(time) ? monthDayFormat.format(time) : value;
}

const ineligibleReasons: Record<string, string> = {
  cooling_down: '冷却中', guardrail_blocked: '草稿被内容护栏拦下', no_valid_angle: '没有合格角度',
  no_live_voice: '没有未撤回原声', handed_to_reuse: '已移交复用',
  below_threshold: '未达爆款门槛', no_readable_material: '缺少可读正文或标题',
};

function queueMetricText(item: WeekPage['queue'][number]): string {
  const source = item.sourceKind ?? 'comment_problem';
  if (source === 'own_hit') {
    const views = metaNumber(item.sourceMeta, 'views');
    return views === null ? '—' : `浏览 ${formatCountBoundary(views).display}`;
  }
  if (source === 'external_hit') {
    const likes = metaNumber(item.sourceMeta, 'likes');
    return likes === null ? '—' : `${formatCountBoundary(likes).display} 赞`;
  }
  if (source === 'manual_seed') {
    return metaString(item.sourceMeta, 'priorityWeek') ?? '待排期';
  }
  return readout(item.total);
}

export function OpportunityQueue({ page, week }: { page: WeekPage; week: string }) {
  return <details className={cards.silent}>
    <summary>没有入选的问题：候补 {readout(page.queue.length)} 个，不符合资格 {readout(page.ineligibleTotal)} 个</summary>
    <div className={styles.scroll}>
      <table className={styles.table} aria-label="候补与不符合资格的问题">
        <thead><tr><th scope="col" className={styles.num}>排名</th><th scope="col">来源</th><th scope="col">选题</th><th scope="col">状态</th><th scope="col" className={styles.num}>指标</th></tr></thead>
        <tbody>
          {page.queue.map(item => {
            const source = item.sourceKind ?? 'comment_problem';
            const sourceRef = item.sourceRef ?? item.problemRef;
            return <tr key={`${source}:${sourceRef}`}>
              <td className={styles.num}>{readout(item.rank)}</td>
              <td><OpportunityBadge tone={sourceKindTones[source]}>{sourceKindLabels[source]}</OpportunityBadge></td>
              <td><Link to={opportunityV2Link(page.domain.domainRef, week, sourceRef, source)}>{item.problem}</Link></td>
              <td>{item.nextBackfill ? '自动递补下一个' : '候补'}</td>
              <td className={styles.num}>{queueMetricText(item)}</td>
            </tr>;
          })}
          {!page.queue.length ? <tr><td /><td colSpan={4}>当前没有候补。</td></tr> : null}
          {page.ineligible.map(item => {
            const source = item.sourceKind ?? 'comment_problem';
            const sourceRef = item.sourceRef ?? item.problemRef;
            return <tr key={`ineligible:${source}:${sourceRef}`}>
              <td className={styles.num}>—</td>
              <td><OpportunityBadge tone={sourceKindTones[source]}>{sourceKindLabels[source]}</OpportunityBadge></td>
              <td>{item.problem}</td>
              <td colSpan={2}>{ineligibleReasons[item.reason] ?? item.reason}{item.until === null ? '' : ` · 至 ${monthDay(item.until)}`}</td>
            </tr>;
          })}
        </tbody>
      </table>
    </div>
    {page.ineligibleTotal > page.ineligible.length ? <p className={styles.tableNote}>不符合资格的问题只列出前 {readout(page.ineligible.length)} 个。</p> : null}
  </details>;
}
