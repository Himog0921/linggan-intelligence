import { useEffect, useState } from 'react';
import { StudioIcon as Icon } from '../StudioIcon';
import { WritingDialog } from '../WritingDialogs';
import { palettes } from './card';
import { deliver } from './download';
import { key, missingPrompt, readLocal, type EditorProps } from './editions';
import { studioArtwork, copyText, printable, readDeck, splitDeck, storeDeck, topicsText, type prepareSplit, type Deck, type Page } from './graphics';
import { PhonePreview } from './PhonePreview';
import { Preview } from './Preview';
import { Receipt, type HandoffProps } from './Receipt';
import { Topics } from './GraphicChecks';
import s from './Editions.module.css';

type Props = EditorProps & HandoffProps & {
  onDeck?: (deck: Deck)=>void;
  prepared?: ReturnType<typeof prepareSplit>; compact?: boolean; onPageCount?: (count: number) => void;
};

const splitMessage = (deck: Deck) => deck.pages.length
  ? '已从正文自动拆出 ' + deck.pages.length + ' 张内页卡片' + (deck.pages.length === 6 ? '，自动拆图最多取前 6 张' : '')
  : '请先在左侧写几段正文，再一键拆图。';

export function GraphicDelivery({ plan, save, recheck, compact, prepared, onPageCount, onDeck, ...handoff }: Props) {
  const [deck, setDeck] = useState(() => prepared?.deck ?? readDeck(plan));
  const [current, setCurrent] = useState(prepared && !prepared.replacing && deck.pages.length ? 1 : 0);
  const [message, setMessage] = useState('');
  const [notice, setNotice] = useState(prepared && !prepared.replacing ? splitMessage(deck) : '');
  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(''), 2100);
    return () => clearTimeout(timer);
  }, [notice]);
  const [manual, setManual] = useState('');
  const [localFailed, setLocalFailed] = useState(prepared?.localFailed ?? false);
  const [busy, setBusy] = useState(false);
  const [replacing, setReplacing] = useState(prepared?.replacing ?? false);
  const account = handoff.library?.account?.name;
  const pages = studioArtwork(plan, deck, account);
  const page = pages[current];
  const paragraphs = printable(plan);
  const body = paragraphs.map(p => p.text).filter(t => t.trim()).join('\n\n');
  const text = copyText(plan, deck.tags);
  useEffect(() => { onPageCount?.(pages.length); }, [onPageCount, pages.length]);

  function change(patch: Partial<Deck>) {
    const next = { ...deck, ...patch };
    onDeck?.(next);
    setDeck(next);
    setLocalFailed(!storeDeck(plan, next));
    setMessage('');
  }

  function edit(index: number, patch: Partial<Page>) {
    change({ pages: deck.pages.map((row, i) => i === index ? { ...row, ...patch } : row) });
    setCurrent(index + 1);
  }

  function move(index: number, direction: -1 | 0 | 1) {
    const next = [...deck.pages];
    const [selected] = next.splice(index, 1);
    if (direction) next.splice(index + direction, 0, selected!);
    change({ pages: next });
    setCurrent(direction ? index + direction + 1 : Math.min(index + 1, next.length));
  }

  function split() {
    const next = splitDeck(plan, deck);
    change(next);
    setCurrent(next.pages.length ? 1 : 0);
    setNotice(splitMessage(next));
    setReplacing(false);
  }

  async function run(index?: number | 'copy') {
    setBusy(true);
    setMessage('');
    try {
      if (!await save()) { setMessage('请先完成写案保存。'); return; }
      const latest = await recheck();
      if (!latest) { setMessage('未能核对来源，请重试。'); return; }
      const fresh = studioArtwork(latest, deck, account);
      const copy = copyText(latest, deck.tags);
      if (copy !== text || JSON.stringify(fresh) !== JSON.stringify(pages)) {
        setMessage('写案内容有变化，请核对新预览后再操作。'); return;
      }
      const unfilled = missingPrompt(typeof index === 'number' ? '' : copy) ||
        fresh.map((art, i) => art && (index === undefined || index === i)
          ? missingPrompt(art.title) || missingPrompt(art.body) : undefined).find(Boolean);
      if (unfilled) {
        setMessage('请先补齐' + unfilled + '再导出。'); return;
      }
      if (index === 'copy') {
        try { await navigator.clipboard.writeText(copy); setMessage('文案已复制到剪贴板。'); }
        catch { setManual(copy); }
        return;
      }
      await deliver(fresh, latest.title, copy, readLocal(key(plan, 'memo'), ''), index);
      setMessage(index === undefined ? '已生成图文包，请查看浏览器下载列表。' : '已生成当前图页。');
    } catch (error) { setMessage(error instanceof Error ? error.message : '未能生成图片，请重试。'); }
    finally { setBusy(false); }
  }

  const feedback = <>
    {localFailed && <p role="status">图文设置未能保存到本机，请在离开前下载。</p>}
    {notice && <div role="status" className={s.toast}>{notice}</div>}
    {message && <p role="status">{message}</p>}
    {manual && <WritingDialog title="复制文案" variant="v13" onClose={() => setManual('')}>
      <textarea aria-label="手动复制文案" className={s.control} rows={10} value={manual} readOnly ref={el => el?.select()} />
    </WritingDialog>}
  </>;
  if (!compact && handoff.onAdjust) return <section className={s.layout}>
    <PhonePreview pages={pages} body={body} title={plan.title} tags={topicsText(deck.tags)} library={handoff.library}
      current={current} select={setCurrent} />
    <Receipt {...handoff} onAdjust={handoff.onAdjust} plan={plan} body={body} deck={deck} pages={pages} busy={busy}
      change={change} copy={() => void run('copy')} download={() => void run()} message={feedback} />
  </section>;

  return <section aria-label="图文卡片工作室" data-graphic="" className={s.studio}>
    <div className={s.between}>
      <h3>图文卡片工作室</h3>
      <button className={s.text} disabled={busy || !page} onClick={() => void run(current)}><Icon name="download" />下载当前页</button>
    </div>
    {page ? <div className={s.miniCover}><Preview art={page} /></div> : <p>原段已不可用，请重新拆页或移除本页。</p>}
    <div className={s.slideStrip} role="group" aria-label="切换图页">
      {pages.map((_, i) => <button key={i} className={s.slideChip} aria-pressed={current === i}
        onClick={() => setCurrent(i)}>{i ? '内页 ' + i : '封面'}</button>)}
    </div>
    <div className={s.swatches} role="group" aria-label="图文配色">
      {palettes.map(([name, paper, ink], i) => <button key={name} aria-label={name}
        aria-pressed={i === deck.theme} onClick={() => change({ theme: i })}>
        <svg viewBox="0 0 22 22" width={22} height={22} aria-hidden><rect width={22} height={22} rx={5} fill={paper}/>
          <text x={11} y={15} fontSize={11.5} fontWeight={700} textAnchor="middle" fill={ink}>文</text></svg>
        <small>{name}</small>
      </button>)}
    </div>
    <button className={s.autoSplitBtn} onClick={() => {
      if (!body.trim()) setNotice('请先在左侧写几段正文，再一键拆图。');
      else if (deck.pages.length) setReplacing(true);
      else split();
    }}><Icon name="spark" />从正文一键拆出图文内页</button>
    {feedback}
    <label className={s.field}>封面大字（支持换行）
      <textarea className={s.control} aria-label="封面大字" rows={2} value={deck.heading} placeholder="封面大字"
        onChange={event => { change({ heading: event.target.value }); setCurrent(0); }} />
    </label>
    <label className={s.field}>封面副标题
      <input className={s.control} placeholder="副标题" value={deck.subtitle}
        onChange={event => { change({ subtitle: event.target.value }); setCurrent(0); }} />
    </label>
    <div className={s.between + ' ' + s.sectiontitle}>
      <h3>图文内页 · {deck.pages.length} 张</h3>
      <button className={s.text} disabled={deck.pages.length >= 8} onClick={() => {
        change({ pages: [...deck.pages, { title: '', body: '' }] });
        setCurrent(pages.length);
        requestAnimationFrame(() => document.getElementById('edition-heading-' + pages.length)?.focus());
      }}>＋ 新增内页</button>
    </div>
    {deck.pages.map((_, i) => {
      const art = pages[i + 1];
      const prefix = current === i + 1 ? '' : '第 ' + (i + 1) + ' 张';
      return <div key={i} className={s.option}>
        <div className={s.between}>
          <b>内页 {i + 1}</b>
          <div>
            <button className={s.quiet} aria-label={'预览内页 ' + (i + 1)} onClick={event => {
              setCurrent(i + 1);
              event.currentTarget.closest('section')?.scrollIntoView({ block: 'start' });
            }}>预览</button>
            {i > 0 && <button className={s.quiet} onClick={() => move(i, -1)}>上移</button>}
            {i < deck.pages.length - 1 && <button className={s.quiet} onClick={() => move(i, 1)}>下移</button>}
            <button className={s.quiet} onClick={() => move(i, 0)}>移除</button>
          </div>
        </div>
        {art ? <>
          <input className={s.control} id={'edition-heading-' + (i + 1)} aria-label={prefix + '内页小标题'} placeholder="内页小标题"
            value={art.title} onChange={event => edit(i, { title: event.target.value })} />
          <textarea className={s.control} aria-label={prefix + '内页正文'} rows={2} placeholder="内页正文（建议 40–90 字）"
            value={art.body} onChange={event => edit(i, { body: event.target.value })} />
        </> : <p>原段已不可用，请重新拆页或移除本页。</p>}
      </div>;
    })}
    <Topics tags={deck.tags} onChange={tags => change({ tags })} />
    <button className={s.quiet} disabled={busy} onClick={() => void run()}>下载图文包 · {pages.length} 张图</button>
    {replacing && <WritingDialog variant="v13" title="重新拆出图文内页" onClose={() => setReplacing(false)}>
      <p>现有 {deck.pages.length} 张内页及其手动编辑将被替换，写案正文和封面保持原样。</p>
      <button className={s.primary} onClick={split}>确认替换内页</button>
    </WritingDialog>}
  </section>;
}
