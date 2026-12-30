import { originalReference, recordUse, rememberOriginal } from './library/lastUse';
import { useHandoffs, workHref } from './handoffHistory';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Link, useBlocker, useLocation, useNavigate, useSearchParams } from 'react-router';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { printable, prepareSplit } from './editions/graphics';
import { ActionButton } from '../../shared/ActionButton';
import { EmptyState } from '../../shared/EmptyState';
import { InlineNotice } from '../../shared/InlineNotice';
import { SelectField } from '../../shared/SelectField';
import { useDiscoveryReturn } from '../insights/discoveryReturn';
import type { Spot } from '../workbench/deskLayout';
import { ReviewPanel } from '../workbench/review/ReviewPanel';
import type { DraftLine, ReviewFinding } from '../workbench/review/inspectDraft';
import { pickKey, writingUrl, type Material, type Paragraph, type Plan, type Resolved, type Slot } from './api';
import { combination, orderedMaterials, organize, type Suggestion } from './organize';
import { displayLimits, materialLabel, readableParagraphs, recheckedSources, slotLabel } from './presentation';
import { WritingCanvas } from './WritingCanvas';
import { FocusDesk } from '../../shared/FocusDesk';
import { EditionMenu, GraphicDelivery, MemoAction } from './editions';
import { WritingMethods } from './methods/WritingMethods';
import { useWritingAssets } from './useWritingAssets';
import { describe, type Guide } from './methods/guides';
import methodCss from './methods/Methods.module.css';
import { QuickSwitch } from './QuickSwitch';
import { ImmersiveFeed, useLibrary, WritingLibrary, type LibraryItem } from './library';
import { EvidenceCount, EvidenceProvider, EvidenceToolbar, rankEvidence, useEvidence } from './evidence';
import { sceneTerms } from './library/model';
import { FlowPaper } from './FlowPaper';
import { insertExtract, type Cursor } from './draftFlow';
import css from './Studio.module.css';
import { WritingSourceIndex } from './WritingSourceIndex';
import { RelatedMaterials, type Candidate } from './RelatedMaterials';
import { ReplaceMaterial } from './ReplaceMaterial';
import { HandoffDialog, SourceDetails, WritingDialog } from './WritingDialogs';
import { useWritingEditor } from './useWritingEditor';
import styles from './Writing.module.css';

type Pane = 'write' | 'materials' | 'preview' | 'canvas';
const positions = (Object.keys(slotLabel) as Slot[]).map(value => ({ value, label: slotLabel[value] }));
const slots = [{ value: '' as const, label: '待用' }, ...positions];
const referenceSlots = [{ value: '' as const, label: '表达参考' }, ...positions];
const saveLabel = { saved: '已保存', dirty: '未保存', saving: '正在保存', failed: '保存未完成', conflict: '版本冲突' };

function afterParagraph(paragraphs: Paragraph[], id: string, direction: -1 | 1) {
  const index = paragraphs.findIndex(paragraph => paragraph.id === id);
  if (index < 0 || !paragraphs[index + direction]) return paragraphs;
  const next = [...paragraphs];
  const [paragraph] = next.splice(index, 1);
  next.splice(index + direction, 0, paragraph!);
  return next;
}

function ReviewReference({ item, topic }: { item: ReviewFinding; topic: string }) {
  const { library, onRequestLibrary, inspect, paragraphs } = useEvidence();
  const [open, setOpen] = useState(false);
  const command = item.kind === '执行条件' ? '边界' : item.kind === '承诺兑现' ? '反例' : '追问';
  const matches = open ? rankEvidence(library.items, command, topic + ' ' + item.quote).slice(0, 3) : [];
  return <details onToggle={event => {
    setOpen(event.currentTarget.open);
    if (event.currentTarget.open) onRequestLibrary?.();
  }}>
    <summary>查读者原话 · {command}</summary>
    <p>仅供核对，不参与审稿判断。</p>
    {matches.length ? matches.map(row => <button className={css.citation} key={row.id}
      onClick={() => inspect(item.anchor === 'title' ? paragraphs[0]!.id : item.anchor, row.id)}>{row.text}<small>查看出处 · {row.title}</small></button>) :
      <p>{library.readerLoading ? '正在核对读者原话…' : library.readerError || '已加载的原话中没有合适片段，可到评论库按场景查找。'}</p>}
  </details>;
}

function PlanReview({ draft, onLocate, onClose }: {
  draft: Plan;
  onLocate: (anchor: string) => void;
  onClose: () => void;
}) {
  const readable = new Set(readableParagraphs(draft));
  const hidden: string[] = [];
  const lines: DraftLine[] = [{ id: 'title', kind: 'title', text: draft.title }];
  for (const paragraph of draft.document.paragraphs) {
    const visible = readable.has(paragraph) && (!paragraph.material_id ||
      draft.document.materials.some(material => material.id === paragraph.material_id));
    if (!visible) hidden.push(paragraph.id);
    // Blank placeholders preserve the editor's paragraph numbering.
    lines.push({ id: paragraph.id, kind: 'body', text: visible ? paragraph.text : '' });
  }
  return <>
    <p className={styles.status}>仅含可见段落，素材批注和画布不参与审稿。{hidden.length > 0 && '已跳过来源不可用的段落。'}</p>
    {/* Drop the old quotations as soon as a source becomes unavailable. */}
    <ReviewPanel textOnly key={JSON.stringify([draft.plan_ref, hidden])} lines={lines} reference={item => <ReviewReference item={item} topic={draft.title} />} onLocate={onLocate} onClose={onClose} />
  </>;
}

export function WritingEditor({ initial, role, onSaved, memberRef }: { initial: Plan; role: string; memberRef: string; onSaved: (plan: Plan) => void }) {
  const editor = useWritingEditor(initial, onSaved);
  const [query] = useSearchParams();
  const requested = query.get('publication');
  const [previous] = useState(() => originalReference(memberRef,initial));
  const publication = requested || previous;
  useEffect(() => {
    if (requested) rememberOriginal(memberRef,initial,requested);
  }, [memberRef,initial,requested]);
  const focusAsset = query.get('collect') || undefined;
  const [active, setActive] = useState(!!requested || !!focusAsset);
  const library = useLibrary(editor.checking || editor.sourceFailed ? null : editor.draft, active, memberRef, role, { publication, focusAsset });
  function activate() {
    if (active) return;
    setActive(true);
    const term = sceneTerms([library.topic, ...readableParagraphs(editor.draft).slice(1, 3).map(row => row.text)].join(' '))[0];
    if (term) library.search(term);
  }
  return <EvidenceProvider draft={editor.draft} library={library} owner={memberRef} onRequestLibrary={activate}>
    <WritingSurface memberRef={memberRef} role={role} editor={editor} library={library} activate={activate} />
  </EvidenceProvider>;
}

function WritingSurface({ editor, role, memberRef, library, activate }: {
  memberRef: string;
  editor: ReturnType<typeof useWritingEditor>;
  role: string;
  library: ReturnType<typeof useLibrary>;
  activate: () => void;
}) {
  const { draft, edit } = editor;
  const [params, setParams] = useSearchParams();
  const requestedMaterial = params.get('material');
  const [pane, setPane] = useState<Pane>(requestedMaterial ? 'materials' : params.get('delivery') === '1' ? 'preview' : 'write');
  const [sourceId, setSourceId] = useState<string | null>(null);
  const [targetSlot, setTargetSlot] = useState<Slot>();
  const [materialFocus, setMaterialFocus] = useState<string | null>(requestedMaterial);
  const [retired, setRetired] = useState<string[]>([]);
  const [replacement, setReplacement] = useState<Material | null>(null);
  const [handoff, setHandoff] = useState(false);
  const [compare, setCompare] = useState(false);
  const [copied, setCopied] = useState<{ text: string; ids: string[] } | null>(null);
  const [notice, setNotice] = useState('');
  const [copying, setCopying] = useState(false);
  const panel = useRef<HTMLDivElement>(null);
  const addFocus = useRef<string | null>(null);
  const reviewTrigger = useRef<HTMLButtonElement>(null);
  const titleInput = useRef<HTMLTextAreaElement>(null);
  const [reviewOpen, setReviewOpen] = useState(false);
  const [forkDestination, setForkDestination] = useState<string | null>(null);
  const navigate = useNavigate();
  const { state: routeState } = useLocation();
  const pendingEdits = editor.dirty || editor.needsCheck || editor.status === 'saving';
  const blocked = useBlocker(pendingEdits);
  useEffect(() => {
    if (!requestedMaterial || pane !== 'write' || pendingEdits) return;
    const next = new URLSearchParams(params);
    next.delete('material');
    setParams(next, { replace: true, state: routeState, preventScrollReset: true });
  }, [requestedMaterial, pane, pendingEdits, params, setParams, routeState]);
  useEffect(() => {
    if (forkDestination && !pendingEdits) void navigate(forkDestination, { state: routeState });
  }, [forkDestination, navigate, pendingEdits, routeState]);
  const { plan_ref: planId, domain_ref: domain, document: doc } = draft;
  const assets = useWritingAssets(memberRef, domain);
  const guide = assets.items.find(item => item.kind === 'guide' && item.key === planId);
  const method = guide?.kind === 'guide' ? guide.value : undefined;

  async function applyMethod(next?: Guide) {
    const ok = next ? await assets.put({kind:'guide',key:planId,value:next}) : await assets.remove('guide',planId);
    setTool(null);
    if (!ok) setNotice('本篇写法未能同步，请重新打开写法库后重试。');
  }
  async function collect(text: string) {
    const ok = await library.remember(text);
    setNotice(ok ? '已存入「我的积累」，输入 @ 可找回。' : '手记未能同步，请检查网络后重试。');
  }
  const sources = new Map(draft.sources.map(source => [source.material_id, source]));
  const ranked = organize(draft);
  const suggestions = new Map(ranked.map(suggestion => [suggestion.materialId, suggestion]));
  const ordered = orderedMaterials(draft, ranked);
  const adopted = new Set(doc.paragraphs.flatMap(paragraph => paragraph.material_id ? [paragraph.material_id] : []));
  const arrangement = combination(draft);
  const discovery = useDiscoveryReturn(domain, planId);

  useLayoutEffect(() => {
    if (pane !== 'materials' || !materialFocus) return;
    const cards = panel.current?.querySelectorAll<HTMLElement>('[data-writing-material]');
    const card = cards && Array.from(cards).find(item => item.dataset.writingMaterial === materialFocus);
    card?.focus({ preventScroll: true });
    card?.scrollIntoView?.({ block: 'nearest' });
  }, [pane, materialFocus]);

  useLayoutEffect(() => {
    if (!addFocus.current || pane !== 'write') return;
    panel.current?.querySelector<HTMLTextAreaElement>(`textarea[id="${addFocus.current}"]`)?.focus();
    addFocus.current = null;
  }, [pane, doc.paragraphs]);

  function show(next: Pane) {
    setTool(null);
    setTargetSlot(undefined);
    setPane(next);
    if (next !== 'write') { setReviewOpen(false); setShelf(null); }
    panel.current?.parentElement?.scrollTo?.(0, 0);
    setNotice('');
    setCopied(null);
    if (next === 'preview') void editor.recheck();
  }

  function locateReview(anchor: string) {
    if (editor.composing) return;
    const field = anchor === 'title' ? titleInput.current :
      Array.from(panel.current?.querySelectorAll('textarea') ?? []).find(item => item.id === 'writing-paragraph-' + anchor);
    field?.focus();
    field?.select();
    field?.scrollIntoView?.({ block: 'center' });
  }

  function source(id: string) {
    setSourceId(id);
    void editor.recheck();
  }

  function changeMaterial(id: string, change: Partial<Material>) {
    edit(current => ({ ...current, document: { ...current.document,
      materials: current.document.materials.map(material => material.id === id ? { ...material, ...change } : material),
    } }));
  }

  function moveCard(id: string, point: Spot) {
    edit(current => ({ ...current, document: { ...current.document, layout: { ...current.document.layout, [id]: point } } }));
  }

  function addParagraph(material?: Material) {
    if (doc.paragraphs.length >= 256) return;
    if (material) {
      const linked = sources.get(material.id);
      if (linked?.state !== 'available' || linked.expression_only || material.usage === 'reference_only') return;
    }
    const id = crypto.randomUUID();
    addFocus.current = `writing-paragraph-${id}`;
    show('write');
    edit(current => {
      const paragraph = { id, text: '', material_id: material?.id ?? null };
      return { ...current, document: { ...current.document,
        paragraphs: material?.slot === 'opening' ? [paragraph, ...current.document.paragraphs] : [...current.document.paragraphs, paragraph],
        materials: current.document.materials.map(item => material?.id === item.id ? { ...item, usage: 'adopted' } : item),
      } };
    });
  }

  function removeParagraph(paragraph: Paragraph) {
    const material = paragraph.material_id;
    edit(current => ({ ...current, document: { ...current.document,
      paragraphs: current.document.paragraphs.filter(item => item.id !== paragraph.id),
      materials: current.document.materials.map(item => item.id === material && item.usage === 'adopted'
        && !current.document.paragraphs.some(other => other.id !== paragraph.id && other.material_id === material) ? { ...item, usage: 'candidate' } : item),
    } }));
    if (material) setNotice('这项素材已放回备选。');
  }

  function removeMaterial(material: Material) {
    if (adopted.has(material.id)) return;
    edit(current => ({ ...current, expression_pins: current.expression_pins?.filter(pin => pin.material_id !== material.id),
      sources: current.sources.filter(source => source.material_id !== material.id),
      document: { ...current.document,
        materials: current.document.materials.filter(item => item.id !== material.id),
        layout: Object.fromEntries(Object.entries(current.document.layout).filter(([id]) => id !== material.id)),
      },
    }));
    setNotice('已从这份写案移出。');
  }

  function addMaterial(candidate: Candidate) {
    if (doc.materials.length >= 64) return;
    const key = pickKey(candidate.material.source, candidate.pin, targetSlot);
    const duplicate = doc.materials.find(material =>
      pickKey(material.source, draft.expression_pins?.find(pin => pin.material_id === material.id), material.slot) === key);
    if (duplicate) { openMaterial(duplicate.id, 'material'); return; }
    const id = crypto.randomUUID();
    const source = candidate.source && { ...candidate.source, material_id: id };
    edit(current => ({ ...current, sources: source ? [...current.sources, source] : current.sources,
      expression_pins: candidate.pin ? [...(current.expression_pins ?? []), { ...candidate.pin, material_id: id }] : current.expression_pins,
      document: { ...current.document, materials: [...current.document.materials, { ...candidate.material, id, slot: targetSlot ?? candidate.material.slot }] },
    }));
    setMaterialFocus(id);
    if (targetSlot) show('canvas');
    setNotice(targetSlot ? '已放入画布 · ' + slotLabel[targetSlot] : '已加入本篇备选素材。');
  }

  function replaceMaterial(candidate: Candidate, choice: 'keep' | 'detach') {
    if (!replacement) return;
    const old = replacement;
    const oldSource = sources.get(old.id);
    const linked = doc.paragraphs.some(paragraph => paragraph.material_id === old.id);
    if (choice === 'detach' && linked && (oldSource?.state !== 'available' || oldSource.expression_only)) return;
    const duplicate = draft.document.materials.find(material => material.id !== old.id &&
      pickKey(material.source, draft.expression_pins?.find(pin => pin.material_id === material.id), material.slot)
        === pickKey(candidate.material.source, candidate.pin, old.slot));
    if (choice === 'keep' && duplicate) { setReplacement(null); openMaterial(duplicate.id, 'material'); return; }
    if (choice === 'keep' && doc.materials.length >= 64) return;
    const id = duplicate?.id ?? crypto.randomUUID();
    const next: Material = {
      id, slot: old.slot, source: candidate.material.source,
      usage: candidate.material.usage === 'reference_only' || candidate.source?.expression_only ? 'reference_only' : 'candidate',
    };
    const newSource = !candidate.historical && candidate.source && { ...candidate.source, material_id: id };
    edit(current => {
      const keeping = choice === 'keep';
      const layout = { ...current.document.layout };
      if (!keeping) {
        const oldSpot = layout[old.id];
        if (oldSpot && !duplicate) layout[id] = oldSpot;
        delete layout[old.id];
      }
      const pins = current.expression_pins?.filter(pin => keeping || pin.material_id !== old.id);
      return { ...current,
        expression_pins: candidate.pin && !duplicate ? [...(pins ?? []), { ...candidate.pin, material_id: id }] : pins,
        sources: [...current.sources.filter(source => keeping || source.material_id !== old.id), ...(newSource && !duplicate ? [newSource] : [])],
        document: {
          layout,
          materials: keeping ? [...current.document.materials, next] : duplicate
            ? current.document.materials.filter(item => item.id !== old.id)
            : current.document.materials.map(item => item.id === old.id ? next : item),
          paragraphs: keeping ? current.document.paragraphs : current.document.paragraphs.map(paragraph =>
            paragraph.material_id === old.id ? { ...paragraph, material_id: null } : paragraph),
        },
      };
    });
    setReplacement(null);
    openMaterial(id, 'material');
    setNotice(choice === 'keep' ? '已放入新素材，原段落仍保留原出处。' : '素材已替换，已有段落文字保留。');
  }

  async function copyArrangement() {
    if (copying || !arrangement) return;
    setCopying(true);
    setCopied(null);
    setNotice('');
    try {
      const latest = await editor.recheck();
      const checked = latest && combination({ ...draft, sources: recheckedSources(draft, latest) });
      if (!checked || checked.text !== arrangement.text || arrangement.materialIds.some(id => !checked.materialIds.includes(id))) {
        setNotice('部分素材无法核对，请查看出处后重试。');
        return;
      }
      try {
        await navigator.clipboard.writeText(checked.text);
        setNotice('已复制对照方法。');
      } catch {
        setCopied({ text: checked.text, ids: checked.materialIds });
        setNotice('请选择下方建议并手工复制。');
      }
    } finally {
      setCopying(false);
    }
  }

  async function copy() {
    if (copying) return;
    setCopying(true);
    setCopied(null);
    setNotice('');
    try {
      const latest = await editor.recheck();
      if (!latest) { setNotice('未能核对来源，请重试复制。'); return; }
      const paragraphs = readableParagraphs(draft, recheckedSources(draft, latest));
      const text = [draft.title, ...paragraphs.map(paragraph => paragraph.text)].filter(value => value.trim()).join('\n\n');
      if (!text) { setNotice('没有可以复制的内容。'); return; }
      const hidden = paragraphs.length < doc.paragraphs.length;
      try {
        await navigator.clipboard.writeText(text);
        setNotice(hidden ? '已复制可用内容，失效来源未带出。' : '已复制写案。');
      } catch {
        setCopied({ text, ids: paragraphs.flatMap(paragraph => paragraph.material_id ? [paragraph.material_id] : []) });
        setNotice(hidden ? '请选择下方可用内容手工复制，失效来源未带出。' : '请选择下方文字手工复制。');
      }
    } finally { setCopying(false); }
  }

  function openMaterial(id: string, action: 'material' | 'source') {
    if (action === 'source') source(id);
    else {
      setRetired(previous => previous.filter(item => item !== id));
      show('materials');
      setMaterialFocus(id);
    }
  }

  const usedProfiles = new Set(draft.sources.filter(item => item.profile_ref && adopted.has(item.material_id)).map(item => item.profile_ref));
  const title = draft.title.trim() || '未命名写案';
  const count = readableParagraphs(draft).reduce((total, p) => total + Array.from(p.text.trim()).length, 0);
  const [activeParagraph, setActiveParagraph] = useState<string>();
  const cursor = useRef<Cursor | undefined>(undefined);
  const [help, setHelp] = useState(false);
  const [shelf, setShelf] = useState<'search' | 'feed' | 'collection' | 'history' | null>(params.has('collect') ? 'collection' : params.get('publication') ? 'history' : null);
  const { attach, fields, unlink } = useEvidence();
  const [tool, setTool] = useState<'titles' | 'graphics' | 'methods' | null>(null);
  const [prepared, setPrepared] = useState<ReturnType<typeof prepareSplit>>();
  const [immersive, setImmersive] = useState(false);
  function immerse() {
    activate();
    setImmersive(true);
  }
  function openTool(next: typeof tool, split = false) {
    setPrepared(split ? prepareSplit(draft) : undefined);
    if (!pageOpen) show('write');
    setReviewOpen(false);
    setShelf(null);
    if (next === 'titles') setProposed(draft.title);
    setTool(next === tool ? null : next);
  }
  const [titleIdeas, setTitleIdeas] = useState<string[]>([]);
  const [shortView, setShortView] = useState(false);
  const [proposed, setProposed] = useState('');
  const [wide, setWide] = useState(false);
  const [lastShelf, setLastShelf] = useState<'search' | 'feed' | 'collection' | 'history'>(library.history.publication ? 'history' : 'search');
  const pageOpen = pane === 'write';

  function openShelf(mode: typeof shelf) {
    if (mode) {
      setTool(null);
      activate();
      setLastShelf(mode);
      setReviewOpen(false);
      if (!pageOpen) show('write');
    }
    if (!mode) {
      const id = cursor.current?.id;
      if (id) fields.current.get(id)?.focus({ preventScroll: true });
    }
    setShelf(mode);
  }

  function attachHere(item: LibraryItem) {
    const id = cursor.current?.id;
    const target = visibleRows.find(p => p.id === id) ?? visibleRows.at(-1);
    if (!target?.text.trim()) { setNotice('先写下一段想法，再挂段旁证据。'); return; }
    attach(target.id, item);
  }

  function insert(item: LibraryItem, at = cursor.current) {
    if (editor.composing) return;
    const result = insertExtract(draft, at, item);
    if (!result) { setNotice('未插入。请核对来源权限、段落长度和素材上限。'); return; }
    if (at && at.start && result.plan.document.paragraphs.length > doc.paragraphs.length &&
        at.end < (doc.paragraphs.find(p => p.id === at.id)?.text.length ?? 0)) unlink(at.id);
    edit(() => result.plan);
    recordUse(memberRef, draft, [item.id]);
    setNotice(item.candidate ? '已按落点摘入，保留出处。交接只带自写段落。' : '已插入，可撤销。');
    requestAnimationFrame(() => {
      const field = fields.current.get(result.id);
      field?.focus();
      field?.setSelectionRange(result.offset, result.offset);
    });
  }

  function audit() {
    setTool(null);
    setShelf(null);
    if (!pageOpen) show('write');
    setReviewOpen(!reviewOpen);
  }

  useEffect(() => {
    let alt = false;
    function keys(event: KeyboardEvent) {
      if (event.defaultPrevented || event.isComposing || event.keyCode === 229 || editor.composing ||
          document.querySelector('dialog[open], [role="dialog"][aria-modal="true"], [role="listbox"]')) return;
      const meta = event.metaKey || event.ctrlKey;
      if (event.key === 'Alt' && !event.repeat && pageOpen) { alt = true; return; }
      if (event.key !== 'Alt') alt = false;
      if (meta && event.key.toLowerCase() === 'k') openShelf('search');
      else if (meta && event.key.toLowerCase() === 's') void editor.save();
      else if (meta && event.shiftKey && event.key === 'Enter') openShelf(shelf ? null : lastShelf);
      else if (event.key === 'Escape' && tool) setTool(null);
      else if (event.key === 'Escape' && shelf) openShelf(null);
      else return;
      event.preventDefault();
    }
    function up(event: KeyboardEvent) {
      if (alt && event.key === 'Alt') { alt = false; immerse(); }
    }
    window.addEventListener('keydown', keys);
    window.addEventListener('keyup', up);
    return () => { window.removeEventListener('keydown', keys); window.removeEventListener('keyup', up); };
  });
  const visibleRows = readableParagraphs(draft);
  const editRows = (paragraphs: Paragraph[]) => edit(current => ({ ...current, document: { ...current.document, paragraphs } }));
  const { receipts, unavailable } = useHandoffs(memberRef, domain, pane === 'preview');
  const transfers = receipts.filter(row => row.plan === planId);
  const header = <>
    <Link className={css.brand} to={writingUrl(domain)} state={routeState}><b aria-hidden>LI</b><span>我的创作</span></Link>
    <QuickSwitch memberRef={memberRef} plan={draft} />
    <button className={css.topic} aria-label="素材" title={title + ' · 本题材料'} onClick={() => show(pane === 'materials' ? 'write' : 'materials')}>
      <span>本篇素材</span> {doc.materials.length}
    </button>
    <EditionMenu plan={draft} save={editor.save} recheck={editor.recheck} onCreated={setForkDestination} />
  </>;
  const tabs = <>
    <button aria-pressed={pageOpen} onClick={() => show('write')}>写作</button>
    <button aria-label="看画布" aria-pressed={pane === 'canvas'} onClick={() => show('canvas')}>画布 <small>{doc.materials.length}</small></button>
    <button aria-label="预览写案" aria-pressed={pane === 'preview'} onClick={() => show('preview')}>预览</button>
  </>;
  const actions = <>
    <button className={css.small} onClick={() => openShelf('search')}><IntelligenceIcon name="search" size={14} />速搜 <kbd>⌘K</kbd></button>
    <button ref={reviewTrigger} className={css.audit} data-review-toggle="" aria-expanded={reviewOpen} disabled={editor.composing} onClick={audit}><IntelligenceIcon name="check" size={14} />发布前审稿</button>
    <button className={css.small} aria-label={editor.needsCheck ? '核实保存结果' : editor.status === 'failed' ? '重试保存' : '保存'}
      disabled={editor.composing || (!editor.dirty && !editor.needsCheck) || !!editor.conflict || editor.status === 'saving'}
      onClick={() => void editor.save()}><span role="status">{editor.needsCheck ? '核实保存结果' : editor.status === 'failed' ? '重试保存' : saveLabel[editor.status]}</span></button>
    <button className={css.help} aria-label="快捷键与使用指南" onClick={() => setHelp(true)}>?</button>
    <button className={css.deliver} onClick={() => {
      if (pane === 'preview') panel.current?.querySelector<HTMLElement>('[data-delivery-download]')?.focus();
      else show('preview');
    }}>{pane === 'preview' ? '定位下载 ↓' : '交付 →'}</button>
  </>;
  const rail = tool ? <div key={tool} className={css.tray}>
    <div className={css.meta}>
      <button className={css.small} onClick={() => setTool(null)}>← 回到写作</button>
      <div className={css.group}>
        <button className={css.small} aria-pressed={tool === 'methods'} onClick={() => openTool('methods')}><IntelligenceIcon name="list" size={14} />写法</button>
        <button className={css.small} aria-pressed={tool === 'titles'} onClick={() => openTool('titles')}><IntelligenceIcon name="edit" size={14} />标题</button>
        <button className={css.small} aria-pressed={tool === 'graphics'} onClick={() => openTool('graphics')}><IntelligenceIcon name="grid" size={14} />图文</button>
      </div>
    </div>
    {tool === 'methods' && <><h2>写法库</h2>
      <WritingMethods memberRef={memberRef} domain={domain} role={role} onApply={applyMethod} />
    </>}
    {tool === 'graphics' && <GraphicDelivery plan={draft} save={editor.save} recheck={editor.recheck} compact prepared={prepared} />}
    {tool === 'titles' && <>
      <h2>备选标题</h2>
      <label className={styles.formField}>本次写作的标题草案
        <input value={proposed} maxLength={200} onChange={event => setProposed(event.target.value)} />
      </label>
      {titleIdeas.map(value => <button className={css.idea} key={value} onClick={() => setProposed(value)}>{value}</button>)}
      <div className={styles.actions}>
        <ActionButton disabled={!proposed.trim()} onClick={() => {
          setTitleIdeas([...new Set([...titleIdeas, draft.title, proposed].filter(Boolean))]);
          edit(current => ({ ...current, title: proposed.trim() })); setTool(null);
        }}>用作标题</ActionButton>
        <ActionButton variant="quiet" disabled={!proposed.trim()} onClick={() => {
          setTitleIdeas([...new Set([...titleIdeas, proposed.trim()])]); setProposed('');
        }}>留作备选</ActionButton>
      </div>
      <small>备选仅在本次编辑期间保留，选用后随正文保存。</small>
    </>}
  </div> : reviewOpen ? <div className={css.review}>
    <h2>发布前审稿</h2>
    <PlanReview draft={draft} onLocate={locateReview} onClose={() => {
      if (document.activeElement?.closest('[aria-label="发布前审稿"]')) reviewTrigger.current?.focus();
      setReviewOpen(false);
    }} />
    <MemoAction plan={draft} />
  </div> : shelf ? <WritingLibrary key={shelf} library={library} initialMode={shelf} onImmerse={immerse} focusAsset={params.get('collect') || undefined} onClose={() => openShelf(null)}
    contextText={visibleRows.find(p => p.id === activeParagraph)?.text} onPick={addMaterial} onInsert={item => insert(item)} onAttach={attachHere} /> : undefined;
  const footer = <>
    <div className={css.group}>
      <span>{count} 字</span>
      <button className={css.small} disabled={!editor.canUndo || editor.composing} onClick={editor.undo}>撤销</button>
      <Link className={css.secondary} {...discovery}>回发现找素材</Link>
    </div>
    <div className={css.group}>
      {shelf && <button className={css.small} onClick={() => setWide(!wide)}>{wide ? '还原宽度' : '放大参考'}</button>}
      <EvidenceCount />
      <button className={css.small} aria-pressed={shortView} onClick={() => { show('write'); setShortView(!shortView); }}>前三行</button>
      <button className={css.small} onClick={immerse}><kbd>⌥</kbd> 刷对标</button>
      <button className={css.small} onClick={() => openShelf(shelf ? null : lastShelf)}><kbd>⌘⇧↵</kbd> {shelf ? '专注' : lastShelf === 'history' && library.history.publication ? '查看原作' : '展开参考'}</button>
    </div>
  </>;
  return <>
    <FocusDesk label="写案编辑区" heading={header} tabs={tabs} actions={actions} aside={rail} paired={!!shelf || tool === 'graphics'} expanded={!!shelf && wide}
      asideLabel={reviewOpen ? '审稿建议' : '写作参考'} footer={footer} notices={<>
    {editor.message && <InlineNotice tone="error">{editor.message}</InlineNotice>}
    {editor.conflict && <InlineNotice tone="warning" action={<ActionButton onClick={() => setCompare(true)}>比较版本</ActionButton>}>
      服务器已有新版本，当前编辑仍保留在这里。
    </InlineNotice>}
    {editor.sourceFailed && <InlineNotice tone="warning" action={<ActionButton onClick={() => void editor.recheck()}>重新核对</ActionButton>}>
      未能核对来源，关联内容暂时隐藏。
    </InlineNotice>}
      {assets.importFailed && <div role="alert" className={css.notice}>
        部分旧积累未能同步，已保留在本机。
        <button type="button" className={css.small} onClick={assets.retry}>重新导入</button>
      </div>}
      {notice && <div className={css.notice} role="status">{notice}<button className={css.small} aria-label="关闭提示" onClick={() => setNotice('')}>×</button></div>}
    </>}>
      <div ref={panel} className={pane === 'canvas' ? css.canvas : pane === 'preview' ? css.delivery : css.paper}>
        {pane === 'canvas' && <section aria-label="写案无限画布">
          <WritingCanvas plan={draft} checking={editor.checking} focusCard={materialFocus} onTitle={title => edit(current => ({ ...current, title }))} onWrite={() => show('write')}
            onSlot={(id, slot) => changeMaterial(id, { slot })} onMoveCard={moveCard} onOpenCard={openMaterial} onFind={() => show('materials')} onSelectSlot={slot => {
              show('materials');
              setTargetSlot(slot);
            }} />
        </section>}
        {pageOpen && <>
          <div className={css.meta}>
            <div className={css.identity}><span>小红书图文</span>
              {library.accounts.length ? <SelectField compact label="参考账号经历" value={library.account?.ref || ''}
                options={[{ value: '', label: '个人写案' }, ...library.accounts.map(a => ({ value: a.ref, label: a.name }))]} onChange={library.setAccount} /> :
                <button className={css.small} onClick={() => openShelf('collection')}>个人写案 · 看积累 ⌄</button>}
            </div>
            <div className={css.group}>
              <EvidenceToolbar />
              <button className={css.small} aria-pressed={tool === 'methods'} onClick={() => openTool('methods')}><IntelligenceIcon name="list" size={14} />写法</button>
              <button className={css.small} aria-pressed={tool === 'titles'} onClick={() => openTool('titles')}><IntelligenceIcon name="edit" size={14} />标题</button>
              <button className={css.small} aria-pressed={tool === 'graphics'} onClick={() => openTool('graphics')}><IntelligenceIcon name="grid" size={14} />图文</button>
            </div>
          </div>
          <div className={css.titleRow}>
            <h1 aria-label={title}><textarea rows={1} ref={titleInput} aria-label="写案标题" value={draft.title} placeholder="写个标题" maxLength={200}
              onKeyDown={event => {
                if (event.key === 'Enter' && !event.nativeEvent.isComposing && event.keyCode !== 229) {
                  event.preventDefault();
                  if (!doc.paragraphs.length) addParagraph();
                  else fields.current.get(visibleRows[0]?.id ?? '')?.focus();
                }
              }}
              onCompositionStart={() => editor.compose(true)} onCompositionEnd={() => editor.compose(false)}
              onChange={event => edit(current => ({ ...current, title: event.target.value.replace(/[\r\n]+/g, ' ') }))} /></h1>
          </div>
          <div className={css.metrics}>
            <progress aria-label="标题字数" max={20} value={Array.from(draft.title).length} />
            <span title="标题建议控制在 20 字内">{Array.from(draft.title).length} / 20</span>
            <button className={css.small} onClick={() => openTool('titles')}><IntelligenceIcon name="refresh" size={13} />备选标题 {titleIdeas.length || ''}</button>
            {tool !== 'graphics' && <button className={css.small} disabled={!printable(draft).some(row => row.text.trim())}
              onClick={() => openTool('graphics', true)}><IntelligenceIcon name="frame-add" size={13} />一键拆图</button>}
          </div>
          {shortView && <div className={css.lead}><b>前三行预览</b><p>{visibleRows.map(p => p.text).join('\n') || '开始写作后在这里预览。'}</p></div>}
          {method && <div className={methodCss.guide}>
            <strong>{method.name}</strong><span>{describe(method)}</span>
            <button className={css.small} disabled={assets.busy} aria-label="收起写法提示" onClick={() => applyMethod()}>×</button>
          </div>}
          <FlowPaper onCollect={library.pocket.loading || assets.busy ? undefined : collect} draft={draft} cursor={cursor} onActive={setActiveParagraph} onEdit={editRows} checking={editor.checking}
            onCompose={editor.compose} onInsert={insert} onNotice={setNotice} onSource={material => source(material.id)}
            onRemove={removeParagraph} onMove={(id, direction) => editRows(afterParagraph(doc.paragraphs, id, direction))} />
          <button className={doc.paragraphs.length ? css.add : css.begin} disabled={doc.paragraphs.length >= 256}
            onClick={() => addParagraph()}>{doc.paragraphs.length ? '＋ 我来补写' : '写下第一句话，输入 / 找原声，@ 找积累…'}</button>
        </>}
        {pane === 'materials' && <div className={styles.panel}>
            <div className={styles.rowHeader}><h2>这篇的素材</h2><Link {...discovery}>继续选材</Link></div>
            {targetSlot && <div className={styles.rowHeader}>
              <strong>为「{slotLabel[targetSlot]}」选材料</strong>
              <ActionButton size="compact" variant="quiet" onClick={() => show('canvas')}>返回画布</ActionButton>
            </div>}
            {targetSlot && <RelatedMaterials plan={draft} onPick={addMaterial} />}
            {arrangement && <details className={styles.card} key={arrangement.materialIds.join(',')}>
              <summary>对照不同作品的素材</summary>
              <div className={styles.rowHeader}>
                <h3>逐条核对出处</h3>
                <ActionButton size="compact" busy={copying} onClick={() => void copyArrangement()}>复制建议</ActionButton>
              </div>
              <p>{arrangement.text}</p>
              <ul className={styles.materialList} aria-label="各自出处">{arrangement.materialIds.map(id => <li key={id}>
                <ActionButton size="compact" variant="quiet" onClick={() => source(id)}>
                  看出处 · {sources.get(id)?.title || '素材'} · {sources.get(id)?.text?.slice(0, 32) || '表达参考'}
                </ActionButton>
              </li>)}</ul>
              {copied && !editor.checking && !editor.sourceFailed && copied.ids.every(id => sources.get(id)?.state === 'available') && <textarea className={styles.copied} value={copied.text} onFocus={event => event.target.select()} readOnly rows={3} aria-label="手工复制建议" />}
            </details>}
            {doc.materials.length === 0 && <EmptyState kind="no_material" title="还没有素材">从发现选一条读者原话、作品或选题写法。</EmptyState>}
            {ordered.filter(material => !retired.includes(material.id)).map(material => <MaterialCard key={material.id}
              material={material} source={sources.get(material.id)} suggestion={suggestions.get(material.id)}
              pending={editor.checking ? '正在核对出处…'
                : !editor.sourceFailed && !sources.has(material.id) ? '等待保存时核对来源' : undefined}
              linked={adopted.has(material.id)} supplemental={!!sources.get(material.id)?.profile_ref && !adopted.has(material.id) && usedProfiles.has(sources.get(material.id)!.profile_ref)}
              canAdd={doc.paragraphs.length < 256} onWrite={() => addParagraph(material)}
              onReplace={() => setReplacement(material)} onChange={change => changeMaterial(material.id, change)}
              onSource={() => source(material.id)} onHide={() => setRetired(previous => [...previous, material.id])} onRemove={() => removeMaterial(material)}
              onCompose={editor.compose} />)}
            {retired.length > 0 && <ActionButton variant="quiet" onClick={() => setRetired([])}>显示收起的素材</ActionButton>}
            {!targetSlot && <RelatedMaterials plan={draft} onPick={addMaterial} />}
          </div>}
          {pane === 'preview' && <>
            <div className={styles.rowHeader}>
              <h2>预览与交付</h2>
              <div className={styles.actions}>
                <ActionButton variant="quiet" onClick={() => show('write')}>返回修改</ActionButton>
                <ActionButton variant="outline" title="复制写案包含可见的关联段落" busy={copying} disabled={editor.checking} onClick={() => void copy()}>复制写案</ActionButton>
                <ActionButton variant={transfers.length ? 'outline' : 'primary'} disabled={editor.checking || editor.composing || !!editor.conflict}
                  onClick={async () => { if (await editor.save()) setHandoff(true); }}>{transfers.length ? '再交付一份副本' : '另存成稿'}</ActionButton>
              </div>
            </div>
            {transfers.length > 0 && <div className={css.receipts}>
              <span>{unavailable ? '仅显示本机交接记录' : '已交接'} · 后续修改独立保存</span>
              {transfers.map(({ work, revision }, i) => <Link key={work} to={workHref(domain, work)}>
                {transfers.length === 1 ? '打开交付稿' : '交付稿 ' + (i + 1)} · 原稿第 {revision} 版 ↗
              </Link>)}
            </div>}
            <GraphicDelivery plan={draft} save={editor.save} recheck={editor.recheck} onAdjust={() => openTool('graphics')} />
            <p className={styles.status}>复制写案包含可见的关联段落。交接运营稿件时，只带入你确认的自写正文。</p>
            {editor.checking ? <p role="status">正在核对出处…</p> : <>
              <div className={styles.paper} aria-label="写案内容">
                <strong>{title}</strong>
                {visibleRows.map(p => <p key={p.id}>{p.text}</p>)}
              </div>
              <WritingSourceIndex plan={draft} open={source} />
            </>}
            {copied && !editor.checking && !editor.sourceFailed && copied.ids.every(id => sources.get(id)?.state === 'available') && <textarea className={styles.copied} value={copied.text} onFocus={event => event.target.select()} readOnly rows={5} aria-label="手工复制写案" />}
          </>}
      </div>
    </FocusDesk>
    {immersive && <ImmersiveFeed library={library} onInsert={item => insert(item)} onClose={inserted => {
      setImmersive(false);
      if (inserted) return;
      requestAnimationFrame(() => {
        if (cursor.current) fields.current.get(cursor.current.id)?.focus({ preventScroll: true });
      });
    }} />}
    {help && <WritingDialog title="快捷键与使用指南" onClose={() => setHelp(false)}>
      <p>输入 / 挑下一段的走法，输入 @ 查个人积累。用 ↑ ↓ 选择，Tab 挂段旁，回车看出处，Esc 收起。</p>
      <p>回车分段，Shift + 回车在段内换行。拖动参考中的句子到正文，会按落点保留出处。</p>
      <p>轻按 ⌥ 刷对标，⌘ K 速搜，⌘ ⇧ 回车展开或收起参考。也可用 Ctrl 代替 ⌘。</p>
      <p>写案自动保存，⌘ S 手动保存。交付时可下载图文包或另存运营稿件，不会自动发布。</p>
    </WritingDialog>}
    {sourceId && <SourceDetails material={doc.materials.find(item => item.id === sourceId)} source={sources.get(sourceId)} checking={editor.checking}
      pinned={draft.expression_pins?.some(pin => pin.material_id === sourceId)}
      replace={() => {
        const material = doc.materials.find(item => item.id === sourceId);
        if (material) { setSourceId(null); setReplacement(material); }
      }}
      pending={!editor.sourceFailed && !sources.has(sourceId) && doc.materials.some(material => material.id === sourceId)}
      domain={domain} plan={planId} onClose={() => setSourceId(null)} />}
    {replacement && <ReplaceMaterial plan={draft} material={replacement} close={() => setReplacement(null)} replace={replaceMaterial}/>}
    {handoff && <HandoffDialog memberRef={memberRef} plan={draft} role={role} onClose={() => setHandoff(false)} onWrite={() => { setHandoff(false); addParagraph(); }} />}
    {compare && editor.conflict && <WritingDialog title="比较写案版本" onClose={() => setCompare(false)}>
      <p>当前编辑 · {title}</p>
      <div className={styles.paper}>{readableParagraphs(draft).map(paragraph => <p key={paragraph.id}>{paragraph.text}</p>)}</div>
      <p>服务器版本 {editor.conflict.revision} · {editor.conflict.title || '未命名写案'}</p>
      <div className={styles.paper}>{readableParagraphs(editor.conflict, editor.checking || editor.sourceFailed ? [] : editor.conflict.sources).map(paragraph => <p key={paragraph.id}>{paragraph.text}</p>)}</div>
      <ActionButton onClick={() => setCompare(false)}>保留当前编辑</ActionButton>
      <ActionButton onClick={() => { editor.takeServerVersion(); setCompare(false); }}>放弃本地编辑，读取服务器版本</ActionButton>
    </WritingDialog>}
    {blocked.state === 'blocked' && <WritingDialog title="写案有未保存的编辑" onClose={() => blocked.reset()}>
      <p>可以先保存，再打开其他页面。</p>
      <div className={styles.actions}>
        <ActionButton variant="primary" busy={editor.status === 'saving'} disabled={!!editor.conflict || editor.composing}
          onClick={async () => { if (await editor.save()) blocked.proceed(); }}>保存后离开</ActionButton>
        <ActionButton onClick={() => blocked.reset()}>继续编辑</ActionButton>
        <ActionButton variant="quiet" disabled={editor.status === 'saving'} onClick={() => blocked.proceed()}>放弃编辑并离开</ActionButton>
      </div>
    </WritingDialog>}
  </>;
}

function MaterialCard({ material, source, suggestion, pending, linked, supplemental, canAdd,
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
