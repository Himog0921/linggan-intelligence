import { originalReference, recordUse, rememberOriginal } from './library/lastUse';
import { useHandoffs, workHref } from './handoffHistory';
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Link, useBlocker, useLocation, useNavigate, useSearchParams } from 'react-router';
import { printable, prepareSplit, readDeck } from './editions/graphics';
import { ActionButton } from '../../shared/ActionButton';
import { formatCountBoundary } from '../../shared/formatting';
import { EmptyState } from '../../shared/EmptyState';
import { InlineNotice } from '../../shared/InlineNotice';
import { MaterialCard } from './MaterialCard';
import { useDiscoveryReturn } from '../insights/discoveryReturn';
import type { Point } from './canvasLayout';
import { StudioReview } from './StudioReview';
import { StudioTitles } from './StudioTitles';
import { StudioLab } from './StudioLab';
import { key, readLocal } from './editions/editions';
import { pickKey, type Material, type Paragraph, type Plan, type Slot } from './api';
import { combination, orderedMaterials, organize } from './organize';
import { readableParagraphs, recheckedSources, slotLabel } from './presentation';
import { WritingCanvas } from './WritingCanvas';
import { StudioDesk } from './StudioDesk';
import { StudioSearch } from './StudioSearch';
import editionStyle from './editions/Editions.module.css';
import { StudioIcon } from './StudioIcon';
import { EditionMenu, GraphicChecks, GraphicDelivery } from './editions';
import { WritingMethods } from './methods/WritingMethods';
import { useWritingAssets } from './useWritingAssets';
import { describe, type Guide } from './methods/guides';
import methodCss from './methods/Methods.module.css';
import { useHubNavigation } from './hubData';
import { QuickSwitch } from './QuickSwitch';
import { ImmersiveFeed, useLibrary, WritingLibrary, type LibraryItem } from './library';
import { EvidenceCount, EvidenceProvider, EvidenceToolbar, rankEvidence, useEvidence } from './evidence';
import { sceneTerms } from './library/model';
import { writingStage } from './library/rail';
import { RecallBubble } from './library/Recall';
import { recallMatches } from './library/recallMatches';
import { useVectorQuery } from './evidence/useVectorQuery';
import { FlowPaper } from './FlowPaper';
import { MemoryForm } from './library/MemoryForm';
import { SelectionBar, type Passage } from './SelectionBar';
import { loadSpacing, storeSpacing } from './paperSpacing';
import { restoreRange, selectParagraph } from './paperRanges';
import { insertExtract, tidyParagraphs, type Cursor } from './draftFlow';
import css from './Studio.module.css';
import { WritingSourceIndex } from './WritingSourceIndex';
import { RelatedMaterials, type Candidate } from './RelatedMaterials';
import { ReplaceMaterial } from './ReplaceMaterial';
import { HandoffDialog, SourceDetails, WritingDialog } from './WritingDialogs';
import { useWritingEditor } from './useWritingEditor';
import styles from './Writing.module.css';

type Pane = 'write' | 'materials' | 'preview' | 'canvas';
const saveLabel = { saved: '已自动保存', dirty: '未保存', saving: '正在保存', failed: '保存未完成', conflict: '版本冲突' };

const characterCount = (text: string) => Array.from(text.replace(/\s/g,'')).length;
const slots = (row: {id:string; text:string},order=-1)=>Array.from(row.text.matchAll(/【[^】\n]+】/g),m=>({id:row.id,text:m[0],start:m.index,order}));
function deckMarks(deck: ReturnType<typeof readDeck>) {
  return [deck.heading,deck.subtitle,deck.tags,...deck.pages.flatMap(page=>[page.title??'',page.body??''])]
    .flatMap(text=>slots({id:'graphics',text}));
}

function afterParagraph(paragraphs: Paragraph[], id: string, direction: -1 | 1) {
  const index = paragraphs.findIndex(paragraph => paragraph.id === id);
  if (index < 0 || !paragraphs[index + direction]) return paragraphs;
  const next = [...paragraphs];
  const [paragraph] = next.splice(index, 1);
  next.splice(index + direction, 0, paragraph!);
  return next;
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
  const [active, setActive] = useState(!!requested || !!focusAsset || query.has('delivery'));
  const library = useLibrary(editor.checking || editor.sourceFailed ? null : editor.draft, active, memberRef, role, { publication, focusAsset });
  function activate() {
    if (active) return;
    setActive(true);
    const term = sceneTerms([library.topic, ...readableParagraphs(editor.draft).slice(1, 3).map(row => row.text)].join(' '))[0];
    if (term) library.search(term);
  }
  return <EvidenceProvider save={editor.save} recheck={editor.recheck} docked draft={editor.draft} library={library} owner={memberRef} onRequestLibrary={activate}>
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
  const { draft } = editor;
  const [params, setParams] = useSearchParams();
  const requestedMaterial = params.get('material');
  const [pane, setPane] = useState<Pane>(requestedMaterial ? 'materials' : params.get('delivery') === '1' ? 'preview' : 'write');
  const [sourceId, setSourceId] = useState<string | null>(null);
  const [targetSlot, setTargetSlot] = useState<Slot>();
  const [materialFocus, setMaterialFocus] = useState<string | null>(requestedMaterial);
  const [retired, setRetired] = useState<string[]>([]);
  const [replacement, setReplacement] = useState<Material | null>(null);
  const [handoff, setHandoff] = useState<'copy' | 'delivery' | null>(null);
  const [compare, setCompare] = useState(false);
  const [copied, setCopied] = useState<{ text: string; ids: string[] } | null>(null);
  const [notice, setNotice] = useState('');
  const [copying, setCopying] = useState(false);
  const panel = useRef<HTMLDivElement>(null);
  const { attach, fields, unlink, dock, closeDock, insertRef } = useEvidence();
  const addFocus = useRef<string | null>(null);
  const [separators,setSeparators] = useState(()=>loadSpacing(draft,memberRef));
  useLayoutEffect(()=>{
    if(!editor.dirty && editor.status==='saved')storeSpacing(draft,memberRef,separators);
  },[editor.status,editor.dirty,draft,memberRef,separators]);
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
  const go = useHubNavigation(domain);
  const guide = assets.items.find(item => item.kind === 'guide' && item.key === planId);
  const [showGuide,revealGuide] = useState(!doc.paragraphs.some(p=>p.text.trim()));
  const method = guide?.kind === 'guide' ? guide.value : undefined;

  async function applyMethod(next?: Guide) {
    const ok = next ? await assets.put({kind:'guide',key:planId,value:next}) : await assets.remove('guide',planId);
    setTool(null);
    if(ok) revealGuide(!!next);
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
    restoreRange(fields.current,{id:addFocus.current,start:0,end:0});
    addFocus.current = null;
  }, [pane, doc.paragraphs, fields]);

  function show(next: Pane) {
    setTool(null);
    setTargetSlot(undefined);
    setPane(next);
    if (next==='write' && pane!=='write' && preferFocus.current) setShelf(null);
    if (next !== 'write') {
      setReviewOpen(false);
      closeDock?.();
      if (pane === 'write') lastScroll.current = panel.current?.parentElement?.scrollTop ?? 0;
      if (next === 'preview') activate();
    }
    if (next !== 'write') panel.current?.parentElement?.scrollTo?.(0, 0);
    setNotice('');
    setCopied(null);
    if (next === 'preview') void editor.recheck();
  }

  function locateReview(anchor: string, text?: string) {
    if (editor.composing) return;
    if(anchor !== 'title')return selectParagraph(fields.current,anchor,text);
    const field = titleInput.current;
    field?.focus();
    const start = text ? field?.value.indexOf(text) : undefined;
    if (start != null && start >= 0 && text) field?.setSelectionRange(start, start + text.length);
    else field?.select();
    field?.scrollIntoView?.({ block: 'center' });
  }

  function jumpToEdit(anchor?: string, text?: string) {
    show('write');
    if (anchor) {
      setTool('checks');
      if(text)setStudioToast('已选中待改写的部分');
      requestAnimationFrame(() => locateReview(anchor, text));
    }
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

  function moveCard(id: string, point: Point) {
    edit(current => ({ ...current, document: { ...current.document, layout: { ...current.document.layout, [id]: point } } }));
  }

  function addParagraph(material?: Material) {
    if (doc.paragraphs.length >= 256) return;
    if (material) {
      const linked = sources.get(material.id);
      if (linked?.state !== 'available' || linked.expression_only || material.usage === 'reference_only') return;
    }
    const id = crypto.randomUUID();
    addFocus.current = id;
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
  const count = readableParagraphs(draft).reduce((total, p) => total + characterCount(p.text), 0);
  const titleCount = characterCount(draft.title);
  const [penOffset, setPenOffset] = useState<number>();
  const [activeParagraph, setActiveParagraph] = useState(()=>readableParagraphs(draft).at(-1)?.id);
  const cursor = useRef<Cursor | undefined>(undefined);
  const [help, setHelp] = useState(false);
  const [shelf, setShelf] = useState<'search' | 'reader' | 'feed' | 'collection' | 'history' | null>(params.has('collect') ? 'collection' : params.get('publication') ? 'history' : null);
  const [tool, setTool] = useState<'titles' | 'graphics' | 'methods' | 'checks' | null>(null);
  const [prepared, setPrepared] = useState<ReturnType<typeof prepareSplit>>();
  const [immersive, setImmersive] = useState(false);
  function immerse() {
    activate();
    setImmersive(true);
  }
  const [graphicMarks,setGraphicMarks] = useState(()=>deckMarks(readDeck(draft)));
  function openTool(next: typeof tool, split = false) {
    closeDock?.();
    if (next === 'graphics' || next === 'checks') activate();
    const result = split ? prepareSplit(draft) : undefined;
    // The paper shortcut keeps the current focus mode. Replacing existing
    // manual pages still goes through the confirmation in GraphicDelivery.
    if (result && !result.replacing && !result.localFailed && !shelf && !tool && !reviewOpen && !dock) {
      setGraphicMarks(deckMarks(result.deck));
      setPageCount(1 + result.deck.pages.length);
      setStudioToast('已从正文自动拆出 ' + result.deck.pages.length + ' 张内页卡片');
      return;
    }
    setPrepared(result);
    if (!pageOpen) show('write');
    setReviewOpen(false);
    setShelf(null);
    if (split) setSplitKey(n=>n+1);
    setTool(next);
  }
  const [noteCount,setNoteCount] = useState(()=>readLocal(key(draft,'board'),{notes:[]}).notes.length);
  const cardCount=doc.materials.length + noteCount;
  const [studioToast,setStudioToast]=useState('');
  useEffect(()=>{
    if(!studioToast) return;
    const timeout=window.setTimeout(()=>setStudioToast(''),2100);
    return ()=>window.clearTimeout(timeout);
  },[studioToast]);
  const [splitKey,setSplitKey] = useState(0);
  const [lab,setLab] = useState(false);
  function openLab() { activate(); library.openFeed(true); setLab(true); }
  const ideasKey = key(draft,'titles:'+memberRef);
  const [titleIdeas, updateIdeas] = useState<string[]>(()=>readLocal(ideasKey,[]));
  function setTitleIdeas(values: string[]) {
    updateIdeas(values);
    try {localStorage.setItem(ideasKey, JSON.stringify(values));}
    catch {setNotice('备选标题仅在本次编辑期间保留。');}
  }
  const [shortView, setShortView] = useState(false);
  const [command, setCommand] = useState<string | null>(null);
  const [pageCount, setPageCount] = useState(() => 1 + readDeck(draft).pages.length);
  const hintKey = 'writing.v13.intro:'+memberRef;
  const [dismissed, setDismissed] = useState(()=>readLocal(hintKey,false));
  const lastScroll = useRef(0);
  const [titleFocus, setTitleFocus] = useState(false);
  const penIsTitle = useRef(false);
  const [highlight, setHighlight] = useState('');
  const [passage,setPassage]=useState<Passage>();
  const [seed,setSeed]=useState<Passage>();
  const dismissSelection=useCallback(()=>setPassage(undefined),[]);
  const titleRange = useRef<Pick<Cursor,'start'|'end'|'direction'>>({start:0,end:0});
  const pendingSelection=useRef<Cursor | undefined>(undefined);
  function bookmark(){
    return {cursor:penIsTitle.current ? {id:'title',...titleRange.current} : cursor.current, separators};
  }
  function edit(change:(current:Plan)=>Plan,spacingChanged=false) {
    editor.edit(change,bookmark(),spacingChanged);
  }
  function historyStep(redo=false) {
    if(editor.composing)return;
    const saved=editor.restore(bookmark(),redo);
    if(!saved)return;
    setSeparators(saved.separators);
    pendingSelection.current=saved.cursor;
  }
  useLayoutEffect(()=>{
    const saved=pendingSelection.current;
    if(!saved)return;
    pendingSelection.current=undefined;
    if(saved.id==='title'){
      titleInput.current?.focus();
      titleInput.current?.setSelectionRange(saved.start,saved.end,saved.direction);
    }else restoreRange(fields.current,saved);
  });
  function queryCommand() {
    const field=document.activeElement;
    const selected=field instanceof HTMLTextAreaElement &&
      (field===titleInput.current || (!visibleRows[contextIndex]?.material_id && fields.current.get(activeParagraph??'')?.field===field)) ?
      field.value.slice(field.selectionStart,field.selectionEnd).trim().slice(0,32) : '';
    activate();
    setCommand(selected);
  }
  const backToPen=useCallback(()=>{
    if(penIsTitle.current && titleInput.current) {
      const {start,end,direction}=titleRange.current;
      titleInput.current.focus({preventScroll:true});
      titleInput.current.setSelectionRange(start,end,direction);
    } else if(cursor.current)restoreRange(fields.current,cursor.current,true);
  },[fields]);
  useLayoutEffect(() => {
    if (pane !== 'write') return;
    const page = panel.current?.parentElement;
    backToPen();
    if (page) page.scrollTo?.(0, lastScroll.current);
  }, [pane, backToPen]);

  // The first visit starts with a benchmark. Later visits reuse the rail's tab and filters.
  const [visitedShelf, setVisitedShelf] = useState(!!shelf);
  const lastShelf = visitedShelf ? 'reader' : library.history.publication ? 'history' : 'feed';
  const pageOpen = pane === 'write';
  const fullWidth = !shelf && !tool && !reviewOpen && !dock;
  useLayoutEffect(() => {
    const title = titleInput.current;
    if (!pageOpen || !title) return;
    // V13 measures the rendered textarea, including wrapped lines and fractional line heights.
    function fitTitle() {
      if (!title) return;
      const scroller = panel.current?.parentElement;
      const y = scroller?.scrollTop;
      title.style.height = '0px';
      title.style.height = title.scrollHeight + 'px';
      if (scroller && y !== undefined) scroller.scrollTop = y;
    }
    fitTitle();
    // Viewport-relative type can shrink without changing the measured column width.
    window.addEventListener('resize', fitTitle);
    const observer = typeof ResizeObserver === 'undefined' ? undefined : new ResizeObserver(fitTitle);
    observer?.observe(title);
    return () => {
      observer?.disconnect();
      window.removeEventListener('resize', fitTitle);
    };
  }, [pageOpen, draft.title, fullWidth]);

  const preferFocus=useRef(true);
  function toggleFocus() {
    if(dock){closeDock?.();return;}
    if(reviewOpen){setReviewOpen(false);return;}
    preferFocus.current=!!(shelf||tool);
    openShelf(shelf||tool?null:lastShelf);
  }
  function openShelf(mode: typeof shelf) {
    closeDock?.();
    setTool(null);
    setReviewOpen(false);

    if (mode) {
      activate();
      setVisitedShelf(true);
      if (!pageOpen) show('write');
    }
    if (!mode) backToPen();
    setShelf(mode);
  }

  const visibleRows = readableParagraphs(draft);
  const editRows = (paragraphs: Paragraph[], spacingChanged=false) =>
    edit(current => ({ ...current, document: { ...current.document, paragraphs } }),spacingChanged);
  const { receipts, unavailable } = useHandoffs(memberRef, domain, pageOpen || pane === 'preview');
  const transfers = receipts.filter(row => row.plan === planId);
  const contextIndex = visibleRows.findIndex(row=>row.id === activeParagraph);
  const contextText=highlight || visibleRows[contextIndex]?.text ||
    visibleRows.slice(0,Math.max(0,contextIndex)).reverse().find(row=>row.text.trim())?.text || draft.title;
  const lines = visibleRows.map((row,i) => (i ? separators.get(row.id) ?? '\n\n' : '') + row.text);
  const manuscript = lines.join('');
  const currentLine = visibleRows[contextIndex]?.text;
  const offset = currentLine === undefined || penOffset === undefined ? manuscript.length :
    lines.slice(0,contextIndex+1).join('').length - currentLine.length + penOffset;
  const stage = titleFocus ? '标题' : writingStage(manuscript,offset,contextText);
  const focusWriting = pageOpen && fullWidth && !immersive;
  const recallQuery = [draft.title, visibleRows[contextIndex-1]?.text, contextText].filter(Boolean).join('。');
  const semantic = useVectorQuery(library,focusWriting && !editor.composing && command===null ? recallQuery : '');
  const [pickedMemory, pickMemory] = useState<string>();
  const memories = focusWriting ? recallMatches(
    library.items.filter(item=>!library.rail.omitted.includes(item.id)),recallQuery,
    draft.title+'\n'+manuscript,stage,semantic.scores
  ) : [];
  const recallIndex = Math.max(0,memories.findIndex(entry=>entry.item.id===pickedMemory));
  const memory = memories[recallIndex];
  const tooLong = visibleRows.filter(row=>characterCount(row.text)>95 && !row.material_id);
  const gaps = visibleRows.flatMap(slots);
  const raw = [...slots({id:'title',text:draft.title}), ...gaps, ...graphicMarks, ...visibleRows.filter(row=>row.material_id && row.text && sources.get(row.material_id)?.text === row.text)];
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
      restoreRange(fields.current,{id:result.id,start:result.offset,end:result.offset});
    });
  }

  useLayoutEffect(()=>{ if (insertRef) insertRef.current=item=>insert(item); });
  function audit() {
    closeDock?.();
    setTool(null);
    if (!pageOpen) show('write');
    setReviewOpen(!reviewOpen);
  }

  const peek = useRef<number | 'open' | null>(null);
  useEffect(()=>()=>{if(typeof peek.current==='number') window.clearTimeout(peek.current);},[]);
  useEffect(() => {
    function cancelPeek() {
      if (typeof peek.current==='number') window.clearTimeout(peek.current);
      peek.current=null;
    }
    function keys(event: KeyboardEvent) {
      if (event.key !== 'Alt' && typeof peek.current==='number') cancelPeek();
      if (event.defaultPrevented || event.isComposing || event.keyCode === 229 || editor.composing ||
          document.querySelector('dialog[open], [role="dialog"][aria-modal="true"], [role="listbox"]')) return;
      const meta = event.metaKey || event.ctrlKey;
      const key=event.key.toLowerCase();
      if (meta && pageOpen && !event.altKey && (key==='z' || key==='y') &&
        (event.target===titleInput.current || [...fields.current.values()].some(p=>p.field===event.target))){
        event.preventDefault();
        historyStep(event.shiftKey || key==='y');
        return;
      }
      if (event.key === 'Alt' && !event.repeat && pageOpen && !meta && !event.shiftKey) {
        peek.current=window.setTimeout(()=>{peek.current='open';immerse();},185);
        return;
      }
      if(event.key==='Tab' && event.target instanceof HTMLTextAreaElement && gaps.length) {
        const field=event.target;
        const locations=gaps.flatMap(gap=>{
          const part=fields.current.get(gap.id);
          return part?[{...gap,field:part.field,offset:part.start+gap.start}]:[];
        });
        const current=visibleRows.findIndex(row=>fields.current.get(row.id)?.field===field);
        if(current<0)return;
        if(event.shiftKey)locations.reverse();
        const gap=locations.find(item=>item.field===field ?
          (event.shiftKey ? item.offset<field.selectionStart : item.offset>=field.selectionEnd) :
          (event.shiftKey ? item.order<current : item.order>current));
        if(gap){
          event.preventDefault();
          restoreRange(fields.current,{id:gap.id,start:gap.start,end:gap.start+gap.text.length});
        }
        return;
      }
      if (meta && event.key.toLowerCase()==='j' && pageOpen) {
        event.preventDefault();
        const item = shelf ? library.items.find(row=>row.id===library.rail.primaryRef.current) :
          memory?.item ?? rankEvidence(library.items,'下一段',recallQuery,'',semantic.scores)[0];
        if(item)insert(item);else setStudioToast('这段暂时没有匹配素材');
        return;
      }
      if (meta && event.key.toLowerCase() === 'k') queryCommand();
      else if (meta && event.key.toLowerCase() === 's') void editor.save();
      else if (meta && event.shiftKey && event.key === 'Enter') toggleFocus();
      else if (event.key === 'Escape' && dock) closeDock?.();
      else if (event.key === 'Escape' && immersive) return;
      else if (event.key === 'Escape' && reviewOpen) setReviewOpen(false);
      else if (event.key === 'Escape' && tool) setTool(null);
      else if (event.key === 'Escape' && shelf) openShelf(null);
      else return;
      event.preventDefault();
    }
    function up(event: KeyboardEvent) {
      if (event.key !== 'Alt' || peek.current===null) return;
      if(peek.current==='open'){setImmersive(false);requestAnimationFrame(backToPen);}
      else immerse();
      cancelPeek();
    }
    window.addEventListener('keydown', keys);
    window.addEventListener('keyup', up);
    return () => { window.removeEventListener('keydown', keys); window.removeEventListener('keyup', up); };
  });
  function tidy() {
    const next = tidyParagraphs(doc.paragraphs);
    if (next.length>256) {setNotice('拆分后超过 256 段，请先缩短正文。');return;}
    if (next.length === doc.paragraphs.length && next.every((p,i)=>p.text===doc.paragraphs[i]!.text)) {setNotice('没有需要整理的长段落。');return;}
    editRows(next);
    setNotice('已按阅读节奏整理分段，可撤销。');
  }
  const header = <>
    <QuickSwitch memberRef={memberRef} plan={draft} />
    <EditionMenu accountName={library.account?.name} plan={draft} save={editor.save} recheck={editor.recheck} onCreated={setForkDestination} />
  </>;
  const tabs = <>
    <button aria-pressed={pageOpen} onClick={() => show('write')}>写作</button>
    <button aria-label="看画布" aria-pressed={pane === 'canvas'} onClick={() => show('canvas')}>画布{!!cardCount && <small>{cardCount}</small>}</button>
    <button aria-label="预览写案" aria-pressed={pane === 'preview'} onClick={() => show('preview')}>预览<small>{pageCount}</small></button>
  </>;
  const actions = <>
    <button className={css.command} title="全局指令与语义搜索" onClick={queryCommand}><StudioIcon name="search" size={13} /><span>速搜</span><kbd>⌘K</kbd></button>
    <button ref={reviewTrigger} className={css.audit} data-review-toggle="" aria-expanded={reviewOpen} disabled={editor.composing} onClick={audit}><StudioIcon name="talk" />发布前审稿</button>
    <button className={css.saved} aria-label={editor.needsCheck ? '核实保存结果' : editor.status === 'failed' ? '重试保存' : '保存'}
      disabled={editor.composing || (!editor.dirty && !editor.needsCheck) || !!editor.conflict || editor.status === 'saving'}
      onClick={() => void editor.save()}><span role="status">{editor.status === 'saved' && <StudioIcon name="check" size={13} />}{editor.needsCheck ? '核实保存结果' : editor.status === 'failed' ? '重试保存' : saveLabel[editor.status]}</span></button>
    <button className={css.help} aria-label="快捷键与使用指南" onClick={() => setHelp(true)}><StudioIcon name="help" /></button>
    <button className={css.deliver} aria-label={pane === 'preview' ? '确认交付' : '交付 →'} onClick={() => {
      if (pane === 'preview') panel.current?.querySelector<HTMLElement>('[data-delivery-confirm]')?.click();
      else show('preview');
    }}>{pane === 'preview' ? '确认交付' : '交付'}<StudioIcon name="arrow" /></button>
  </>;
  const rail = !pageOpen ? undefined : dock ? dock : tool ? <div key={tool} className={css.tray}>
    <div className={css.sideHeader}>
      <button className={css.small} onClick={() => openShelf(lastShelf)}><StudioIcon name="back" />返回参考</button>
      <div className={css.group}>
        {([['titles','标题'],['graphics','图文'],['checks','检查']] as const).map(([key,name])=>
          <button key={key} className={css.small} aria-pressed={tool===key} onClick={()=>openTool(key)}>{name}</button>)}

      </div>
    </div>
    {tool === 'checks' && <GraphicChecks plan={draft} library={library} onAdjust={()=>openTool('graphics')} onWrite={jumpToEdit} onPreview={()=>show('preview')} />}
    {tool === 'methods' && <><h2>写法库</h2>
      {method && <button className={css.small} onClick={()=>{revealGuide(true);setTool(null);}}>展开本篇提示 · {method.name}</button>}
      <WritingMethods memberRef={memberRef} domain={domain} role={role} onApply={applyMethod} />
    </>}
    {tool === 'graphics' && <GraphicDelivery key={splitKey} plan={draft} save={editor.save} recheck={editor.recheck} compact library={library} onDeck={deck=>setGraphicMarks(deckMarks(deck))} onPageCount={setPageCount} prepared={prepared} />}
    {tool === 'titles' && <StudioTitles vectors={library.titleVectors} onPick={addMaterial} onRemove={removeMaterial} draft={draft} memberRef={memberRef} ideas={titleIdeas} setIdeas={setTitleIdeas}
      apply={title=>{edit(current=>({...current,title}));setNotice('已应用标题');}} />}
  </div> : reviewOpen ? <StudioReview draft={draft} onLocate={locateReview} onLab={openLab} write={editRows}
    cover={()=>setGraphicMarks(deckMarks(readDeck(draft)))} shared={id=>{
      const row=library.items.find(item=>item.id===id);
      if (!row?.candidate || row.referenceOnly) {setNotice('原话已不可用，请重新核对。');return;}
      if (row.held) {setNotice('已在本篇材料中，可在同题版本中选择共享。');return;}
      if (doc.materials.length>=64) {setNotice('本篇材料已满，请先移除不需要的条目。');return;}
      addMaterial(row.candidate);
    }}
    onChange={(anchor,value)=>edit(current=>anchor==='title' ? {...current,title:value} : {...current,document:{...current.document,
      paragraphs:current.document.paragraphs.map(row=>row.id===anchor?{...row,text:value}:row)}})}
    onClose={() => {reviewTrigger.current?.focus();setReviewOpen(false);}} /> : shelf ? <WritingLibrary key={shelf} library={library} initialMode={shelf} onDropHeld={removeMaterial} adopted={adopted}
    onCommand={queryCommand} onCanvas={()=>show('canvas')} onMethods={()=>openTool('methods')}
    contextStage={stage} onResearch={()=>show('materials')} onImmerse={immerse} focusAsset={params.get('collect') || undefined} onClose={toggleFocus}
    contextText={contextText} onPick={addMaterial} onInsert={item => insert(item)} onAttach={attachHere} /> : undefined;
  const footer = pageOpen && <>
    <div className={css.stats}>
      <span>{formatCountBoundary(count).exact} 字 · 约 {Math.max(1,Math.round(count/280))} 分钟读完{pageCount>1 && ' · '+pageCount+' 张图'}</span>
      {raw.length>0 && <button className={css.warn} title="点击定位到需改写的原话" onClick={()=>raw[0]!.id==='graphics'?openTool('graphics'):locateReview(raw[0]!.id,raw[0]!.text)}>待改写原话 {raw.length}</button>}
      {!!gaps.length && <button className={css.slot} title="按 Tab 或点击跳转到下一个空位" onClick={()=>locateReview(gaps[0]!.id,gaps[0]!.text)}>空位 {gaps.length}</button>}
      {tooLong.length>0 && <button className={css.small} title="按小红书短段落节奏自动整理" onClick={tidy}><StudioIcon name="align" />{tooLong.length} 段偏长 · 整理</button>}
      {!pendingEdits && transfers.some(row=>row.revision === draft.revision) && <span className={css.delivered}>✓ 已交付</span>}
      {editor.canUndo && <button className={css.small} disabled={editor.composing} onClick={()=>historyStep()}>撤销</button>}
    </div>
    <div className={css.keys} data-focus={!rail}>
      <EvidenceCount />
      <button className={css.small} title="显示小红书首屏 3 行折叠参考线" aria-pressed={shortView} onClick={() => setShortView(!shortView)}>3行线</button>
      <button className={css.small} onClick={immerse}><kbd>⌥</kbd> 刷对标</button>
      <button className={css.small} onClick={() => toggleFocus()}><kbd>⌘⇧↵</kbd> {rail ? '专注' : lastShelf === 'history' && library.history.publication ? '查看原作' : '展开参考'}</button>
      <button className={css.small} aria-label="同行盲测验证" onClick={openLab}><StudioIcon name="grid"/>盲测</button>
    </div>
    {visitedShelf && memory && <RecallBubble match={memory} use={item=>insert(item)}
      next={memories.length>1 ? ()=>pickMemory(memories[(recallIndex+1)%memories.length]?.item.id) : undefined} />}
  </>;
  return <>
    <StudioDesk heading={header} tabs={tabs} actions={actions} aside={rail} panel={!!dock || reviewOpen}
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
      {studioToast && <div className={editionStyle.toast} role="status">{studioToast}</div>}
      {notice && <div className={css.notice} role="status">{notice}<button className={css.small} aria-label="关闭提示" onClick={() => setNotice('')}>×</button></div>}
    </>}>
      <div ref={panel} onPointerUp={({target,clientX,clientY})=>{
        if(!pageOpen || !(target instanceof HTMLTextAreaElement) || target.hasAttribute('aria-controls'))return;
        const isTitle=target===titleInput.current;
        if(!isTitle && !visibleRows.some(row=>!row.material_id && fields.current.get(row.id)?.field===target))return;
        const text=target.value.slice(target.selectionStart,target.selectionEnd).trim();
        if(text)setPassage({x:clientX,y:clientY,text,title:isTitle});
      }} data-layout={!rail?'focus':reviewOpen || dock?'panel':'paired'} className={pane === 'canvas' ? css.canvas : pane === 'preview' ? css.delivery : css.paper}>
        {pane === 'canvas' && <section aria-label="写案无限画布">
          <WritingCanvas onNoteCount={setNoteCount} plan={draft} library={library} onChange={edit} onRemove={removeMaterial} onNotice={setNotice} checking={editor.checking} focusCard={materialFocus} onTitle={title => edit(current => ({ ...current, title }))} onWrite={() => show('write')}
            onSlot={(id, slot) => changeMaterial(id, { slot })} onMoveCard={moveCard} onOpenCard={openMaterial} onFind={() => show('materials')} onSelectSlot={slot => {
              show('materials');
              setTargetSlot(slot);
            }} />
        </section>}
        {pageOpen && <>
          <div className={css.meta}>
            <div className={css.identity}>
              <button className={css.badge} aria-label="素材" title="本篇素材" onClick={()=>show('materials')}>小红书图文</button>
              <span className={css.sep} aria-hidden="true" />
              <select aria-label="参考账号经历" title="发布账号" value={library.account?.ref || ''} onFocus={activate} onChange={e=>library.setAccount(e.target.value)}>
                <option value="">个人写案</option>{library.accounts.map(a=><option key={a.ref} value={a.ref}>{a.name}</option>)}
              </select>
            </div>
            <div className={css.group}>
              <EvidenceToolbar />
              <button className={css.small} aria-pressed={tool === 'titles'} onClick={() => openTool('titles')}><StudioIcon name="write" size={13}/>标题</button>
              <button className={css.small} aria-pressed={tool === 'graphics'} onClick={() => openTool('graphics')}><StudioIcon name="pic" size={13}/>图文</button>
              <button className={css.small} aria-pressed={tool === 'checks'} onClick={() => openTool('checks')}><StudioIcon name="check" size={13}/>检查</button>
            </div>
          </div>
          <div className={css.titleRow}>
            <h1 aria-label={title}><textarea rows={1} ref={titleInput} aria-label="写案标题" value={draft.title} placeholder="写下吸引点开的笔记标题…" onFocus={()=>{penIsTitle.current=true;setTitleFocus(true);setHighlight('');}} maxLength={200}
              onSelect={({currentTarget:field})=>{titleRange.current={start:field.selectionStart,end:field.selectionEnd,direction:field.selectionDirection};}}
              onKeyDown={event => {
                if (event.key === 'Enter' && !event.metaKey && !event.ctrlKey && !event.nativeEvent.isComposing && event.keyCode !== 229) {
                  event.preventDefault();
                  if (!doc.paragraphs.length) fields.current.values().next().value?.field.focus();
                  else if(cursor.current)restoreRange(fields.current,cursor.current,true);
                  else fields.current.get(visibleRows[0]?.id ?? '')?.field.focus();
                }
              }}
              onCompositionStart={() => editor.compose(true)} onCompositionEnd={() => editor.compose(false)}
              onChange={event => edit(current => ({ ...current, title: event.target.value.replace(/[\r\n]+/g, ' ') }))} /></h1>
          </div>
          <div className={css.metrics} data-length={titleCount > 20 ? 'excess' : titleCount < 10 ? 'short' : 'normal'}>
            <progress aria-label="标题字数" max={20} value={titleCount} />
            <span title="标题建议控制在 20 字内">{titleCount} / 20</span>
            {titleCount>20 && <span className={css.excess}>超出 {titleCount-20} 字，双列将截断</span>}
            {titleIdeas.some(value=>value!==draft.title) && <button className={css.small} onClick={()=>{
              const next = titleIdeas.find(value=>value!==draft.title);
              if (!next) {openTool('titles');return;}
              setTitleIdeas([...titleIdeas.filter(v=>v!==next && v!==draft.title),draft.title].filter(Boolean));
              edit(current=>({...current,title:next}));
            }}><StudioIcon name="fresh" size={12}/>换备选标题</button>}
            <button className={css.small} disabled={!printable(draft).some(row => row.text.trim())}
              onClick={() => openTool('graphics', true)}><StudioIcon name="spark" size={12}/>一键拆图</button>
          </div>
          {method && (showGuide || tool==='methods') && <div className={methodCss.guide}>
            <strong>{method.name}</strong><span>{describe(method)}</span>
            <button className={css.small} disabled={assets.busy} aria-label="收起写法提示" onClick={() => applyMethod()}>×</button>
          </div>}
          <div className={css.bodyStage} onClick={e=>{
            if(e.target !== e.currentTarget) return;
            const last=visibleRows.at(-1);
            if (!last) { if(!doc.paragraphs.length) fields.current.values().next().value?.field.focus();return; }
            restoreRange(fields.current,{id:last.id,start:last.text.length,end:last.text.length});
          }}>
          {shortView && <div className={css.foldGuide}><span>小红书首屏 3 行折叠线</span></div>}
          <FlowPaper locked={!!library.rail.lock} separators={separators} setSeparators={setSeparators} active={activeParagraph} onCollect={library.pocket.loading || assets.busy ? undefined : collect} draft={draft} cursor={cursor} onActive={(id,text,position)=>{setPenOffset(position);penIsTitle.current=false;setActiveParagraph(id);setTitleFocus(false);setHighlight(text);}} onEdit={editRows} checking={editor.checking}
            onCompose={editor.compose} onInsert={insert} onNotice={setNotice} onSource={material => source(material.id)}
            onRemove={removeParagraph} onMove={(id, direction) => editRows(afterParagraph(doc.paragraphs, id, direction))} />
          </div>
          {!dismissed && count<230 && <div className={css.firstHint}>
            <kbd>/</kbd> 找原话&emsp;<kbd>@</kbd> 找积累&emsp;<kbd>Tab</kbd> 挂在段旁
            <button className={css.small} aria-label="知道了" onClick={()=>{setDismissed(true);try {localStorage.setItem(hintKey, "true");} catch {return;}}}>×</button>
          </div>}
        </>}
        {pane === 'materials' && <div className={styles.panel}>
            <div className={styles.rowHeader}><h2>这篇的素材</h2>
              {editor.canUndo && <button className={css.small} onClick={()=>historyStep()} disabled={editor.composing}>撤销</button>}<Link {...discovery}>继续选材</Link></div>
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
          {pane === 'preview' && <GraphicDelivery plan={draft} save={editor.save} recheck={editor.recheck}
            library={library} checking={editor.checking} onDeck={deck=>setGraphicMarks(deckMarks(deck))} onPageCount={setPageCount} onAdjust={() => openTool('graphics')} onBack={jumpToEdit}
            onConfirm={async mode => {if (await editor.save()) setHandoff(mode);}}
            disabled={editor.checking || editor.composing || !!editor.conflict} repeat={!!transfers.length}>
            <ActionButton variant="quiet" aria-label="素材" onClick={()=>show('materials')}>本篇素材</ActionButton>
            <ActionButton variant="outline" title="复制写案包含可见的关联段落" busy={copying} disabled={editor.checking} onClick={() => void copy()}>复制写案</ActionButton>
            {transfers.length > 0 && <div className={css.receipts}>
              <span>{unavailable ? '仅显示本机交接记录' : '已交接'} · 后续修改独立保存</span>
              {transfers.map(({ work, revision }, i) => <Link key={work} to={workHref(domain, work)}>
                {transfers.length === 1 ? '打开交付稿' : '交付稿 ' + (i + 1)} · 原稿第 {revision} 版 ↗
              </Link>)}
            </div>}

            <p className={styles.status}>复制写案包含可见的关联段落。交接运营稿件时，只带入你确认的自写正文。</p>
            {editor.checking ? <p role="status">正在核对出处…</p> : <>
              <div className={styles.paper} aria-label="写案内容">
                <strong>{title}</strong>
                {visibleRows.map(p => <p key={p.id}>{p.text}</p>)}
              </div>
              <WritingSourceIndex plan={draft} open={source} />
            </>}
            {copied && !editor.checking && !editor.sourceFailed && copied.ids.every(id => sources.get(id)?.state === 'available') && <textarea className={styles.copied} value={copied.text} onFocus={event => event.target.select()} readOnly rows={5} aria-label="手工复制写案" />}
          </GraphicDelivery>}
      </div>
    </StudioDesk>
    {pageOpen && passage && <SelectionBar passage={passage} close={dismissSelection}
      lock={()=>{
        library.rail.pin({text:passage.text,stage});
        library.rail.choose('随文');
        library.rail.navigate('reader');
        openShelf('reader');
      }}
      remember={()=>setSeed(passage)}
      search={()=>{activate();setCommand(passage.text.slice(0,28));}}/>}
    {seed && <MemoryForm library={library}
      seed={{text:seed.text,title:draft.title || '我的稿件',label:seed.title?'句式':'摘录'}}
      close={saved=>{
        setSeed(undefined);
        if(saved){
          setNotice('已存入「我的积累」，输入 @ 可找回。');
          library.rail.navigate('personal');
          openShelf('reader');
        }
        requestAnimationFrame(backToPen);
      }}/>}
    {command!==null && <StudioSearch initialQuery={command} memberRef={memberRef} domain={domain} library={library}
      draftLines={[draft.title, ...visibleRows.map(p => p.text)]}
      close={()=>setCommand(null)} text={highlight || title+' '+contextText}
      choose={(item,shift)=>{
        if (!pageOpen) show('write');
        if (shift) insert(item);
        else {
          if (item.candidate) addMaterial(item.candidate);
          else attachHere(item);
          if (!item.saved && !item.manual) void library.clip(item);
        }
      }}
      actions={[
        {title:rail?'进入专注写作模式':'退出专注写作',sub:rail?'隐藏侧栏，沉浸打字':'展开写作参考',tag:'⌘ ⇧ ↵',icon:'expand',run:()=>toggleFocus()},
        {title:'沉浸刷对标（大图模式）',sub:'对照原文和真实读者评论',tag:'⌥',icon:'eye',run:immerse},
        {title:'从正文一键拆出图文内页',sub:'自动按段落生成小红书 3:4 卡片',tag:'图文',icon:'spark',run:()=>openTool('graphics',true)},
        {title:'智能整理段落节奏',sub:'拆分过长段落，更适合小红书阅读',tag:'排版',icon:'align',run:tidy},
        {title:(shortView?'隐藏':'显示')+'小红书 3 行折叠线',sub:'直观检查前 3 行黄金钩子',tag:'写作',icon:'target',run:()=>{show('write');setShortView(!shortView);}},
        {title:'打开素材画布',sub:'空间拖拽排大纲，支持一键拼入正文',tag:'画布',icon:'grid',run:()=>show('canvas')},
        {title:'打开双视角预览与交付',sub:'详情页 + 发现页双列测眼缘',tag:'预览',icon:'phone',run:()=>show('preview')},
        {title:'打开选题池',sub:'按读者原话和选题研究起稿',tag:'研究',icon:'stack',run:()=>go('pool')},
        {title:'审稿盲测 · 同行作品',sub:'先看正文，再揭晓该作品发布后的真实留言',tag:'实测',icon:'stack',run:openLab},
        {title:'回发现找素材',sub:'选题研究与同行作品',tag:'研究',icon:'stack',run:()=>void navigate(discovery.to,{state:discovery.state})},
        {title:'本篇素材',sub:'核对出处和素材用途',tag:'素材',icon:'book',run:()=>show('materials')},
        {title:'历史稿件',sub:'切换运营稿、已发布作品与个人旧稿',tag:'历史',icon:'clock',run:()=>openShelf('history')},
        {title:'写法库',sub:'查看和套用个人写法',tag:'积累',icon:'write',run:()=>openTool('methods')},
      ]} />}
    {immersive && <ImmersiveFeed library={library} onInsert={item => insert(item)} onClose={(inserted,held) => {
      setImmersive(false);
      if (held) {library.rail.navigate('held');openShelf('reader');}
      if (inserted) return;
      requestAnimationFrame(backToPen);
    }} />}
    {help && <WritingDialog variant="v13" title="灵感 Intelligence V13 · 快捷键与小巧思" onClose={() => setHelp(false)}>
      <div className={css.helpBody}>
        <p>写作时默认收起参考。<b>配证据</b>可以给粗纲逐段挂出处。写完后点<b>发布前审稿</b>，核对承诺兑现、执行条件和关键信息。另可查当前可用的真实留言。点左上角的版本名，可以并排比较同一题的三种写法。</p>
        {[
          ['/ 或 @','找原话或个人积累。↑ ↓ 选一条，Tab 挂出处，回车看原文'],
          ['Esc','收起检索或预演，继续写作'],
          ['⌘ K / Ctrl K','唤出全局指令与本地语义速搜（支持 ⇧↵ 直接插入）'],
          ['⌥ / Alt','轻按进入沉浸刷对标，按住临时速览、松开回稿'],
          ['⌥ ↑ ↓ / ⌥ ← →','分栏模式下快捷切换对标作品与翻页'],
          ['⌘ J / Ctrl J','一键插入当前最匹配素材，Tab 在【空位】间跳转'],
          ['⌘ ⇧ ↵','进入 / 退出专注写作模式'],
          ['双击画布空白','在画布新建灵感便签，支持一键按顺序拼入正文']
        ].map(([keys,label])=><div key={keys}><kbd>{keys}</kbd><span>{label}</span></div>)}
        <div className={css.helpActions}><button className={css.small} onClick={()=>{setHelp(false);openLab();}}><StudioIcon name="grid"/>查看 V13 审稿盲测</button>
          <button className={css.deliver} onClick={()=>setHelp(false)}>开始创作</button></div>
        <small>素材按账号权限读取，语义检索在本机运行。写案、手记和摘录随账号同步。图文排版、发布账号选择和置顶备忘保存在本机。</small>
      </div>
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
    {lab && <StudioLab library={library} onClose={()=>setLab(false)} />}
    {handoff && <HandoffDialog mode={handoff} accountName={library.account?.name}
      accountRef={library.account?.ref} pocket={library.pocket} memberRef={memberRef} plan={draft} role={role} onClose={() => setHandoff(null)} onWrite={() => { setHandoff(null); addParagraph(); }} />}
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
