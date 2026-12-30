import { useEffect, useRef, useState } from 'react';
import { ActionButton } from '../../../shared/ActionButton';
import { getPlan, writingUrl, type Plan } from '../api';
import { ForkWritingAction } from '../ForkWritingAction';
import { hasStatus, readableParagraphs, writingError } from '../presentation';
import { WritingDialog } from '../WritingDialogs';
import { angles, choices, createEdition, editions, label, remember, type Edition, type EditorProps } from './editions';
import { artwork, initDeck, readDeck } from './graphics';
import { Preview } from './Preview';
import styles from './Editions.module.css';

type Props = EditorProps & { onCreated: (href: string) => void };
type Loaded = { plan: Plan } | { error: string };

export function EditionMenu(props: Props) {
  const { plan, onCreated } = props;
  const [open, setOpen] = useState(false);
  const [compare, setCompare] = useState(false);
  const [message, setMessage] = useState('');
  const [busy, setBusy] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const rows = editions(plan);
  const current = rows.find(row => row.id === plan.plan_ref)?.kind ?? 'original';
  useEffect(() => {
    if (!open) return;
    function outside(event: PointerEvent) {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    }
    document.addEventListener('pointerdown', outside);
    return () => document.removeEventListener('pointerdown', outside);
  }, [open]);

  async function switchTo(id: string) {
    setBusy(true);
    setMessage('');
    try {
      if (await props.save()) onCreated(writingUrl(plan.domain_ref, id));
      else setMessage('请先完成当前写案的保存，再切换。');
    } finally { setBusy(false); }
  }

  return <>
    <div className={styles.menu} ref={root} onKeyDown={event => {
      if (event.key === 'Escape' && !(event.target as HTMLElement).closest('dialog')) { setOpen(false); trigger.current?.focus(); }
    }}>
      <ActionButton ref={trigger} size="compact" variant="soft" aria-expanded={open} aria-label={label(current) + ' · 同题版本'}
        onClick={() => { setOpen(!open); setMessage(''); }}>{label(current)} <span aria-hidden>⌄</span></ActionButton>
      {open && <div className={styles.dropdown} role="group" aria-label="同题版本">
        <ActionButton variant="quiet" disabled={busy} onClick={() => { setOpen(false); setCompare(true); }}>一题多稿 · 比较与新建</ActionButton>
        {rows.map(({ id, kind }, i) => <ActionButton variant="quiet" key={id} disabled={busy || id === plan.plan_ref}
          onClick={() => void switchTo(id)}>{i + 1} {label(kind)}{id === plan.plan_ref && ' · 正在编辑'}</ActionButton>)}
        <ForkWritingAction {...props} onCreated={href => {
          const id = new URLSearchParams(href.split('?')[1]).get('plan');
          try { if (id) remember(plan, { id, kind: 'copy' }); }
          catch { setMessage('新写案已建立，但未能在本机记录分组。'); }
          onCreated(href);
        }} />
        {message && <p role="status">{message}</p>}
      </div>}
    </div>
    {compare && <Comparison {...props} onClose={() => { setCompare(false); trigger.current?.focus(); }} />}
  </>;
}

type Request = { id: string; kind: 'copy' | keyof typeof angles; retry?: boolean };
async function write(plan: Plan, item: Request) {
  if (item.retry) {
    try {
      const existing = await getPlan(item.id);
      if (existing.domain_ref !== plan.domain_ref) throw new Error();
      return existing;
    } catch (error) {
      if (!hasStatus(error, 404)) throw error;
    }
  }
  return createEdition(plan, item.kind, item.id);
}

function Comparison({ plan, save, recheck, onCreated, onClose }: Props & { onClose: () => void }) {
  const [group, setGroup] = useState(() => editions(plan));
  const [loaded, setLoaded] = useState<Record<string, Loaded>>({});
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState('');
  const [retry, setRetry] = useState<Request[]>([]);
  useEffect(() => {
    const controller = new AbortController();
    for (const item of group) {
      if (item.id === plan.plan_ref) continue;
      void getPlan(item.id, controller.signal).then(other => {
        if (other.domain_ref !== plan.domain_ref) throw new Error();
        if (!controller.signal.aborted) setLoaded(prev => ({ ...prev, [item.id]: { plan: other } }));
      }).catch(error => {
        if (!controller.signal.aborted) setLoaded(prev => ({ ...prev, [item.id]: { error: writingError(error) } }));
      });
    }
    return () => controller.abort();
  }, [group, plan.domain_ref, plan.plan_ref]);

  async function select(item: Edition) {
    setBusy(true);
    if (await save()) onCreated(writingUrl(plan.domain_ref, item.id));
    else setMessage('请先保存本篇再切换。');
    setBusy(false);
  }

  async function start(requests: Request[]) {
    setBusy(true);
    setMessage('');
    try {
      if (!await save()) { setMessage('请先完成当前写案的保存。'); return; }
      const latest = await recheck();
      if (!latest) { setMessage('未能核对来源，请重试。'); return; }
      const results = await Promise.allSettled(requests.map(item => write(latest, item)));
      const failed: Request[] = [];
      const notices: string[] = [];
      results.forEach((result, index) => {
        const item = requests[index]!;
        if (result.status === 'rejected') {
          failed.push({ ...item, retry: true });
          notices.push(label(item.kind) + '未确认，' + writingError(result.reason));
        } else {
          try {
            remember(plan, { id: item.id, kind: item.kind });
            initDeck(result.value, item.kind, latest);
          } catch { notices.push(label(item.kind) + '已建立，但本机未能保存分组或图文设置，请从我的创作查看。'); }
        }
      });
      setGroup(editions(plan));
      setRetry(failed);
      if (notices.length) setMessage(notices.join(' '));
      else if (requests.length === 1) onCreated(writingUrl(plan.domain_ref, requests[0]!.id));
      else setMessage('已建立三版独立写案，选择一版继续编辑。');
    } finally { setBusy(false); }
  }

  const documents = group.map(item => {
    const result = item.id === plan.plan_ref ? { plan } : loaded[item.id];
    const other = result && 'plan' in result ? result.plan : null;
    const lines = other && readableParagraphs(other).map(p => p.text.trim()).filter(Boolean);
    return { item, other, lines, error: result && 'error' in result ? result.error : '' };
  });
  const starts = documents.flatMap(({ lines }) => lines?.[0] ? [lines[0]] : []);
  const disabled = busy || retry.length > 0;
  return <WritingDialog title="一题多稿" busy={busy} onClose={onClose}>
    <div className={styles.comparison}>
      <h3>{documents[0]?.other?.title || '同题写案'}</h3>
      <div className={styles.cards}>
        {documents.map(({ item, other, lines, error }) => {
          const here = item.id === plan.plan_ref;
          const card = other && artwork(other, readDeck(other))[0];
          return <article key={item.id} className={styles.card} aria-current={here}>
            {card && <Preview art={card} />}
            <small>{label(item.kind)}{other && ' · 修订 ' + other.revision}</small>
            {other && lines ? <>
              <strong>{other.title || '未命名写案'}</strong>
              <p className={styles.excerpt}>{lines.join(' ') || '正文待写'}</p>
              {other.document.paragraphs.length !== readableParagraphs(other).length && <small>来源不可用的段落已隐藏</small>}
              <small>{card?.total} 图 {item.kind !== 'copy' && item.kind !== 'original' && ' · 目标为' + angles[item.kind].goal}</small>
              <ActionButton size="compact" variant="quiet" disabled={here || busy} onClick={() => void select(item)}>
                {here ? '正在编辑' : '切到这版'}</ActionButton>
            </> : <p role="status">{error || '正在读取写案…'}</p>}
          </article>;
        })}
      </div>
      {documents.length > 1 && <details>
        <summary>对照前三行、核心表达与结尾</summary>
        {documents.map(({ item, lines }) => lines && <div className={styles.quote} key={item.id}>
          <b>{label(item.kind)}</b><p>{lines.slice(0, 3).join('\n') || '开头待写'}</p>
          {lines.length > 4 && <p>{lines.slice(3, -1).join('\n')}</p>}
          <small>结尾 {lines.at(-1) || '待写'}</small>
        </div>)}
        {new Set(starts).size < starts.length && <p>有两版开头相同。可以保留作封面测试，或调整第一段。</p>}
      </details>}
      <div className={styles.row}>
        <h3>另开切口</h3>
        <ActionButton variant="quiet" size="compact" disabled={disabled} onClick={() => void start([{ id: crypto.randomUUID(), kind: 'copy' }])}>复制当前稿</ActionButton>
        <ActionButton variant="primary" size="compact" disabled={disabled} onClick={() => void start(choices.map(kind => ({ id: crypto.randomUUID(), kind })))}>一次开三版</ActionButton>
      </div>
      <div className={styles.choices}>{choices.map(kind => <button key={kind} className={styles.choice} disabled={disabled}
        onClick={() => void start([{ id: crypto.randomUUID(), kind }])}><strong>＋ {angles[kind].name}</strong><small>{angles[kind].route}</small></button>)}</div>
      <small>先保存本篇，再带入可用素材。各版独立编辑，分组仅存本机浏览器。新切口为提纲，交付前请补齐空位。</small>
      {busy && <p role="status">正在核对写案…</p>}
      {message && <p role="status">{message}</p>}
      {!!retry.length && <ActionButton disabled={busy} onClick={() => void start(retry)}>仅核实并重试未确认的版本</ActionButton>}
    </div>
  </WritingDialog>;
}
