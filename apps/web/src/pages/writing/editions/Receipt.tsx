import { useState, type ReactNode } from 'react';
import type { Plan } from '../api';
import type { Library } from '../library/useLibrary';
import { StudioIcon as Icon } from '../StudioIcon';
import { WritingDialog } from '../WritingDialogs';
import { useDeliveryChecks, type WriteTarget } from './useDeliveryChecks';
import { AccountPicker, CheckList, Topics } from './GraphicChecks';
import { count, type Art, type Deck } from './graphics';
import { MemoAction } from './MemoAction';
import { key, readLocal } from './editions';
import s from './Editions.module.css';

export type HandoffProps = {
  library?: Library; repeat?: boolean; disabled?: boolean; checking?: boolean; children?: ReactNode;
  onBack?: WriteTarget; onAdjust?: () => void; onConfirm?: (mode: 'copy' | 'delivery') => void;
};

export function Receipt({ plan, body, deck, pages, change, library, disabled, repeat, checking, busy,
  onAdjust, onBack = onAdjust, onConfirm, children, message, copy, download }: HandoffProps & {
  plan: Plan; body: string; deck: Deck; pages: (Art | null)[]; change: (patch: Partial<Deck>) => void;
  onAdjust: () => void; busy: boolean; message: ReactNode; copy: () => void; download: () => void;
}) {
  const [memo, setMemo] = useState(() => readLocal(key(plan, 'memo'), ''));
  const [confirming, setConfirming] = useState(false);
  const checks = useDeliveryChecks({ plan, deck, pages, library, onAdjust, onWrite: onBack });
  const ready = checks.every(row => row.ok);
  const close = () => setConfirming(false);
  const locked = disabled || checking || busy;
  return <section className={s.receipt} aria-label="预览与交付"><div>
    <div className={s.between}>
      <span className={s.badge}>交付前核对</span>
      <button className={s.text} onClick={() => onBack()}>返回修改 <Icon name="write" /></button>
    </div>
    <h1>{plan.title || '还没有标题'}</h1>
    <p>{library?.account ? <AccountPicker library={library} /> : '待选账号'}&emsp;/&emsp;{count(body)} 字&emsp;/&emsp;{pages.length} 张图</p>
    <h3>交付包内容</h3>
    <div className={s.packet}>
      <Icon name="talk" /><MemoAction label={memo ? '编辑置顶评论备忘' : '添加置顶评论备忘'} plan={plan} onSaved={setMemo} />
      <small>{memo ? '单独 TXT' : '可选'}</small>
    </div>
    <div className={s.packet}><Icon name="note" />标题、正文与话题 <small>TXT</small></div>
    <div className={s.packet}>
      <Icon name="pic" /><button className={s.adjust} aria-label="返回正文调图 ↗" onClick={onAdjust}>封面{pages.length > 1 ? '与 ' + deck.pages.length + ' 张内页' : ''}</button>
      <small>PNG · 1080 × 1440</small>
    </div>
    <h3>交付检查</h3>
    <CheckList library={library} checks={checks} />
    <Topics tags={deck.tags} onChange={tags => change({ tags })} />
    <div className={s.end}>
      <button className={s.btn} disabled={locked} onClick={copy}><Icon name="copy" />复制图文文案</button>
      <button className={s.primary} disabled={locked} data-delivery-confirm="" onClick={() => ready ? onConfirm?.('delivery') : setConfirming(true)}>确认交付 <Icon name="arrow" /></button>
    </div>
    {message}
    <div className={s.additional}>
      <p className={s.hint}>关联段落、个人备注和来源链接保留在写案，不会打包导出。</p>
      <div className={s.between}>
        <button className={s.text} data-delivery-download="" disabled={locked} onClick={download}><Icon name="download" />下载图文包 · {pages.length} 张图</button>
        {onConfirm && <button className={s.quiet} disabled={locked} onClick={() => onConfirm('copy')}>{repeat ? '再交付一份副本' : '另存成稿'}</button>}
      </div>
      {children}
    </div>
    {confirming && <WritingDialog title="还有内容需要微调" variant="v13" onClose={close}>
      <CheckList checks={checks} library={library} close={close} />
      {ready && <div className={s.end}>
        <button className={s.btn} onClick={close}>继续核对</button>
        <button className={s.primary} disabled={locked} onClick={() => { close(); onConfirm?.('delivery'); }}>确认交付 <Icon name="arrow" /></button>
      </div>}
    </WritingDialog>}
  </div></section>;
}
