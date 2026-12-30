import { useEffect, useState, type ReactNode } from 'react';
import { ActionButton } from '../../../shared/ActionButton';
import { formatCountBoundary } from '../../../shared/formatting';
import { inspectDraft, type DraftLine, type ReviewFinding } from './inspectDraft';
import styles from './ReviewPanel.module.css';

interface ReviewPanelProps {
  lines: readonly DraftLine[];
  onLocate: (anchor: string) => void;
  onClose: () => void;
  textOnly?: boolean;
  reference?: (finding: ReviewFinding) => ReactNode;
}

function count(n: number) {
  return formatCountBoundary(n).display;
}

function location(lines: readonly DraftLine[], anchor: string) {
  const kind = lines.find(line => line.id === anchor)?.kind;
  if (!kind) return undefined;
  if (kind === 'title') return '标题';
  if (kind === 'cover') return anchor === 'cover-details' ? '封面图文' : '封面';
  const index = lines.filter(line => line.kind === kind).findIndex(line => line.id === anchor);
  return kind === 'page' ? '内页 ' + count(index + 1) : '第 ' + count(index + 1) + ' 段';
}

function sameIssue(a: ReviewFinding, b: ReviewFinding) {
  return a.code === b.code && a.anchor === b.anchor;
}

function review(lines: readonly DraftLine[]) {
  const readable = lines.some(line => (line.kind === 'body' || line.kind === 'page') && line.text.trim());
  return { readable, lines, findings: readable ? inspectDraft(lines) : [] };
}

export function ReviewPanel({ lines, onLocate, onClose, reference, textOnly = false }: ReviewPanelProps) {
  const [result, setResult] = useState(() => review(lines));
  const [previous, setPrevious] = useState<ReviewFinding[]>();
  const [skipped, setSkipped] = useState<ReviewFinding[]>([]);
  const stale = lines.length !== result.lines.length || lines.some(({ id, kind, text }, i) => {
    const saved = result.lines[i];
    return saved?.id !== id || saved.kind !== kind || saved.text !== text;
  });
  const continuing = result.findings.filter(item => previous?.some(old => sameIssue(old, item)));
  const pending = result.findings.length - skipped.length;

  function recheck() {
    const next = review(lines);
    setPrevious(result.readable && next.readable ? result.findings : undefined);
    // An intentional omission only applies while the quoted passage is unchanged.
    setSkipped(next.findings.filter(item => skipped.some(old => sameIssue(old, item) && old.quote === item.quote)));
    setResult(next);
  }

  useEffect(() => {
    function escape(event: KeyboardEvent) {
      if (event.key !== 'Escape' || event.isComposing || event.keyCode === 229 || event.defaultPrevented) return;
      if (document.querySelector('dialog[open], [role="dialog"][aria-modal="true"], [role="alertdialog"]')) return;
      if (event.target instanceof Element && event.target.closest('[aria-expanded="true"]:not([data-review-toggle]), [role="menu"], [role="listbox"]')) return;
      onClose();
    }
    window.addEventListener('keydown', escape);
    return () => window.removeEventListener('keydown', escape);
  }, [onClose]);

  return (
    <section className={styles.panel} aria-label="发布前审稿">
      <div className={styles.header}>
        <div role="status">
          <strong>{stale ? '稿件已变，请重新检查' : result.readable ? '待核对 ' + count(pending) : '还没有可检查的正文'}</strong>
          {!stale && previous && <span className={styles.diff}>
            仍有 {count(continuing.length)} · 不再提示 {count(previous.length - continuing.length)} · 新增 {count(result.findings.length - continuing.length)}
          </span>}
        </div>
        <div className={styles.actions}>
          <ActionButton size="compact" variant={stale ? 'ink' : 'outline'} onClick={recheck}>重新检查</ActionButton>
          <ActionButton size="compact" variant="quiet" onClick={onClose}>收起审稿</ActionButton>
        </div>
      </div>
      {textOnly && <p className={styles.note}>仅在本机检查当前标题和正文，不含封面、内页和图片。审稿不影响保存或登记发布。</p>}
      {!stale && !result.readable && <p>写好{textOnly ? '正文' : '正文或内页文字'}后，再检查标题里的承诺、执行条件和关键信息。</p>}
      {!stale && result.readable && result.findings.length === 0 &&
        <p>暂未发现明确缺口。再读一遍，读者知道第一步怎么做吗？</p>}
      {result.findings.map(item => {
        const label = location(result.lines, item.anchor);
        const omitted = skipped.includes(item);
        const page = item.anchor === 'cover-details' || result.lines.some(line => line.id === item.anchor && line.kind === 'page');
        return (
          <article key={item.kind} className={styles.item} aria-label={item.kind}>
            <div className={styles.row}>
              <div className={styles.source}>
                <b>{item.kind}</b>
                <span>{label ?? '位置待核对'}</span>
                {omitted && <span>已略过</span>}
                {!omitted && !stale && previous && <span>{continuing.includes(item) ? '仍需核对' : '新增'}</span>}
              </div>
              <div className={styles.actions}>
                {!omitted && <ActionButton size="compact" variant="soft" disabled={stale || !label}
                  onClick={() => onLocate(item.anchor)}>{page ? '查看页码' : '定位修改'}</ActionButton>}
                <ActionButton size="compact" variant="quiet" disabled={stale}
                  onClick={() => setSkipped(omitted ? skipped.filter(other => other !== item) : [...skipped, item])}>
                  {omitted ? '恢复' : '略过'}
                </ActionButton>
              </div>
            </div>
            {!omitted && <>
              <strong>{item.question}</strong>
              <blockquote>{item.quote}</blockquote>
              <p>{item.hint}</p>
              {!stale && reference?.(item)}
            </>}
          </article>
        );
      })}
      {!textOnly && <p className={styles.note}>仅在本机检查可编辑文字。请另行核对图片里的内容，审稿建议不影响交付。</p>}
    </section>
  );
}
