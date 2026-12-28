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

export function WritingCanvas({ plan, checking, onTitle, onWrite, ...actions }: Actions & {
  plan: Plan;
  checking: boolean;
  onTitle: (title: string) => void;
  onWrite: () => void;
}) {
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
  return <div className="gm-studio">
    <MaterialDesk domain={plan.domain_ref} works={[work]} currentWorkId={plan.plan_ref} currentDocument={newDocument(title)}
      personal={{ cards, positions: plan.document.layout, ...actions }} accounts={[]} sourceFocus={null}
      onClearSourceFocus={doNothing} onOpenWork={onWrite} onSwitchWork={doNothing} onCreateFrame={async () => {}}
      onAddNote={doNothing} onPlaceMaterial={async () => {}} onUpdateCard={doNothing} onRemoveCard={doNothing}
      onRenameTitle={onTitle} onPickAccount={doNothing} templates={[]} templateState="success" onPickTemplate={doNothing}
      idea={null} ideaState="success" onOpenIdeaDrafts={async () => { throw new Error('个人写案没有账号稿件'); }} />
  </div>;
}
