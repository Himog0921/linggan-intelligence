import { createPortal } from 'react-dom';
import { splitParagraph } from './manuscriptFlow';
import { formatCountBoundary } from '../../shared/formatting';
import { ActionButton } from '../../shared/ActionButton';
import { IdeaBoxLink } from './IdeaBoxLink';
import { useEffect, useEffectEvent, useRef, useState, type ReactNode } from 'react';
import type { IdeaBoxSummary } from './workbenchModel';
import { stepNames, type Step, type WorkDocument } from "./workbenchModel";
import { ExperiencePicker } from './assets/ExperiencePicker';
import { CoverCanvas } from './assets/CoverCanvas';
import { withCoverTitle } from './assets/assetsText';
import { SelectField } from '../../shared/SelectField';
import { AccountPicker, type PickerAccount } from './AccountPicker';
import { ReviewPanel } from './review/ReviewPanel';
import { draftLines } from './review/draftLines';
const STEP_OPTIONS = [{ value: '', label: '标步骤' }, ...Object.entries(stepNames).map(([key, name]) => ({ value: key, label: name }))];

interface ReviewRail {
  container: HTMLElement | null;
  open: boolean;
  toggle: (open: boolean) => void;
}

function ReviewEntry({ draft, isComposing, pendingInput, rail }: {
  rail?: ReviewRail;
  draft: WorkDocument;
  isComposing: () => boolean;
  pendingInput: boolean;
}) {
  const [inline, setInline] = useState(false);
  const open = rail?.open ?? inline;
  const setOpen = rail?.toggle ?? setInline;
  const [pageHint, setPageHint] = useState('');
  const trigger = useRef<HTMLButtonElement>(null);
  function close() {
    setOpen(false);
    setPageHint('');
    const button = trigger.current;
    if (button && (rail?.container ?? button.parentElement)?.contains(button.ownerDocument.activeElement)) button.focus();
  }
  function locate(anchor: string) {
    if (pendingInput || isComposing()) return;
    const editor = trigger.current?.closest('.editor');
    setPageHint('');
    if (anchor === 'title' || anchor === 'cover-title') {
      editor?.querySelector<HTMLInputElement>(anchor === 'title' ? '#f-title' : '#f-cover')?.focus();
    } else if (anchor.startsWith('body:')) {
      const paragraphs = editor?.querySelectorAll<HTMLTextAreaElement>('textarea[data-paragraph]');
      Array.from(paragraphs ?? []).find(field => field.dataset.paragraph === anchor.slice(5))?.focus();
    } else {
      setPageHint(anchor);
    }
  }
  const pageNumber = draft.pages.filter(page => page.kind !== 'cover').findIndex(page => 'page:' + page.id === pageHint) + 1;
  const panel = open && <>
      <ReviewPanel lines={draftLines(draft)} onLocate={locate} onClose={close} />
      {pageHint === 'cover-details' && <span className="aux" role="status">请打开「封面」，核对副标题和图中文字。</span>}
      {pageNumber > 0 && <span className="aux" role="status">请打开「内页」，在第 {formatCountBoundary(pageNumber).display} 张内页核对这句原文。</span>}
  </>;
  return <>
    <ActionButton data-review-toggle="" ref={trigger} variant="quiet" size="compact" aria-expanded={open}
      disabled={pendingInput} onClick={() => {
        if (isComposing()) return;
        if (open) close();
        else { setPageHint(''); setOpen(true); }
      }}>发布前审稿</ActionButton>
    {open && (rail?.container ? createPortal(panel, rail.container) : panel)}
  </>;
}

export function ManuscriptEditor({
  document,
  edit,
  compose,
  isComposing,
  textSelection,
  tagsDraft,
  onTagsChange,
  workId,
  onCover,
  onOpenDesk,
  accountName,
  accounts,
  accountChip,
  reviewRail,
  edMeta,
  ideas = [], ideaState = 'success', onOpenAnchor = () => {}, draftInputs, onDraftInputs, titleNotes, coverActions, coverCandidates, noteCandidates, noteTitleActions, footer, tools, related, publication,
}: {
  document: WorkDocument;
  edit: (document: WorkDocument) => void;
  compose: (value: boolean) => void;
  isComposing: () => boolean;
  textSelection: (id: string, target: HTMLTextAreaElement) => void;
  tagsDraft: string;
  onTagsChange: (value: string) => void;
  workId?: string;
  onCover?: () => void;
  onOpenDesk?: () => void;
  accountName?: string;
  /** The accounts of the domain once they are read; until then the account is only shown, not chosen. */
  accounts?: PickerAccount[];
  ideas?: IdeaBoxSummary[]; ideaState?: 'pending' | 'error' | 'success'; onOpenAnchor?: (anchor: string) => void;
  draftInputs: { cover: string; note: string; idea: string };
  onDraftInputs: (inputs: { cover: string; note: string; idea: string }) => void;
  titleNotes?: ReactNode;
  coverActions?: ReactNode;
  coverCandidates?: ReactNode;
  noteCandidates?: ReactNode;
  noteTitleActions?: ReactNode;
  footer?: ReactNode;
  tools?: ReactNode;
  accountChip?: ReactNode;
  reviewRail?: ReviewRail;
  edMeta?: ReactNode;
  related?: ReactNode;
  /** The recovery card of a published draft; sits first in the body, as in the demo. */
  publication?: ReactNode;
}) {
  const bodyComposition = useRef<string | null>(null);
  const bodySettlement = useRef<{ timer: number; field?: HTMLTextAreaElement } | null>(null);
  const releaseComposition = useEffectEvent(() => compose(false));
  useEffect(() => () => {
    if (bodySettlement.current) window.clearTimeout(bodySettlement.current.timer);
    if (bodyComposition.current !== null) releaseComposition();
  }, []);
  const [bodyInput, setBodyInput] = useState<{ paragraphId: string; text: string } | null>(null);
  function updateBodyText(id: string, text: string) {
    if (document.paragraphs.find(paragraph => paragraph.id === id)?.text === text) return;
    edit({ ...document, paragraphs: document.paragraphs.map(paragraph =>
      paragraph.id === id ? { ...paragraph, text } : paragraph
    ) });
  }
  function finishBodyComposition(id: string, text?: string) {
    if (bodyComposition.current !== id) return;
    bodyComposition.current = null;
    if (bodySettlement.current) window.clearTimeout(bodySettlement.current.timer);
    bodySettlement.current = null;
    setBodyInput(null);
    if (text !== undefined) updateBodyText(id, text);
    compose(false);
  }
  function settleBodyComposition(id: string, field?: HTMLTextAreaElement) {
    if (bodyComposition.current !== id) return;
    if (bodySettlement.current) window.clearTimeout(bodySettlement.current.timer);
    bodySettlement.current = { field, timer: window.setTimeout(() => finishBodyComposition(id, field?.value), 0) };
  }
  const cover = document.pages.find(page => page.kind === 'cover');
  const coverCandidate = draftInputs.cover;
  const noteCandidate = draftInputs.note;
  const tags = tagsDraft.split(/\s+/u).filter(Boolean);
  const charCount = Array.from(document.paragraphs.map(p => p.text).join('')).length;
  const stepOf = (id: string) => document.paragraphSteps.find(tag => tag.paragraphId === id)?.step;
  function setStep(id: string, step: Step | '') {
    const rest = document.paragraphSteps.filter(tag => tag.paragraphId !== id);
    edit({ ...document, paragraphSteps: step ? [...rest, { paragraphId: id, step }] : rest });
  }
  function setCoverTitle(title: string) {
    const next = withCoverTitle(document, title);
    if (next !== document) edit(next);
  }
  function addCandidate(kind: 'cover' | 'note') {
    const value = (kind === 'cover' ? coverCandidate : noteCandidate).trim();
    const candidates = kind === 'cover' ? document.coverTitleCandidates : document.noteTitleCandidates;
    if (!value || candidates.includes(value) || candidates.length >= 20 || Array.from(value).length > (kind === 'cover' ? 10 : 200)) return;
    edit(kind === 'cover' ? { ...document, coverTitleCandidates: [...candidates, value] } : { ...document, noteTitleCandidates: [...candidates, value] });
    onDraftInputs({ ...draftInputs, [kind]: '' });
  }
  return <section className="editor" aria-label="正文编辑">
    <div className="ed-head">
      {accounts
        ? <AccountPicker accounts={accounts} value={document.accountRef} mark={Array.from(accountName ?? '未')[0] ?? '未'} name={accountName ?? (document.accountRef ? '账号未知' : '未选择账号')} onPick={accountRef => edit({ ...document, accountRef })} />
        : <span className="acc-btn"><span className="avatar">{Array.from(accountName ?? '未')[0]}</span>{accountName ?? (document.accountRef ? '账号读取中' : '未选择账号')}</span>}
      {accountChip}
      <IdeaBoxLink document={document} ideas={ideas} state={ideaState} edit={edit} openAnchor={onOpenAnchor} onOpenDesk={onOpenDesk} compose={compose} name={draftInputs.idea} onNameChange={idea => onDraftInputs({ ...draftInputs, idea })} />
      {edMeta}
      <span className="grow" />
      {tools}
      <ReviewEntry key={workId} rail={reviewRail} draft={document} isComposing={isComposing} pendingInput={bodyInput !== null} />
    </div>
    <div className="ed-scroll">
      <div className="ed-inner">
        {publication}
        {document.angle ? <div className="intent"><span>选题意图</span><b>{document.angle}</b></div> : null}
        {related}
        <div className="cover-row">
          <div>
            {cover && workId ? <button type="button" className="cover" onClick={onCover} aria-label="查看封面">
              <CoverCanvas page={cover} workId={workId} quiet />
              <span className="cover-tag">{document.coverAi === true ? 'AI 作图' : document.coverAi === false ? '实拍' : '来源未记录'}</span>
            </button> : <button type="button" className="cover empty" onClick={onCover} aria-label="设置封面"><span className="cover-title">设置封面</span></button>}
            {cover && <div className="cover-actions"><ActionButton variant="quiet" onClick={onCover}>{cover.assetId ? '换一张底图' : '设置封面'}</ActionButton></div>}
          </div>
          <div className="cover-fields">
            <div>
              <label className="lbl" htmlFor="f-cover">封面大字 <span className="count">{Array.from(cover?.title ?? '').length}/10</span></label>
              <div className="cover-entry">
                <input className="input" id="f-cover" aria-label="封面大字" value={cover?.title ?? ''} disabled={!cover && document.pages.length >= 30} onCompositionStart={() => compose(true)} onCompositionEnd={() => compose(false)} onChange={event => setCoverTitle(event.target.value)} />
                <span className="cand-tools">{coverActions}</span>
              </div>
              <div className="cands" aria-label="封面大字候选">
                {coverCandidates}
                {document.coverTitleCandidates.map((candidate, index) => <span key={`${index}-${candidate}`}><button type="button" className="cand" disabled={!cover && document.pages.length >= 30} aria-pressed={candidate === cover?.title} onClick={() => setCoverTitle(candidate)}>{candidate} <span className="count" aria-hidden="true">{Array.from(candidate).length}</span></button><button type="button" aria-label={`删除封面候选 ${candidate}`} onClick={() => edit({ ...document, coverTitleCandidates: document.coverTitleCandidates.filter((_, i) => i !== index) })}>×</button></span>)}
                <details><summary>添加封面候选</summary><div className="field-row"><input className="input" aria-label="新封面候选" value={coverCandidate} onCompositionStart={() => compose(true)} onCompositionEnd={() => compose(false)} onChange={event => onDraftInputs({ ...draftInputs, cover: event.target.value })} placeholder="手动添加，最多 10 字" /><ActionButton onClick={() => addCandidate('cover')} disabled={!coverCandidate.trim() || Array.from(coverCandidate.trim()).length > 10 || document.coverTitleCandidates.length >= 20}>添加候选</ActionButton></div></details>
              </div>
            </div>
            <div>
              <label className="lbl" htmlFor="f-title">笔记标题 <span className="count">{Array.from(document.title).length}/20</span></label>
              <div className="field-row">
                <input className="input" id="f-title" aria-label="正文标题" placeholder="标题" value={document.title} onChange={e => edit({ ...document, title: e.target.value })} onCompositionStart={() => compose(true)} onCompositionEnd={() => compose(false)} />
                {noteTitleActions}
              </div>
              <div className="cands" aria-label="笔记标题候选">
                {noteCandidates}
                {document.noteTitleCandidates.map((candidate, index) => <span key={`${index}-${candidate}`}><button type="button" className="cand" aria-pressed={candidate === document.title} onClick={() => edit({ ...document, title: candidate })}>{candidate}</button><button type="button" aria-label={`删除标题候选 ${candidate}`} onClick={() => edit({ ...document, noteTitleCandidates: document.noteTitleCandidates.filter((_, i) => i !== index) })}>×</button></span>)}
                <details><summary>添加笔记标题候选</summary><div className="field-row"><input className="input" aria-label="新标题候选" value={noteCandidate} onCompositionStart={() => compose(true)} onCompositionEnd={() => compose(false)} onChange={event => onDraftInputs({ ...draftInputs, note: event.target.value })} placeholder="手动添加标题候选" /><ActionButton onClick={() => addCandidate('note')} disabled={!noteCandidate.trim() || Array.from(noteCandidate.trim()).length > 200 || document.noteTitleCandidates.length >= 20}>添加候选</ActionButton></div></details>
              </div>
            </div>
          </div>
        </div>
        {titleNotes}
        <div className="body-head"><h3 className="h-sec">正文</h3><span className="aux">约 <b>{charCount}</b> 字 · <b>{document.paragraphs.length}</b> 段{document.experienceSlots.length ? <> · 来自经历库 <b>{document.experienceSlots.length}</b> 段</> : null}</span></div>
        <div className="paras">
          {document.paragraphs.map((p, i) => {
            const step = stepOf(p.id);
            const continued = !!step && (i > 0 ? stepOf(document.paragraphs[i - 1]!.id) === step : false);
            return (
            <div key={p.id} className="para">
              <div className={`para-label${continued ? ' cont' : ''}`} title={`第 ${i + 1} 段${step ? ` · ${stepNames[step]}` : ''}`}>{step ? stepNames[step] : i + 1}</div>
              <div className="para-main">
                <textarea
                  className="para-text"
                  aria-label={`正文第 ${i + 1} 段`}
                  placeholder="写下这一段…"
                  readOnly={document.experienceGaps.includes(p.id)}
                  value={bodyInput?.paragraphId === p.id ? bodyInput.text : p.text}
                  onCompositionStart={event => {
                    const previous = bodyComposition.current;
                    if (previous !== null) finishBodyComposition(previous, bodySettlement.current?.field?.value);
                    bodyComposition.current = p.id;
                    setBodyInput({ paragraphId: p.id, text: event.currentTarget.value });
                    compose(true);
                  }}
                  onCompositionEnd={event => {
                    if (!event.data) {
                      finishBodyComposition(p.id);
                      return;
                    }
                    // Chromium can deliver the final input after compositionend.
                    settleBodyComposition(p.id, event.currentTarget);
                  }}
                  onBlur={() => { if (bodySettlement.current === null) settleBodyComposition(p.id); }}
                  onChange={event => {
                    const text = event.currentTarget.value;
                    if (bodyComposition.current === p.id) setBodyInput({ paragraphId: p.id, text });
                    else updateBodyText(p.id, text);
                  }}
                  onSelect={(e) => textSelection(p.id, e.currentTarget)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && !isComposing()) {
                      // Keep edits to an experience together until a source-aware split operation exists.
                      if (document.experienceSlots.some(slot => slot.paragraphId === p.id)) return;
                      e.preventDefault();
                      const t = e.currentTarget;
                      const id = crypto.randomUUID();
                      edit(splitParagraph(document, p.id, t.selectionStart, t.selectionEnd, id));
                      window.setTimeout(() => window.document.querySelector<HTMLTextAreaElement>(`[data-paragraph="${id}"]`)?.focus(), 0);
                    }
                  }}
                  data-paragraph={p.id}
                />
                <div className="para-meta">
                  {document.experienceSlots.some(slot => slot.paragraphId === p.id) ? <span className="src exp"><span className="dot ok" />来源：经历库 · 使用前重新核验</span> : null}
                  {document.derivedSources.some(source => source.target.kind === 'paragraph' && source.target.paragraphId === p.id) ? <span className="src"><span className="dot info" />已记录参考来源 · 来源不可用时本段会暂时隐藏</span> : null}
                  <span className="para-tools">
                    {document.uses.filter((u) => u.target.kind === "paragraph" && u.target.paragraphId === p.id).map((u) => <span key={u.id} className="aux">{u.contentOrigin === "expression" ? "我的表达" : "原文摘录"} · {u.state === "current" ? "当前使用" : u.state === "modified" ? "已手动修改" : "需要核验"}</span>)}
                    <span className="para-step"><SelectField compact label={`第 ${i + 1} 段的步骤`} value={step ?? ''} options={STEP_OPTIONS} onChange={value => setStep(p.id, value as Step | '')} /></span>
                    <button type="button" onClick={() => edit({
                      ...document,
                      paragraphs: document.paragraphs.filter((x) => x.id !== p.id),
                      experienceSlots: document.experienceSlots.filter(slot => slot.paragraphId !== p.id),
                      experienceGaps: document.experienceGaps.filter(id => id !== p.id),
                      derivedSources: document.derivedSources.filter(source => source.target.kind !== 'paragraph' || source.target.paragraphId !== p.id),
                      uses: document.uses.filter((u) => u.target.kind !== "paragraph" || u.target.paragraphId !== p.id),
                      paragraphSteps: document.paragraphSteps.filter(tag => tag.paragraphId !== p.id),
                    })}>删除这一段</button>
                  </span>
                </div>
              </div>
            </div>
            );
          })}
        </div>
        <button type="button" className="add-para" onClick={() => edit({ ...document, paragraphs: [...document.paragraphs, { id: crypto.randomUUID(), text: "" }] })}>＋ 继续写一段</button>
        <ExperiencePicker document={document} edit={edit} />
        <div className="tags-row">
          {tags.map((tag, index) => <span key={`${tag}-${index}`} className={tags.indexOf(tag) !== index ? "tag dup" : "tag"}>#{tag}<button type="button" aria-label={`删除话题 #${tag}`} onClick={() => onTagsChange(tags.filter((_, i) => i !== index).join(' '))}>×</button></span>)}
          <input className="tag-add" aria-label="确认发布标签" placeholder="＋ 话题，空格分隔" value={tagsDraft} onCompositionStart={() => compose(true)} onCompositionEnd={() => compose(false)} onChange={(e) => onTagsChange(e.target.value)} />
        </div>
      </div>
    </div>
    {footer}
  </section>;
}
