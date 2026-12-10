import { useId, useState, type ReactNode } from 'react';
import { ModalDialog } from '../../../corpus/ModalDialog';
import { ActionButton } from '../../../shared/ActionButton';
import dialogs from '../../corpus/creators/CreatorDialogs.module.css';
import type { CorrectionReason, DisputeKind, OpportunityCommand } from './types';
import { correctionReasons } from './why';

export type CommandDialog =
  | { type: 'correct'; pickRef: string; title: string; published: boolean }
  | { type: 'dispute'; problemRef: string; workRef: string; title: string };

const reasons = Object.entries(correctionReasons) as Array<[CorrectionReason, string]>;
const disputeKinds: Array<[DisputeKind, string]> = [
  ['not_answering_this_problem', '其实没回答这个问题'],
  ['wrong_answer_status', '回答类型判错了'],
];

export function OpportunityCommandDialog({ target, busy, retrying, notice, close, fallback, submit }: {
  target: CommandDialog; busy: boolean; retrying: boolean; notice: ReactNode;
  close: () => void; fallback: () => HTMLElement | null; submit: (command: OpportunityCommand) => void;
}) {
  const heading = useId();
  const group = useId();
  const counter = useId();
  const [reason, setReason] = useState<CorrectionReason | null>(null);
  const [kind, setKind] = useState<DisputeKind | null>(null);
  const [note, setNote] = useState('');
  const trimmed = note.trim();
  const tooLong = Array.from(trimmed).length > 200;
  const valid = !tooLong && (target.type === 'correct' ? reason !== null && (reason !== 'other' || trimmed !== '') : kind !== null);
  const label = target.type === 'correct' ? (target.published ? '记为选错' : '标记选错') : '判错了';
  const disabled = busy || retrying;

  const effect = target.type === 'dispute' ? '从下周一起生效。本周的选择结果保持原样。'
    : target.published ? '保留原卡和发布结果。记录纠正原因，可从卡片撤销。'
      : '撤回原卡。本周有可用候补时，按排名递补。';
  return <ModalDialog labelledBy={heading} className={dialogs.dialog} onClose={close} restoreFocus={fallback}>
    <form className={dialogs.form} onSubmit={event => {
      event.preventDefault();
      if (!valid || disabled) return;
      const explanation = trimmed || null;
      if (target.type === 'correct' && reason !== null) {
        submit({ type: 'correct', pickRef: target.pickRef, reason, note: explanation });
      } else if (target.type === 'dispute' && kind !== null) {
        submit({ type: 'dispute', problemRef: target.problemRef, workRef: target.workRef, kind, note: explanation });
      }
    }}>
      <header className={dialogs.head}>
        <div><small>{target.title}</small><h2 id={heading}>{label}</h2></div>
        <button type="button" className={dialogs.textButton} onClick={close}>关闭</button>
      </header>
      <div className={dialogs.body}>
        <p className={dialogs.help}>{effect}</p>
        <fieldset className={dialogs.roles} disabled={disabled}>
          <legend>{target.type === 'correct' ? '纠正原因' : '判错类型'}</legend>
          {target.type === 'correct'
            ? reasons.map(([value, name], index) => <label key={value}>
              <input type="radio" name={group} value={value} data-initial-focus={index === 0 || undefined}
                checked={reason === value} onChange={() => setReason(value)} /><b>{name}</b>
            </label>)
            : disputeKinds.map(([value, name], index) => <label key={value}>
              <input type="radio" name={group} value={value} data-initial-focus={index === 0 || undefined}
                checked={kind === value} onChange={() => setKind(value)} /><b>{name}</b>
            </label>)}
        </fieldset>
        <label>{target.type === 'correct' && reason === 'other' ? '说明（必填）' : '说明（选填）'}
          <textarea rows={3} disabled={disabled} value={note} onChange={event => setNote(event.target.value)}
            aria-invalid={tooLong || undefined} aria-describedby={counter} />
        </label>
        <p id={counter} className={dialogs.help}>{tooLong ? '说明最多填写 200 字。' : `${Array.from(trimmed).length} / 200 字`}</p>
        {notice}
      </div>
      <footer className={dialogs.foot}>
        <span className={dialogs.spacer} />
        <ActionButton variant="quiet" onClick={close}>取消</ActionButton>
        {retrying ? null : <ActionButton type="submit" variant="primary" disabled={!valid || busy}>确认{label}</ActionButton>}
      </footer>
    </form>
  </ModalDialog>;
}
