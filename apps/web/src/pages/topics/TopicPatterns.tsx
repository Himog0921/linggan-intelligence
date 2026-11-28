import { useState } from 'react';
import { btn } from './topicElements';
import { locatedCitations, number, title } from './topicModel';
import type { ContentPattern, Work } from './types';
import styles from './TopicPatterns.module.css';

const contentTypes: Record<string, string> = {
  practical_guide: '方法指南', checklist: '清单', explanation: '解释说明', personal_story: '亲历故事',
  opinion: '观点表达', case_analysis: '案例分析', interactive_challenge: '互动挑战', question: '提问',
  product_intro: '产品介绍', mixed: '混合类型',
};
const kinds = [['content_type', '内容类型'], ['expression', '表达方式'], ['answer_form', '回答形式']] as const;
const groupPageSize = 5;
const evidencePageSize = 6;

interface PatternEvidence {
  work: Work;
  coreRef: string;
  unitIds: ContentPattern['unitIds'];
  citations: ReturnType<typeof locatedCitations>;
}

interface PatternGroup {
  label: string;
  refs: string[];
  rows: PatternEvidence[];
}

function PatternRow({ group, maximum }: { group: PatternGroup; maximum: number }) {
  const [open, setOpen] = useState(false);
  const [limit, setLimit] = useState(evidencePageSize);
  const { label, refs, rows } = group;
  const count = number(refs.length);
  return (
    <details onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary className={styles.row} aria-label={label + '，' + count + ' 篇，查看依据'}>
        <span className={styles.label} title={label}>{label}</span>
        <span className={styles.bar} aria-hidden="true" style={{ width: (100 * refs.length / maximum) + '%' }} />
        <b>{count}</b>
      </summary>
      {open && (
        <div className={styles.evidence}>
          {btn('查看这些作品', 'subset', refs.join(','), 'lgi-tm-quiet')}
          {rows.slice(0, limit).map(({ work, coreRef, unitIds, citations }, index) => (
            <article key={work.workRef + ':' + index} data-core-ref={coreRef} data-unit-ids={unitIds.join(',')}>
              <h4>{title(work)}</h4>
              {citations.map(({ fragment, localStart, localEnd, fragmentId, start, end }) => {
                const excerpt = Array.from(fragment.text).slice(localStart, localEnd).join('');
                const key = fragmentId + ':' + start + ':' + end;
                return fragment.field === 'core_image_evidence'
                  ? <div key={key}><span className={styles.note}>图片理解依据</span><p>{excerpt}</p></div>
                  : <blockquote key={key}>{excerpt}</blockquote>;
              })}
              {btn(
                citations.some(({ fragment }) => fragment.field === 'core_image_evidence') ? '查看来源' : '核对原文',
                'reader', work.workRef, 'lgi-tm-quiet',
              )}
            </article>
          ))}
          {rows.length > evidencePageSize && (
            <button type="button" className={styles.more}
              onClick={() => setLimit(limit < rows.length ? limit + evidencePageSize : evidencePageSize)}>
              {limit < rows.length ? '显示更多依据' : '收起其余依据'}
            </button>
          )}
        </div>
      )}
    </details>
  );
}

function PatternColumn({ kind, name, works }: { kind: typeof kinds[number][0]; name: string; works: Work[] }) {
  const [limit, setLimit] = useState(groupPageSize);
  const known = new Set<string>();
  const groups = new Map<string, PatternEvidence[]>();
  for (const work of works) {
    const research = work.research;
    const patterns = research?.contentPatterns;
    if (!research?.readable || research.authorSourceState !== 'available' || !patterns) continue;
    for (const item of patterns.items) {
      if (item.kind !== kind || !item.unitIds.length) continue;
      const label = kind === 'content_type' ? contentTypes[item.label] : item.label;
      if (!label) continue;
      const citations = locatedCitations(work, item.evidence);
      if (!citations.length) continue;
      known.add(work.workRef);
      const rows = groups.get(label) ?? [];
      rows.push({ work, coreRef: patterns.coreRef, unitIds: item.unitIds, citations });
      groups.set(label, rows);
    }
  }
  const ranked = [...groups].map(([label, rows]) => ({
    label, rows, refs: [...new Set(rows.map(({ work }) => work.workRef))],
  })).sort((a, b) => b.refs.length - a.refs.length || a.label.localeCompare(b.label, 'zh-CN'));
  const maximum = ranked[0]?.refs.length ?? 1;
  return (
    <section className={styles.column} aria-label={name}>
      <h3>{name}</h3>
      {ranked.slice(0, limit).map((group) => <PatternRow key={group.label} group={group} maximum={maximum} />)}
      {ranked.length === 0 && <p className={styles.note}>暂无可核对的分类</p>}
      {ranked.length > groupPageSize && (
        <button type="button" className={styles.more}
          onClick={() => setLimit(limit < ranked.length ? limit + groupPageSize : groupPageSize)}>
          {limit < ranked.length ? '显示更多分类（' + number(ranked.length - limit) + '）' : '收起其余分类'}
        </button>
      )}
      <p className={styles.note}>已识别 {number(known.size)} / {number(works.length)} 篇 · 未知 {number(works.length - known.size)} 篇</p>
    </section>
  );
}

export function TopicPatterns({ works }: { works: Work[] }) {
  return (
    <div className={styles.columns}>
      {kinds.map(([kind, name]) => <PatternColumn kind={kind} name={name} works={works} key={kind} />)}
    </div>
  );
}
