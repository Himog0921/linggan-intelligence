import { SelectField } from '../../shared/SelectField';
import { ActionButton } from '../../shared/ActionButton';
import type { Material, Resolved, Slot } from './api';
import type { Suggestion } from './organize';
import { displayLimits, materialLabel, slotLabel } from './presentation';
import styles from './Writing.module.css';

const positions = (Object.keys(slotLabel) as Slot[]).map(value => ({ value, label: slotLabel[value] }));
const slots = [{ value: '' as const, label: '待用' }, ...positions];
const referenceSlots = [{ value: '' as const, label: '表达参考' }, ...positions];

export function MaterialCard({ material, source, suggestion, pending, linked, supplemental, canAdd,
  onWrite, onReplace, onChange, onSource, onHide, onRemove, onCompose }: {
  material: Material; source?: Resolved; suggestion?: Suggestion; pending: string | undefined; linked: boolean; supplemental: boolean;
  canAdd: boolean; onWrite: () => void; onReplace: () => void; onChange: (change: Partial<Material>) => void;
  onSource: () => void; onHide: () => void; onRemove: () => void; onCompose: (active: boolean) => void;
}) {
  const available = source?.state === 'available';
  const reference = material.usage === 'reference_only' || source?.expression_only;
  const used = material.usage === 'adopted' || linked;
  const title = available ? source.title || materialLabel(material) : pending ?? '来源暂不可用';
  return <article className={styles.card} tabIndex={-1} data-writing-material={material.id} aria-label={title}>
    <div className={styles.rowHeader}>
      <span className={styles.status}>{reference ? '只作参考' : used ? '已采用' : supplemental ? '同篇补充' : '备选素材'} · {materialLabel(material)}</span>
      <ActionButton size="compact" variant="quiet" onClick={onSource}>看出处</ActionButton>
    </div>
    <h3>{title}</h3>
    {!available && !pending && <p className={styles.status}>关联内容已隐藏。</p>}
    {available && !reference && source.text && <blockquote className={styles.quote}>{source.text}</blockquote>}
    {available && source.editorial_use && <p>{source.editorial_use}</p>}
    {available && source.limits && <p className={styles.status}>{displayLimits(source.limits)}</p>}
    {suggestion?.mode === 'duplicate' && <p className={styles.status}>{suggestion.title}，可作为替换项比较。</p>}
    {available && source.newer_expression_pin && <p className={styles.status}>有可核对的新修订。</p>}
    <div className={styles.slot}>
      <SelectField compact label="移到" value={material.slot ?? ''} options={reference ? referenceSlots : slots} onChange={value => onChange({ slot: value || null })} />
    </div>
    {available && <label className={styles.formField}>材料思路
      <textarea rows={2} maxLength={2000} value={material.note ?? ''} onCompositionStart={() => onCompose(true)} onCompositionEnd={() => onCompose(false)}
        placeholder="记下这张素材怎么用" onChange={event => onChange({ note: event.target.value })} />
    </label>}
    <div className={styles.actions}>
      {available && !reference && <>
        {!linked && <ActionButton size="compact" variant="quiet" aria-pressed={used}
          onClick={() => onChange({ usage: used ? 'candidate' : 'adopted' })}>{used ? '放回备选' : '采用素材'}</ActionButton>}
        <ActionButton size="compact" variant="outline" disabled={!canAdd} onClick={onWrite}>关联后写一段</ActionButton>
      </>}
      <ActionButton size="compact" variant="outline" disabled={!!pending} onClick={onReplace}>替换素材</ActionButton>
      {!linked && <ActionButton size="compact" variant="quiet" onClick={onRemove}>移出这篇</ActionButton>}
      <ActionButton size="compact" variant="quiet" onClick={onHide}>收起</ActionButton>
    </div>
  </article>;
}
