import { useId, useState } from 'react';
import { useOpportunityCommands } from './commandContext';
import { CorrectionLine, OpportunityBadge, PickActions, PickStatusBadge } from './OpportunityCards';
import type { OpportunityDetail, Rules } from './types';
import { formatClaimOwners, readout, whyBackfill, whyFull } from './why';
import styles from './OpportunityV2Detail.module.css';

export function DetailDecision({ data, domain, unpickedStatus, updating }: {
  data: OpportunityDetail; domain: string; unpickedStatus: string; updating: boolean;
}) {
  const id = useId();
  const [expanded, setExpanded] = useState(false);
  const notice = useOpportunityCommands()?.notice ?? null;
  const { pick, why, rules, angles } = data;
  const facts = whyFull(why, rules);
  const backfill = facts.backfill ?? whyBackfill(pick?.why.backfill ?? null);
  const gapSplit = facts.gap.indexOf('：');
  const showReads = pick !== null && (pick.reads !== null || ['published', 'hit', 'miss'].includes(pick.status));
  return <aside className={styles.decision} aria-label="选题决策" data-expanded={expanded || undefined}>
    <section className={styles.decisionHead} aria-label="状态与操作">
      <p className={styles.row}>
        {pick ? <PickStatusBadge status={pick.status} />
          : <OpportunityBadge tone={unpickedStatus === '已撤回' ? 'warning' : 'unknown'}>{unpickedStatus}</OpportunityBadge>}
        {pick?.backfill ? <OpportunityBadge tone="warning">递补</OpportunityBadge> : null}
        {pick && formatClaimOwners(pick) ? <span>已领取 {formatClaimOwners(pick)}</span> : null}
        {showReads ? <span>阅读 {readout(pick.reads)}</span> : null}
      </p>
      {pick ? <CorrectionLine card={pick} className={styles.correction} /> : null}
      {pick?.actions.some(action => action !== 'undo') ? <PickActions card={pick} domain={domain} /> : null}
      {notice}
      <p className={styles.summary}>{updating ? '正在读取最新读数…' : facts.gap}</p>
      <button type="button" className={styles.expand} aria-expanded={expanded} aria-controls={id}
        onClick={() => setExpanded(!expanded)}>{expanded ? '收起依据' : '展开依据与角度'}</button>
    </section>
    <div id={id} className={styles.decisionBody}>
      <section className={styles.decisionBlock}>
        <h2>{pick ? '为什么选它' : '排名依据'}</h2>
        {updating ? <p className={styles.muted}>正在读取最新读数…</p> : <dl className={styles.reasons}>
          <div><dt>需求</dt><dd>{facts.demand}</dd></div>
          <div><dt>缺口</dt><dd>{gapSplit === -1 ? facts.gap
            : <><strong>{facts.gap.slice(0, gapSplit)}</strong>{facts.gap.slice(gapSplit + 1)}</>}</dd></div>
          <div><dt>可行性</dt><dd>{facts.feasible}</dd></div>
          <div><dt>排名</dt><dd>{facts.rank}<small>排序规则 · {facts.rankRule}</small></dd></div>
          {backfill ? <div><dt>递补</dt><dd>{backfill}</dd></div> : null}
        </dl>}
      </section>
      <section className={styles.decisionBlock}>
        <h2>选定角度</h2>
        {angles.length ? <ol className={styles.angles}>
          {angles.map(angle => <li key={angle.angleRef}>
            {angle.adoptedByDraft ? <OpportunityBadge tone="info">草稿采用</OpportunityBadge> : null}
            <strong>{angle.title}</strong>
            <span>{angle.rationale}</span>
            {angle.citation.tombstone ? <span>引文已撤回</span> : angle.citation.quote !== null ? <q>{angle.citation.quote}</q> : null}
          </li>)}
        </ol> : <p className={styles.muted}>{why.feasible.anglesPending ? '角度校验尚未接入。' : '当前没有选定角度。'}</p>}
      </section>
    </div>
  </aside>;
}
export function DetailMethod({ rules, asOf }: { rules: Rules; asOf: string }) {
  return <details className={styles.fold}>
    <summary>数字怎么算</summary>
    <p>提及人数按评论者去重，只统计已核验问题下的有效评论。近 {rules.recentWindowDays} 天按评论时间计算，缺少平台时间时使用首次入档日期。</p>
    <p>已有内容覆盖已采集作品。{rules.externalHitLikes === null || rules.ownHitReads === null
      ? '该周未记录爆款门槛。'
      : `外部爆款线为 ${readout(rules.externalHitLikes)} 赞，我方爆款线为 ${readout(rules.ownHitReads)} 阅读。`}</p>
    <p>数据截至 {asOf}（上海时间）。每篇作品只采集平台排序靠前的部分评论。评论代表愿意留言的人。提及人数反映讨论热度，判断问题对用户的重要性还要结合其他证据。</p>
  </details>;
}
