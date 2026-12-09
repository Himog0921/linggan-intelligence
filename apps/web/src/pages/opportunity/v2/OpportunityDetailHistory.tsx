import { ActionButton } from '../../../shared/ActionButton';
import { useOpportunityCommands } from './commandContext';
import { EmptyState } from '../../../shared/EmptyState';
import { OpportunityBadge, PickStatusBadge } from './OpportunityCards';
import type { AnswerStatus, OpportunityDetail } from './types';
import { correctionReasons, readout } from './why';
import styles from './OpportunityV2Detail.module.css';

const answers: Record<AnswerStatus, [string, string?]> = {
  direct: ['直接回答', 'success'], partial: ['部分回答', 'info'], not_applicable: ['不适用'],
  unmatched: ['没有回答'], unknown: ['未判断', 'unknown'],
};

export function AnswerBadge({ status }: { status: AnswerStatus | null }) {
  const [label, tone] = answers[status ?? 'unknown'];
  return <OpportunityBadge tone={tone}>{label}</OpportunityBadge>;
}

export function ExistingPanel({ existing, problemRef }: { existing: OpportunityDetail['existing']; problemRef: string }) {
  const commands = useOpportunityCommands();
  const { external, own } = existing;
  return <>
    <h2 className={styles.subhead}>外部回答</h2>
    {external === null ? <p className={styles.notice}>外部回答尚未接入。</p>
      : external.length ? <div className={styles.scroll} role="region" aria-label="外部回答表格" tabIndex={0}>
        <table className={styles.table} aria-label="外部回答">
          <thead><tr><th scope="col">作品与回答片段</th><th scope="col">作者</th><th scope="col" className={styles.num}>点赞</th><th scope="col">判断</th></tr></thead>
          <tbody>{external.map(work => <tr key={work.workRef}>
            <td><strong>{work.title ?? '—'}</strong>{work.excerpt === null ? null : <q className={styles.excerpt}>{work.excerpt}</q>}</td>
            <td>{work.author.name ?? '—'}</td><td className={styles.num}>{readout(work.likes)}</td>
            <td><AnswerBadge status={work.status} /><span className={styles.meta}>{work.source === 'ai' ? 'AI 判断' : '人工确认'}</span>
              {work.disputable && commands ? <ActionButton variant="quiet" disabled={commands.blocked}
                onClick={() => commands.open({ type: 'dispute', problemRef, workRef: work.workRef, title: work.title ?? '这篇作品' })}>判错了</ActionButton> : null}</td>
          </tr>)}</tbody>
        </table>
      </div> : <p className={styles.notice}>已采集作品中暂无外部回答。</p>}
    <h2 className={styles.subhead}>我方相关笔记</h2>
    {own === null ? <p className={styles.notice}>我方相关笔记尚未接入。</p>
      : own.length ? <div className={styles.scroll} role="region" aria-label="我方相关笔记表格" tabIndex={0}>
        <table className={styles.table} aria-label="我方相关笔记">
          <thead><tr><th scope="col">笔记</th><th scope="col">发布周次</th><th scope="col" className={styles.num}>阅读</th></tr></thead>
          <tbody>{own.map(note => <tr key={note.publicationRef}>
            <td>{note.title ?? '—'}</td><td>{note.week ?? '—'}</td><td className={styles.num}>{readout(note.reads)}</td>
          </tr>)}</tbody>
        </table>
      </div> : <p className={styles.notice}>暂无我方相关笔记。</p>}
  </>;
}

export function HistoryPanel({ history }: { history: OpportunityDetail['history'] }) {
  if (!history.length) return <EmptyState title="暂无入选记录。" />;
  return <div className={styles.scroll} role="region" aria-label="入选历史表格" tabIndex={0}>
    <table className={styles.table} aria-label="入选历史">
      <thead><tr><th scope="col">周次</th><th scope="col">结果</th><th scope="col" className={styles.num}>阅读</th><th scope="col">纠正记录</th></tr></thead>
      <tbody>{history.map(item => <tr key={item.pickRef}>
        <td><time dateTime={item.week}>{item.weekLabel}</time></td>
        <td><PickStatusBadge status={item.status} /></td><td className={styles.num}>{readout(item.reads)}</td>
        <td>{item.corrections.length ? <ul className={styles.corrections}>
          {item.corrections.map(event => <li key={event.decisionRef}>
            {event.kind === 'marked_wrong' ? '标记选错' : '记为选错'}（{correctionReasons[event.reason]}）{event.undone ? ' · 已撤销' : ''}
          </li>)}
        </ul> : '—'}</td>
      </tr>)}</tbody>
    </table>
  </div>;
}
