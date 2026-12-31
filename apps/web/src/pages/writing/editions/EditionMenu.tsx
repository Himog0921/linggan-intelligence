import { useEffect, useRef, useState } from 'react';
import { StudioIcon as Icon } from '../StudioIcon';
import { getPlan, writingUrl, type Plan } from '../api';
import { ForkWritingAction } from '../ForkWritingAction';
import { hasStatus, readableParagraphs, writingError } from '../presentation';
import { WritingDialog } from '../WritingDialogs';
import { angles, choices, createEdition, editions, key, label, readLocal, remember, type Edition, type EditorProps } from './editions';
import { studioArtwork, initDeck, readDeck } from './graphics';
import { Preview } from './Preview';
import styles from './Editions.module.css';

type Props = EditorProps & { accountName?: string; onCreated: (href: string) => void };
type Loaded = { plan: Plan } | { error: string };

export function EditionMenu(props: Props) {
  const [compare, setCompare] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const current = editions(props.plan).find(row => row.id === props.plan.plan_ref)?.kind ?? 'original';
  return <>
    <button ref={trigger} className={styles.version} title="同题版本与共享材料" aria-expanded={compare} aria-label={label(current) + ' · 同题版本'}
      onClick={() => setCompare(true)}>{label(current)} <Icon name="right" size={12} /></button>
    {compare && <Comparison {...props} onClose={() => { setCompare(false); trigger.current?.focus(); }} />}
  </>;
}

type Request = { id: string; kind: 'copy' | keyof typeof angles; retry?: boolean };
async function write(plan: Plan, item: Request, omitted: string[]) {
  if (item.retry) {
    try {
      const existing = await getPlan(item.id);
      if (existing.domain_ref !== plan.domain_ref) throw new Error();
      return existing;
    } catch (error) {
      if (!hasStatus(error, 404)) throw error;
    }
  }
  return createEdition(plan, item.kind, item.id, omitted);
}

function Comparison({ plan, save, recheck, onCreated, onClose, accountName }: Props & { onClose: () => void }) {
  const [shared, setShared] = useState(false);
  const [group, setGroup] = useState(() => editions(plan));
  const sharingKey = key({ ...plan, plan_ref: group[0]!.id }, 'omitted-materials');
  const [omitted, setOmitted] = useState(() => readLocal<string[]>(sharingKey, []));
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
    else setMessage('请先完成当前写案的保存，再切换。');
    setBusy(false);
  }

  async function start(requests: Request[]) {
    setBusy(true);
    setMessage('');
    try {
      if (!await save()) { setMessage('请先完成当前写案的保存。'); return; }
      const latest = await recheck();
      if (!latest) { setMessage('未能核对来源，请重试。'); return; }
      const results = await Promise.allSettled(requests.map(item => write(latest, item, omitted)));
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
  const materials = plan.sources.filter(row => row.state === 'available');
  const sharedCount = materials.filter(row => !omitted.includes(row.material_id)).length;
  const topic = documents[0]?.other?.document.materials.some(m=>m.source.kind==='selection_fragment') ? documents[0].other.title || '同题写案' : '自拟选题';
  if (shared) return <WritingDialog variant="versions" title={'本题材料 · ' + topic} onClose={onClose}>
    <div className={styles.comparison}>
      <div className={styles.between}>
        <small>题内共享 {sharedCount} 条，其他为本篇候选</small>
        <button className={styles.minor} onClick={() => setShared(false)}>版本比较</button>
      </div>
      <p className={styles.hint}>新切口会带上共享的材料。已有稿件和完整副本保留各自的来源。共享选择仅保存在本机。</p>
      {materials.length ? materials.map(row => {
        const id = row.material_id;
        const selected = !omitted.includes(id);
        return <div className={styles.quote} key={id}>
          <div className={styles.between}>
            <b>{row.title || '已核对来源'}</b>
            <button disabled={disabled} className={selected ? styles.minor : styles.green} onClick={() => {
              const next = selected ? [...omitted, id] : omitted.filter(item => item !== id);
              setOmitted(next);
              try { localStorage.setItem(sharingKey, JSON.stringify(next)); setMessage(''); }
              catch { setMessage('共享选择仅对本次打开的窗口生效。'); }
            }}>{selected ? '从本题移除' : '共享到本题'}</button>
          </div>
          <p>{row.text || row.editorial_use}</p>
        </div>;
      }) : <p>还没有可带入的材料。可在正文展开参考，选入本篇。</p>}
      {message && <p role="status">{message}</p>}
    </div>
  </WritingDialog>;
  return <WritingDialog variant="versions" title="一题多稿" busy={busy} onClose={onClose}>
    <div className={styles.comparison}>
      <div className={styles.between}>
        <h3>{topic}</h3>
        <button className={styles.minor} onClick={() => setShared(true)}><Icon name="link" />共享材料 {sharedCount}</button>
      </div>
      <div className={styles.cards}>
        {documents.map(({ item, other, lines, error }) => {
          const here = item.id === plan.plan_ref;
          const card = other && studioArtwork(other, readDeck(other), here ? accountName : undefined)[0];
          return <article key={item.id} className={styles.card} aria-current={here}>
            {card && <Preview art={card} />}
            <div><small>{label(item.kind)}{other && ' · 修订 ' + other.revision}</small>
            {other && lines ? <>
              <h4>{other.title || '未命名写案'}</h4>
              <p>{lines.length ? Array.from(lines.join(' ')).slice(0, 70).join('') + (lines.join(' ').length > 70 ? '…' : '') : '正文待写'}</p>
              {other.document.paragraphs.length !== readableParagraphs(other).length && <small>来源不可用的段落已隐藏</small>}
              <small>{Array.from(lines.join('')).length} 字 · {card?.total} 图 {item.kind !== 'copy' && item.kind !== 'original' && ' · 目标为' + angles[item.kind].goal}</small>
              <p><button className={styles.green} aria-label={here ? '正在编辑' : '切到这版 · ' + label(item.kind)} disabled={here || busy} onClick={() => void select(item)}>
                {here ? '正在编辑' : <>切到这版 <Icon name="arrow" /></>}</button></p>
            </> : <p role="status">{error || '正在读取写案…'}</p>}</div>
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
      <div className={styles.between}>
        <h3>另开切口</h3>
        <button className={styles.minor} disabled={disabled} onClick={() => void start([{ id: crypto.randomUUID(), kind: 'copy' }])}>复制当前稿</button>
        <button className={styles.green} disabled={disabled} onClick={() => void start(choices.map(kind => ({ id: crypto.randomUUID(), kind })))}>一次开三版</button>
      </div>
      <div className={styles.choices}>{choices.map(kind => <button key={kind} className={styles.choice} disabled={disabled}
        onClick={() => void start([{ id: crypto.randomUUID(), kind }])}><strong><Icon name="plus" />{angles[kind].name}</strong><small>{angles[kind].route}</small></button>)}</div>
      <div className={styles.hint}><span>共享原声，各版独立编辑。分组仅存本机，新增草案需核实后再交付。</span>
        <ForkWritingAction plan={plan} save={save} recheck={recheck} onCreated={href => {
          const id = new URLSearchParams(href.split('?')[1]).get('plan');
          try { if (id) remember(plan, { id, kind: 'copy' }); }
          catch { setMessage('新写案已建立，但未能在本机记录分组。'); }
          onCreated(href);
        }} />

      </div>
      {busy && <p role="status">正在核对写案…</p>}
      {message && <p role="status">{message}</p>}
      {!!retry.length && <button className={styles.green} disabled={busy} onClick={() => void start(retry)}>仅核实并重试未确认的版本</button>}
    </div>
  </WritingDialog>;
}
