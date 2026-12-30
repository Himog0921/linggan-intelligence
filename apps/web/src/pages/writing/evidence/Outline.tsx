import { Highlights } from '../library/Highlights';
import { useState } from 'react';
import { ActionButton } from '../../../shared/ActionButton';
import { WritingDialog } from '../WritingDialogs';
import { useEvidence } from './context';
import { intent, rankEvidence, type Binding, type EvidenceItem } from './model';
import styles from './Evidence.module.css';

type Row = {
  paragraphId: string;
  text: string;
  pool: string[];
  count: number;
  skip: boolean;
  fixed: boolean;
};

function match(items: EvidenceItem[], queries: Record<string, string>, title: string) {
  const used = new Set<string>();
  const rows: Row[] = [];
  let previous = '';
  for (const [paragraphId, query] of Object.entries(queries)) {
    const lines = query.split(/\n|[，,；;]\s*(?=举|写两个|给出|中间|(?:然后|再|最后)(?=写|举|补|给出|用|反问)|结尾|开头|补一个|反问)/);
    for (const text of lines.map(line => line.trim()).filter(Boolean)) {
      const count = /两[户位种个条家]|2个/.test(text) ? 2 : 1;
      const topic = [title, previous.slice(-40), text].join(' ');
      const pool = rankEvidence(items, intent(text), topic).filter(item => {
        if (/原因|导致|证明/.test(text)) return /因为|由于|原来是|原因是/.test(item.text);
        return true;
      }).map(item => item.id);
      const fresh = pool.filter(id => !used.has(id));
      const ordered = [...fresh, ...pool.filter(id => used.has(id))];
      const skip = !fresh.length;
      if (!skip) ordered.slice(0, count).forEach(id => used.add(id));
      rows.push({ paragraphId, text, count, pool: ordered, skip, fixed: false });
      previous = text;
    }
  }
  return rows;
}

export function Outline({ onApply, onClose }: { onApply: (bindings: Binding[]) => void; onClose: () => void }) {
  const { draft, paragraphs, library, notes, fields } = useEvidence();
  const [original] = useState(paragraphs);
  const [queries, setQueries] = useState(() => Object.fromEntries(paragraphs.map(p => [p.id, p.text])));
  const [rows, setRows] = useState<Row[] | null>(null);
  const stale = original.length !== paragraphs.length || original.some((p, i) => p.id !== paragraphs[i]?.id || p.text !== paragraphs[i]?.text);
  const sources = new Map(library.items.map(item => [item.id, item]));
  const numbers = new Map(draft.document.paragraphs.map((p, index) => [p.id, index + 1]));
  const bindings = rows?.flatMap(row => row.skip ? [] : row.pool.slice(0, row.count).flatMap(sourceId =>
    sources.has(sourceId) && !notes.some(n => n.paragraphId === row.paragraphId && n.sourceId === sourceId)
      ? [{ paragraphId: row.paragraphId, sourceId }] : [])) ?? [];
  function change(index: number, patch: Partial<Row>) {
    setRows(list => list && list.map((row, i) => i === index ? { ...row, ...patch } : row));
  }
  return <WritingDialog title="给粗纲配证据" onClose={onClose}>
    {library.readerError && <p role="status" className={styles.hint}>{library.readerError}仍可匹配已读到的原话。</p>}
    {stale ? <p role="status">正文或可见范围已变化，请关闭后重新匹配。</p> :
      !paragraphs.length ? <p>先在正文写下粗纲，每段一个想法。</p> : !rows ? <>
        <p className={styles.hint}>每段可写多行检索意图。这里的调整只用于匹配，保留原稿和原有分段。</p>
        {paragraphs.map(p => <label className={styles.query} key={p.id}>第 {numbers.get(p.id)} 段
          <textarea rows={2} value={queries[p.id]} onFocus={() => fields.current.get(p.id)?.scrollIntoView?.({ block: 'center' })} onChange={event => setQueries({ ...queries, [p.id]: event.target.value })}
            placeholder="想补一个现场，还是找一条反例？" />
        </label>)}
        <ActionButton variant="primary" disabled={!Object.values(queries).some(s => s.trim()) || library.readerLoading}
          onClick={() => setRows(match(library.items, queries, draft.title))}>{library.readerLoading ? '正在查找原话…' : '匹配原话'}</ActionButton>
      </> : <>
        <p className={styles.hint}>只添加旁注，原话不会混入文案。重复的出处默认跳过。</p>
        {rows.map((row, index) => <article key={index} className={styles.entry}>
          <div className={styles.head}>
            <small>第 {numbers.get(row.paragraphId)} 段 · {intent(row.text)}</small>
            <div className={styles.actions}>
              {row.pool.length > row.count && <ActionButton variant="quiet" size="compact" disabled={row.fixed || row.skip}
                onClick={() => change(index, { pool: [...row.pool.slice(1), row.pool[0]!] })}>换一条</ActionButton>}
              {row.pool.length > 0 && <>
                <ActionButton variant="quiet" size="compact" aria-pressed={row.fixed} disabled={row.skip}
                  onClick={() => change(index, { fixed: !row.fixed })}>{row.fixed ? '已固定' : '固定'}</ActionButton>
                <ActionButton variant="quiet" size="compact" onClick={() => change(index, { skip: !row.skip })}>{row.skip ? '恢复' : '跳过'}</ActionButton>
              </>}
            </div>
          </div>
          <strong>{row.text}</strong>
          {row.pool.slice(0, row.count).map(id => {
            const source = sources.get(id);
            return source ? <div className={styles.detail} key={id} data-skip={row.skip}>
              <blockquote><Highlights text={source.text} marks={['时间数字', '动作转折', '追问']} /></blockquote>
              <details><summary>{source.label} · {source.title}</summary>
                <p>{source.context || '没有更多可读的上下文。'}</p>
              </details>
            </div> : <p key={id} className={styles.hint}>出处当前不可用，本条不会采用。</p>;
          })}
          {row.pool.length < row.count && <p className={styles.hint}>{/为什么|原因|导致|证明/.test(row.text) ?
            '原因没有查实，保留为待问的问题。' : '缺少可核对的原话，先留空。'}</p>}
          {row.count === 2 && row.pool.length >= 2 && <p className={styles.hint}>仅凭两条留言，无法确认来自两个家庭。</p>}
        </article>)}
        <div className={styles.head}>
          <ActionButton variant="quiet" onClick={() => setRows(null)}>调整粗纲</ActionButton>
          <ActionButton variant="primary" disabled={!bindings.length} onClick={() => onApply(bindings)}>采用所选证据</ActionButton>
        </div>
      </>}
  </WritingDialog>;
}
