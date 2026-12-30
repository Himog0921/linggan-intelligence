import { ActionButton } from '../../shared/ActionButton';
import type { Material, Plan } from './api';
import { displayLimits, materialLabel, slotLabel } from './presentation';
import styles from './Writing.module.css';

export function WritingSourceIndex({ plan, open }: { plan: Plan; open: (id: string) => void }) {
  const sources = new Map(plan.sources.map(source => [source.material_id, source]));
  const groups = new Map<string, Material[]>();
  const ids = new Set(plan.document.paragraphs.flatMap(paragraph => paragraph.material_id ? [paragraph.material_id] : []));
  for (const material of plan.document.materials) {
    if (!ids.has(material.id)) continue;
    const group = sources.get(material.id)?.profile_ref ?? material.id;
    groups.set(group, [...(groups.get(group) ?? []), material]);
  }
  if (!groups.size) return null;
  const limits = new Set(plan.sources.filter(source => ids.has(source.material_id) && source.state === 'available')
    .flatMap(source => displayLimits(source.limits ?? '').split('\n')).map(part => part.trim()).filter(Boolean));
  return <section aria-label="本篇出处">
    {limits.size > 0 && <aside className={styles.card} aria-label="写作边界">
      <h3>动笔前核对</h3>
      {[...limits].map(limit => <p key={limit}>{limit}</p>)}
    </aside>}
    <h2>本篇出处</h2>
    <ul className={styles.materialList}>{[...groups.entries()].map(([group, materials]) => {
      const title = materials.map(material => sources.get(material.id)?.title?.trim()).find(Boolean);
      return <li className={styles.card} key={group}>
        <h3>{title || '作品标题待核'}</h3>
        {materials.map(material => <ActionButton key={material.id} size="compact" variant="quiet" onClick={() => open(material.id)}>
          {material.slot ? slotLabel[material.slot] : materialLabel(material)} · {sources.get(material.id)?.state === 'available' ? '看出处' : '暂不可用'}
        </ActionButton>)}
      </li>;
    })}</ul>
  </section>;
}
