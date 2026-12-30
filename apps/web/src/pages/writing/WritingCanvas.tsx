import { useState } from 'react';
import { SelectField } from '../../shared/SelectField';
import css from './Canvas.module.css';
import { MaterialDesk, type PersonalDesk } from '../workbench/MaterialDesk';
import { newDocument } from '../workbench/workbenchModel';
import type { CanvasGroup } from '../workbench/workbenchModel';
import type { Plan, Slot } from './api';
import { materialLabel, slotLabel } from './presentation';
import '../workbench/studio/studio.css';
import '../workbench/studio/studio-app.css';

type Actions = Pick<PersonalDesk, 'focusCard' | 'onMoveCard' | 'onOpenCard' | 'onFind'>;

const canvasGroup: Record<Slot, CanvasGroup> = {
  opening: 'opening', body: 'example', contrast: 'counterexample', visual: 'example',
  title: 'title_reference', ending: 'ending', reference: 'reference_only',
};

const doNothing = () => {};

export function WritingCanvas({ plan, checking, onTitle, onWrite, onSlot, onSelectSlot, ...actions }: Actions & {
  plan: Plan;
  checking: boolean;
  onSelectSlot: (slot: Slot) => void;
  onSlot: (id: string, slot: Slot | null) => void;
  onTitle: (title: string) => void;
  onWrite: () => void;
}) {
  const [free, setFree] = useState(Object.keys(plan.document.layout).length > 0);
  const title = plan.title.trim() || '未命名写案';
  const work = { workId: plan.plan_ref, domainRef: plan.domain_ref, title, revisionId: String(plan.revision), savedAt: plan.updated_at };
  const sources = new Map(plan.sources.map(source => [source.material_id, source]));
  const cards = plan.document.materials.map(material => {
    const source = sources.get(material.id);
    const readable = source?.state === 'available';
    const reference = material.usage === 'reference_only' || source?.expression_only;
    const excerpt = reference ? source?.editorial_use : source?.text;
    const group = material.slot ? canvasGroup[material.slot] : 'inbox';
    return {
      id: material.id, note: false, kind: materialLabel(material), dot: 'info',
      text: readable ? excerpt || source.title || '查看已采来源' : checking ? '正在核对出处…' : '来源暂不可用',
      expression: '', group, role: material.slot ? slotLabel[material.slot] : reference ? '表达参考' : '待用', memo: readable ? material.note ?? '' : '',
      excerptId: null, readable, meta: '', x: 0, y: 0,
    };
  });
  const columns = [
    { name: '钩子开头', hint: '从冲突或问题切入', slots: ['opening', 'title', 'visual'] },
    { name: '场景共鸣', hint: '谁遇到了什么', slots: ['body'] },
    { name: '视角转折', hint: '打破惯性判断', slots: ['contrast'] },
    { name: '表达参考', hint: '借鉴结构和做法', slots: ['reference'] },
    { name: '互动收尾', hint: '留一个真问题', slots: ['ending'] },
  ];
  const stages = [{ value: '', label: '待用' }, ...Object.entries(slotLabel).map(([value, label]) => ({ value, label }))];
  return <>
    <header className={css.bar}>
      <strong>素材画布 · {cards.length} 张卡片</strong>
      <button aria-pressed={!free} onClick={() => setFree(false)}>按段落</button>
      <button aria-pressed={free} onClick={() => setFree(true)}>自由白板</button>
      <button onClick={actions.onFind}>＋ 找材料</button>
      <button onClick={onWrite}>回到写作 →</button>
    </header>
    {!free ? <div className={css.board}>
      {[...(plan.document.materials.some(m => !m.slot) ? [{ name: '待用', hint: '选择用途放到段落', slots: [''] }] : []), ...columns].map(col => {
        const rows = cards.filter((_, i) => col.slots.includes(plan.document.materials[i]?.slot || ''));
        return <section key={col.name}>
          <strong>{col.name}<small>{rows.length}</small></strong><small>{col.hint}</small>
          {rows.map(card => <article key={card.id}>
            <small>{card.kind}</small>
            <button onClick={e => actions.onOpenCard(card.id, 'material', e.currentTarget)}>{card.text}</button>
            {card.memo && <p>{card.memo}</p>}
            <SelectField compact label="卡片用途" value={plan.document.materials.find(m => m.id === card.id)?.slot || ''}
              options={stages} onChange={v => onSlot(card.id, v as Slot || null)} />
            <button onClick={e => actions.onOpenCard(card.id, 'source', e.currentTarget)}>看出处 ↗</button>
          </article>)}
          <button onClick={() => col.slots[0] ? onSelectSlot(col.slots[0] as Slot) : actions.onFind()}>＋ 选材料</button>
        </section>;
      })}
    </div> : <div className="gm-studio">
    <MaterialDesk domain={plan.domain_ref} works={[work]} currentWorkId={plan.plan_ref} currentDocument={newDocument(title)}
      personal={{ cards, positions: plan.document.layout, ...actions }} accounts={[]} sourceFocus={null}
      onClearSourceFocus={doNothing} onOpenWork={onWrite} onSwitchWork={doNothing} onCreateFrame={async () => {}}
      onAddNote={doNothing} onPlaceMaterial={async () => {}} onUpdateCard={doNothing} onRemoveCard={doNothing}
      onRenameTitle={onTitle} onPickAccount={doNothing} templates={[]} templateState="success" onPickTemplate={doNothing}
      idea={null} ideaState="success" onOpenIdeaDrafts={async () => { throw new Error('个人写案没有账号稿件'); }} />
    </div>}
  </>;
}
