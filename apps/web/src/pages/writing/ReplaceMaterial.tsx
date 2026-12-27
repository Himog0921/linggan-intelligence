import { useState } from 'react';
import { ActionButton } from '../../shared/ActionButton';
import { pickKey, type Material, type Plan } from './api';
import { CandidateSummary, RelatedMaterials, type Candidate } from './RelatedMaterials';
import { WritingDialog } from './WritingDialogs';
import styles from './Writing.module.css';

export function ReplaceMaterial({ plan, material, close, replace }: {
  plan: Plan; material: Material; close: () => void;
  replace: (next: Candidate, choice: 'keep' | 'detach') => void;
}) {
  const [selected, setSelected] = useState<Candidate | null>(null);
  const source = plan.sources.find(entry => entry.material_id === material.id);
  const pin = plan.expression_pins?.find(entry => entry.material_id === material.id);
  const hasLinks = plan.document.paragraphs.some(paragraph => paragraph.material_id === material.id);
  const mayDetach = !hasLinks || (source?.state === 'available' && !source.expression_only);
  const into = material.slot ?? null;
  const existingKeys = new Set(plan.document.materials.map(item =>
    pickKey(item.source, plan.expression_pins?.find(entry => entry.material_id === item.id), item.slot)));
  const options = plan.document.materials.flatMap(item => {
    const candidate = plan.sources.find(entry => entry.material_id === item.id && entry.state === 'available');
    const candidatePin = plan.expression_pins?.find(entry => entry.material_id === item.id);
    if (!candidate || item.id === material.id) return [];
    return [{ material: item, source: candidate, pin: candidatePin }];
  }).sort((left, right) => Number((right.material.slot ?? null) === into) - Number((left.material.slot ?? null) === into));

  const newer = source?.state === 'available' ? source.newer_expression_pin : undefined;
  const alreadyThere = !!selected && existingKeys.has(pickKey(selected.material.source, selected.pin, into));
  function compareNewRevision() {
    if (!newer || material.source.kind !== 'work' || !source) return;
    const evaluation = source.current_evaluation_ref ?? material.source.evaluation_ref;
    setSelected({
      material: { ...material, source: { ...material.source, evaluation_ref: evaluation } },
      pin: newer,
      historical: true,
      source: source.newer_editorial_use ? { ...source, text: null, editorial_use: source.newer_editorial_use, limits: null } : undefined,
    });
  }
  return <WritingDialog title="替换素材" onClose={close}>
    <section aria-label="正在替换的素材">
      <h3>当前素材</h3>
      <CandidateSummary candidate={{ material, source, pin }}/>
    </section>
    {selected ? <section aria-label="选中的新素材">
      <h3>新素材</h3>
      <CandidateSummary candidate={selected}/>
      {hasLinks && <p>当前素材有关联段落。可以保留原关联并另放新材料，或保留文字、解除出处后替换。</p>}
      {alreadyThere && <p>这个位置已有所选材料。确认后会用已有项。</p>}
      {hasLinks && !mayDetach && <p>当前段落的关联内容已隐藏，可保留原关联。</p>}
      <div className={styles.actions}>
        {hasLinks && <ActionButton variant="outline" disabled={!alreadyThere && plan.document.materials.length >= 64}
          onClick={() => replace(selected, 'keep')}>保留原关联，另放新材料</ActionButton>}
        {mayDetach && <ActionButton variant="primary" onClick={() => replace(selected, 'detach')}>
          {hasLinks ? '保留文字并解除关联后替换' : '确认替换'}
        </ActionButton>}
        <ActionButton variant="quiet" onClick={() => setSelected(null)}>重新选择</ActionButton>
      </div>
    </section> : <>
      {newer && <ActionButton onClick={compareNewRevision}>比较新修订</ActionButton>}
      {options.length > 0 && <section aria-label="写案里已有的候选">
        <h3>本篇素材</h3>
        <ul className={styles.materialList}>{options.map(option => <li className={styles.card} key={option.material.id}>
          <CandidateSummary candidate={option}/>
          <ActionButton size="compact" onClick={() => setSelected(option)}>比较这项材料</ActionButton>
        </li>)}</ul>
      </section>}
      <RelatedMaterials plan={plan} onPick={setSelected} replacing={material}/>
    </>}
  </WritingDialog>;
}
