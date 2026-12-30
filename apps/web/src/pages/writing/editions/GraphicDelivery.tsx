import { useState } from 'react';
import { ActionButton } from '../../../shared/ActionButton';
import { WritingDialog } from '../WritingDialogs';
import shared from '../Writing.module.css';
import { palettes } from './card';
import { deliver } from './download';
import { key, missingPrompt, readLocal, type EditorProps } from './editions';
import { artwork, copyText, printable, readDeck, splitPages, storeDeck, type prepareSplit, type Deck, type Page } from './graphics';
import { MemoAction } from './MemoAction';
import { Preview } from './Preview';
import styles from './Editions.module.css';

export function GraphicDelivery({ plan, save, recheck, compact, prepared, onAdjust }: EditorProps & { prepared?: ReturnType<typeof prepareSplit>; compact?: boolean; onAdjust?: () => void }) {
  const [deck, setDeck] = useState(() => prepared?.deck ?? readDeck(plan));
  const [current, setCurrent] = useState(prepared && !prepared.replacing && deck.pages.length ? 1 : 0);
  const [mode, setMode] = useState<'detail' | 'feed'>('detail');
  const [message, setMessage] = useState('');
  const [localFailed, setLocalFailed] = useState(prepared?.localFailed ?? false);
  const [busy, setBusy] = useState(false);
  const [replacing, setReplacing] = useState(prepared?.replacing ?? false);
  const pages = artwork(plan, deck);
  const page = pages[current];
  const paragraphs = printable(plan);
  const memo = readLocal(key(plan, 'memo'), '');
  const text = copyText(plan, deck.tags);
  const alternate = (deck.theme + 1) % palettes.length;

  function change(patch: Partial<Deck>) {
    const next = { ...deck, ...patch };
    setDeck(next);
    setLocalFailed(!storeDeck(plan, next));
    setMessage('');
  }

  function select(index: number) { setCurrent(index); setMode('detail'); }
  function edit(patch: Partial<Page>) {
    change({ pages: deck.pages.map((page, i) => i === current - 1 ? { ...page, ...patch } : page) });
  }

  function move(direction: -1 | 0 | 1) {
    const next = [...deck.pages];
    const [selected] = next.splice(current - 1, 1);
    if (direction) next.splice(current - 1 + direction, 0, selected!);
    change({ pages: next });
    select(Math.min(next.length, current + direction));
  }

  function split() {
    const next = splitPages(paragraphs);
    change({ pages: next });
    select(next.length ? 1 : 0);
    setReplacing(false);
  }

  async function run(index?: number) {
    setBusy(true);
    setMessage('');
    try {
      if (!await save()) { setMessage('请先完成写案保存。'); return; }
      const latest = await recheck();
      if (!latest) { setMessage('未能核对来源，请重新下载。'); return; }
      const fresh = artwork(latest, deck);
      const body = copyText(latest, deck.tags);
      if (body !== text || JSON.stringify(fresh) !== JSON.stringify(pages)) {
        setMessage('写案内容有变化，请核对新预览后再下载。'); return;
      }
      const unfilled = missingPrompt(index === undefined ? body : '') ||
        fresh.map((page, i) => page && (index === undefined || index === i)
          ? missingPrompt(page.title) || missingPrompt(page.body) : undefined).find(Boolean);
      if (unfilled) {
        setMessage('请先补齐' + unfilled + '再下载。'); return;
      }
      await deliver(fresh, latest.title, body, readLocal(key(plan, 'memo'), ''), index);
      setMessage(index === undefined ? '已生成图文包，请查看浏览器下载列表。' : '已生成当前图页。');
    } catch (error) { setMessage(error instanceof Error ? error.message : '未能生成图片，请重试。'); }
    finally { setBusy(false); }
  }

  const packet = (
        <div className={styles.packet}>
          <div className={styles.row}><MemoAction plan={plan} onSaved={value => setMessage(value ? '已保存备忘。' : '已清空备忘。')} />
            <span className={styles.meta}>{memo.trim() ? '单独文本文件' : '可选'}</span>
          </div>
          <p className={styles.meta}>文案含标题、自写正文和话题。关联素材段留在写案里。图文设置和备忘仅存本机浏览器。</p>
          <ActionButton data-delivery-download="" variant="primary" busy={busy} onClick={() => void run()}>下载图文包 · {pages.length} 张图</ActionButton>
          {localFailed && <p role="status">图文设置未能保存到本机，请在离开前下载。</p>}
          {message && <p role="status">{message}</p>}
        </div>
  );
  return <section aria-label="图文卡片工作室" data-compact={compact} data-inner={current > 0} className={styles.studio}>
    <div className={styles.layout}>
      <div className={styles.visual}>
        <div className={styles.row} role="group" aria-label="效果预览">
          <ActionButton size="compact" variant="quiet" aria-pressed={mode === 'detail'} onClick={() => setMode('detail')}>详情页</ActionButton>
          <ActionButton size="compact" variant="quiet" aria-pressed={mode === 'feed'} onClick={() => { setMode('feed'); setCurrent(0); }}>双列发现页 · 配色对比</ActionButton>
          <span className={styles.meta}>3∶4 1080 × 1440</span>
        </div>
        {mode === 'feed' ? <div className={styles.feed}>
          <div><Preview art={pages[0]!} /><strong>{plan.title || '待写标题'}</strong>
            <span className={styles.meta}>当前封面</span></div>
          <div><Preview art={{ ...pages[0]!, theme: alternate }} /><strong>{plan.title || '待写标题'}</strong>
            <span className={styles.meta}>配色对照 · {palettes[alternate]![0]}</span></div>
        </div> : page ? <Preview art={page} /> : <p>原段已不可用，请重新拆页或移除本页。</p>}
        <div className={styles.strip} role="group" aria-label="切换图页">
          {pages.map((_, index) => <ActionButton key={index} size="compact" variant="soft" aria-pressed={current === index}
            onClick={() => select(index)}>{index ? '内页 ' + index : '封面'}</ActionButton>)}
        </div>
        {mode === 'detail' && <details className={styles.copy}>
          <summary>查看随包文案</summary><p>{text || '暂无自写文案'}</p>
        </details>}
      </div>
      <div className={styles.tools}>
        {onAdjust && <>
          <h3>{plan.title || '待写标题'}</h3>
          <div className={styles.meta}>小红书图文 · {Array.from(text).length} 字 · {pages.length} 张图</div>
          <div className={styles.row}>
            <strong>交付包内容</strong>
            <ActionButton size="compact" variant="quiet" onClick={onAdjust}>返回正文调图 ↗</ActionButton>
          </div>
          {packet}
          <strong>交付检查</strong>
          <ul className={styles.checks}>
            <li>{!plan.title.trim() ? '待补标题' : Array.from(plan.title).length > 20 ? '标题超过 20 字' : '✓ 笔记标题'} · {Array.from(plan.title).length} / 20</li>
            <li>{paragraphs.some(p => p.text.trim()) ? '✓ 已有自写正文' : '待补自写正文'}</li>
            <li>{pages.every(Boolean) ? '✓ 图页来源可用' : '原段缺失，需重新拆页'}</li>
            <li>{missingPrompt(text) ? '仍有未替换的写作提示' : '✓ 文案中未发现模板占位符'}</li>
          </ul>
        </>}
        <div className={styles.row}>
          <h3>图文卡片工作室</h3>
          <ActionButton size="compact" variant="quiet" disabled={busy || !page} onClick={() => void run(current)}>下载当前页</ActionButton>
        </div>
        <div className={styles.themes} role="group" aria-label="图文配色">
          {palettes.map(([name, paper, ink], index) => <button key={name} className={styles.swatch} aria-label={name}
            aria-pressed={index === deck.theme} onClick={() => change({ theme: index })}>
            <svg viewBox="0 0 48 46" aria-hidden><rect width={48} height={46} rx={5} fill={paper}/>
              <text x={24} y={31} fontSize={24} textAnchor="middle" fill={ink}>文</text></svg>{name}
          </button>)}
        </div>
        <div className={styles.row}>
          <ActionButton size="compact" disabled={!paragraphs.some(p => p.text.trim())}
            onClick={() => deck.pages.length ? setReplacing(true) : split()}>从正文一键拆出图文内页</ActionButton>
          <ActionButton size="compact" variant="quiet" onClick={() => {
            change({ pages: [...deck.pages, { title: '', body: '' }] }); select(pages.length);
          }}>＋ 新增内页</ActionButton>
        </div>
        {current === 0 ? <>
          <label className={shared.formField}>封面大字
            <textarea rows={2} value={deck.heading} placeholder={plan.title || '留空跟随写案标题，支持换行'} onChange={event => change({ heading: event.target.value })} />
          </label>
          <label className={shared.formField}>封面副标题
            <input value={deck.subtitle} onChange={event => change({ subtitle: event.target.value })} />
          </label>
        </> : <>
          <div className={styles.row}>
            <strong>内页 {current}</strong>
            <ActionButton size="compact" variant="quiet" disabled={current === 1} onClick={() => move(-1)}>上移</ActionButton>
            <ActionButton size="compact" variant="quiet" disabled={current === deck.pages.length} onClick={() => move(1)}>下移</ActionButton>
            <ActionButton size="compact" variant="quiet" onClick={() => move(0)}>移除</ActionButton>
          </div>
          {page && <>
            <label className={shared.formField}>内页小标题
              <input value={page.title} onChange={event => edit({ title: event.target.value })} />
            </label>
            <label className={shared.formField}>内页正文
              <textarea rows={4} value={page.body} onChange={event => edit({ body: event.target.value })} />
            </label>
          </>}
        </>}
        <label className={shared.formField}>发布话题
          <input placeholder="多个话题用空格分开" value={deck.tags} onChange={event => change({ tags: event.target.value })} />
        </label>
        {!onAdjust && packet}
      </div>
    </div>
    {replacing && <WritingDialog title="重新拆出图文内页" onClose={() => setReplacing(false)}>
      <p>现有 {deck.pages.length} 张内页及其手动编辑将被替换，写案正文和封面保持原样。</p>
      <ActionButton onClick={split}>确认替换内页</ActionButton>
    </WritingDialog>}
  </section>;
}
