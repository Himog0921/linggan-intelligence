import type { Template } from './assets/structuralTemplatesApi';
import type { WritingTemplateRef } from './workbenchModel';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { useQueries, useQuery } from '@tanstack/react-query';
import * as api from './workbenchApi';
import { GROUPS, WorkbenchContractError, type CanvasBlock, type CanvasGroup, type Citation, type IdeaBoxSummary, type OpenedIdeaDrafts, type SourceItem, type WorkDocument, type WorkSummary } from './workbenchModel';
import { ApiError } from '../../shared/api';
import { IdeaDraftsAction, IdeaDraftsBody, type DraftOutcome, type IdeaDraftRow } from './IdeaDrafts';
import { openedText } from './ideaDraftsText';
import { cardsOf, kindDot, kindLabel, softRole, type Card } from './deskCards';
import { fitSize, isFree, nearestFree, placeFrames, type Box, type Spot } from './deskLayout';
import styles from './WorkbenchPage.module.css';
import { SelectField } from '../../shared/SelectField';

const CARD_W = 208;
const CARD_COL = 232;
const CARD_GAP = 16;
const CARD_ESTIMATE = 170;
const FRAME_INSET = 24;
const FRAME_HEAD = 96;
const FRAME_COLS = 3;
const FRAME_W = FRAME_INSET * 2 + (FRAME_COLS - 1) * CARD_COL + CARD_W;
const FRAME_MIN_H = 300;
const FRAME_GAP = 48;
const MIN_ZOOM = 0.25;
const MAX_ZOOM = 2;
const SHELF_LIMIT = 40;
const FRAME_MIN = { w: 320, h: 220 };
// Everything that floats over the canvas. The wheel scrolls these; only the bare canvas is moved by it.
const OVERLAYS = '.d-insp, .d-search, .desk-tools, .focus-bar, .desk-editor, [role="listbox"]';

const shelfFilters = [
  { id: '', label: '全部' },
  { id: 'note', label: '原笔记' },
  { id: 'comment', label: '评论' },
  { id: 'ops_publication', label: '我方发布' },
  { id: 'transcript', label: '口播' },
  { id: 'ocr', label: '图片文字' },
] as const;

interface Frame {
  work: WorkSummary;
  x: number;
  y: number;
  w: number;
  h: number;
  cards: Card[];
  prepared: boolean;
  accountName: string | null;
  title: string;
}
interface InspectorAnchor {
  element: Element | null;
  trigger: HTMLElement;
}
export interface PersonalDesk {
  cards: Card[];
  positions: Record<string, Spot>;
  focusCard?: string | null;
  onMoveCard: (id: string, spot: Spot) => void;
  onOpenCard: (id: string, action: 'material' | 'source', trigger: HTMLElement) => void;
  onFind: () => void;
}

interface Props {
  personal?: PersonalDesk;
  domain: string;
  works: WorkSummary[];
  currentWorkId: string;
  currentDocument: WorkDocument;
  accounts: { ref: string; name: string }[];
  sourceFocus: Citation | null;
  onClearSourceFocus: () => void;
  onOpenWork: (workId: string) => void;
  onSwitchWork: (workId: string) => void;
  onCreateFrame: () => Promise<void>;
  onAddNote: () => void;
  onPlaceMaterial: (source: SourceItem, group: string) => Promise<void>;
  onUpdateCard: (id: string, patch: Partial<CanvasBlock>) => void;
  onRemoveCard: (id: string) => void;
  onRenameTitle: (title: string) => void;
  onPickAccount: (ref: string | null) => void;
  templates: Template[];
  templateState: 'pending' | 'error' | 'success';
  onPickTemplate: (ref: WritingTemplateRef | null) => void;
  onCreateFramePending?: boolean;
  idea: IdeaBoxSummary | null;
  ideaState: 'pending' | 'error' | 'success';
  onOpenIdeaDrafts: (accountRefs: string[]) => Promise<OpenedIdeaDrafts>;
}


function layout(
  works: WorkSummary[],
  documents: (WorkDocument | undefined)[],
  accountOf: (ref: string | null | undefined) => string | null,
  heights: Record<string, number>,
  spots: Record<string, Spot>,
  sizes: Record<string, { w: number; h: number }>,
  positions: Record<string, Spot>,
  held: string | null,
  personalCards?: Card[],
): Frame[] {
  const measured = works.map((work, index) => {
    const manual = sizes[work.workId];
    const cards = (personalCards ?? cardsOf(documents[index])).map(card => ({ ...card, ...(spots[card.id] ?? {}) }));
    const cols = Math.max(FRAME_COLS, Math.floor((Math.max(manual?.w ?? 0, FRAME_W) - FRAME_INSET) / CARD_COL));
    const occupied: Box[] = personalCards ? cards.flatMap(card => {
      const spot = spots[card.id];
      return spot ? [{ ...spot, w: CARD_W, h: heights[card.id] ?? CARD_ESTIMATE }] : [];
    }) : [];
    let col = 0;
    let rowY = FRAME_HEAD;
    let rowHeight = 0;
    let right = FRAME_W;
    let bottom = FRAME_HEAD;
    for (const card of cards) {
      // Keep the original cell reserved when one personal card is dragged.
      // Otherwise the next card slides underneath the pointer and covers it.
      if (personalCards || !spots[card.id]) {
        if (col >= cols) {
          col = 0;
          rowY += rowHeight + CARD_GAP;
          rowHeight = 0;
        }
        if (!spots[card.id]) {
          const wanted = { x: FRAME_INSET + col * CARD_COL, y: rowY, w: CARD_W, h: heights[card.id] ?? CARD_ESTIMATE };
          if (personalCards && !isFree(wanted, occupied, CARD_GAP)) {
            // Keep the new card inside the frame's columns and clear of saved positions.
            const rows = [FRAME_HEAD, ...occupied.map(box => box.y + box.h + CARD_GAP)].sort((a, b) => a - b);
            const free = rows.flatMap(y => Array.from({ length: cols }, (_, index) => ({
              ...wanted, x: FRAME_INSET + index * CARD_COL, y,
            }))).find(box => isFree(box, occupied, CARD_GAP));
            if (free) Object.assign(wanted, free);
          }
          card.x = wanted.x;
          card.y = wanted.y;
          if (personalCards) occupied.push(wanted);
        }
        rowHeight = Math.max(rowHeight, heights[card.id] ?? CARD_ESTIMATE);
        col += 1;
      }
      right = Math.max(right, card.x + CARD_W + FRAME_INSET);
      bottom = Math.max(bottom, card.y + (heights[card.id] ?? CARD_ESTIMATE));
    }
    return {
      work,
      w: Math.max(right, manual?.w ?? 0),
      h: Math.max(FRAME_MIN_H, bottom + FRAME_INSET, manual?.h ?? 0),
      cards,
      prepared: (documents[index]?.materials ?? []).some(item => item.addedBy === 'prepared'),
      accountName: accountOf(documents[index]?.accountRef),
      title: documents[index]?.title ?? work.title,
    };
  });
  // Two frames never overlap, whatever put them there: a new frame beside a stretched one, a frame grown by new cards,
  // or positions saved before this rule. The frame being dragged or resized is the one exception, until it is released.
  const at = placeFrames(measured.map(item => ({ id: item.work.workId, w: item.w, h: item.h, pinned: positions[item.work.workId] ?? null })), FRAME_W, FRAME_GAP, held);
  return measured.map(item => ({ ...item, x: at[item.work.workId]?.x ?? 0, y: at[item.work.workId]?.y ?? 0 }));
}

function Editable({ value, editable, className, label, onCommit }: {
  value: string;
  editable: boolean;
  className?: string;
  label?: string;
  onCommit: (next: string) => void;
}) {
  const ref = useRef<HTMLDivElement | null>(null);
  useLayoutEffect(() => {
    const node = ref.current;
    if (node && document.activeElement !== node && node.textContent !== value) node.textContent = value;
  }, [value]);
  return <div
    ref={ref}
    className={className}
    contentEditable={editable}
    suppressContentEditableWarning
    role={editable ? 'textbox' : undefined}
    aria-label={editable ? label : undefined}
    spellCheck={false}
    onPointerDown={event => { if (editable) event.stopPropagation(); }}
    onClick={event => { if (editable) event.stopPropagation(); }}
    onKeyDown={event => { if (editable && event.key === 'Enter') { event.preventDefault(); event.currentTarget.blur(); } }}
    onBlur={event => {
      const text = (event.currentTarget.textContent ?? '').replace(/\s+/g, ' ').trim();
      if (editable && text && text !== value) onCommit(text);
      else event.currentTarget.textContent = value;
    }}
  />;
}

const shortDate = (value: string) => new Date(value).toLocaleDateString('zh-CN', { month: '2-digit', day: '2-digit' });

function DeskInspector({ title, name = title, closeLabel = '收起编辑', anchor, width = 320, onClose, children }: {
  title: string;
  name?: string;
  closeLabel?: string;
  anchor?: InspectorAnchor | null;
  width?: number;
  onClose: () => void;
  children: ReactNode;
}) {
  const inspector = useRef<HTMLElement>(null);
  const dismiss = () => {
    if (anchor?.trigger.isConnected) anchor.trigger.focus({ preventScroll: true });
    onClose();
  };
  useLayoutEffect(() => {
    const panel = inspector.current;
    const viewport = panel?.parentElement;
    if (!panel || !viewport) return;
    const inset = 16;
    const gap = 12;
    const position = () => {
      const bounds = viewport.getBoundingClientRect();
      const spot = anchor?.element?.getBoundingClientRect();
      const firstLeft = Math.max(0, -bounds.left) + inset;
      const firstTop = Math.max(0, -bounds.top) + inset;
      const rightEdge = Math.min(viewport.clientWidth, window.innerWidth - bounds.left) - inset;
      const bottomEdge = Math.min(viewport.clientHeight, window.innerHeight - bounds.top) - inset;
      const panelWidth = Math.max(0, Math.min(width, rightEdge - firstLeft));
      panel.style.width = `${panelWidth}px`;
      panel.style.maxHeight = `${Math.max(0, bottomEdge - firstTop)}px`;
      const lastLeft = rightEdge - panelWidth;
      const rightOfAnchor = spot ? spot.right - bounds.left + gap : lastLeft;
      const leftOfAnchor = spot ? spot.left - bounds.left - panelWidth - gap : lastLeft;
      const left = rightOfAnchor <= lastLeft ? rightOfAnchor : leftOfAnchor >= firstLeft ? leftOfAnchor : lastLeft;
      panel.style.left = `${Math.max(firstLeft, Math.min(left, lastLeft))}px`;
      panel.style.top = `${Math.max(firstTop, Math.min((spot?.top ?? bounds.top) - bounds.top, bottomEdge - panel.offsetHeight))}px`;
    };
    position();
    const resize = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(position);
    resize?.observe(viewport);
    resize?.observe(panel);
    window.addEventListener('resize', position);
    const focused = panel.querySelector<HTMLElement>('.modal-x');
    focused?.focus({ preventScroll: true });
    return () => {
      resize?.disconnect();
      window.removeEventListener('resize', position);
    };
  }, [anchor, width]);
  return <section ref={inspector} className="desk-editor d-insp" role="region" aria-label={name} onKeyDown={event => {
    if (event.key !== 'Escape' || event.defaultPrevented || event.nativeEvent.isComposing) return;
    event.preventDefault();
    event.stopPropagation();
    dismiss();
  }}>
    <div className="insp-head"><b>{title}</b><span className="grow" />
      <button type="button" className="modal-x" aria-label={closeLabel} onClick={dismiss}><IntelligenceIcon name="close" size={16}/></button>
    </div>
    {children}
  </section>;
}

export function MaterialDesk({
  domain, works, currentWorkId, currentDocument, accounts, sourceFocus, onClearSourceFocus,
  onOpenWork, onSwitchWork, onCreateFrame, onAddNote, onPlaceMaterial, onUpdateCard, onRemoveCard, onRenameTitle, onPickAccount, templates, templateState, onPickTemplate, onCreateFramePending,
  idea, ideaState, onOpenIdeaDrafts, personal,
}: Props) {
  const documents = useQueries({
    queries: personal ? [] : works.map(work => ({
      queryKey: ['creation-desk-document', work.workId, work.revisionId],
      queryFn: ({ signal }: { signal: AbortSignal }) => api.readWork(work.workId, signal),
      enabled: work.workId !== currentWorkId,
      retry: false,
      gcTime: 0,
    })),
  });
  const saved = useQuery({
    queryKey: ['creation-desk-positions', domain],
    queryFn: ({ signal }) => api.deskPositions(domain, signal),
    enabled: !personal,
    retry: false,
    gcTime: 0,
  });
  const savedCards = useQuery({
    queryKey: ['creation-desk-card-positions', domain],
    queryFn: ({ signal }) => api.deskCardPositions(domain, signal),
    enabled: !personal,
    retry: false,
    gcTime: 0,
  });
  const [shelfOpen, setShelfOpen] = useState(false);
  const searchInput = useRef<HTMLInputElement>(null);
  // Opening the shelf puts the cursor in the search field, as in the demo.
  useEffect(() => { if (shelfOpen) searchInput.current?.focus({ preventScroll: true }); }, [shelfOpen]);
  const [shelfScope, setShelfScope] = useState<'selected' | 'all'>(() => currentDocument.materials.length ? 'selected' : 'all');
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState<string>('');
  const [placing, setPlacing] = useState<string | null>(null);
  const [placeError, setPlaceError] = useState('');
  const shelf = useQuery({
    queryKey: ['creation-desk-shelf', domain, currentWorkId, shelfScope, currentDocument.materials, query, filter],
    queryFn: async ({ signal }) => {
      if (shelfScope === 'all') return api.sources({ domainRef: domain, query, ...(filter ? { kind: filter } : {}) }, signal);
      const collection = await api.resolveMaterials({ domainRef: domain, selections: currentDocument.materials }, signal);
      const items = collection.documents.flatMap(document => document.fragments.map(item => ({
        ...item, qualification: document.qualification === 'readable' ? item.qualification : document.qualification,
      }))).filter(item => (!filter || item.sourceKind === filter) && `${item.title} ${item.text}`.includes(query.trim()));
      return { items, total: items.length };
    },
    enabled: !personal && shelfOpen,
    retry: false,
    gcTime: 0,
  });
  const ready = works.every((work, index) => work.workId === currentWorkId || documents[index]?.isSuccess);
  const [moved, setMoved] = useState<Record<string, Spot>>({});
  const [sized, setSized] = useState<Record<string, { w: number; h: number }>>({});
  const [cardMoved, setCardMoved] = useState<Record<string, Spot>>({});
  const [heights, setHeights] = useState<Record<string, number>>({});
  const [draggingId, setDraggingId] = useState<string | null>(null);
  // The frame being dragged or resized; it stays under the pointer and settles clear of the others when released.
  const [held, setHeld] = useState<string | null>(null);
  const [saveFailed, setSaveFailed] = useState(false);
  const [editor, setEditor] = useState<{ kind: 'memo' | 'role' | 'source'; blockId: string; anchor: InspectorAnchor } | null>(null);
  const [settingsFor, setSettingsFor] = useState<string | null>(null);
  const [settingsAnchor, setSettingsAnchor] = useState<InspectorAnchor | null>(null);
  const [picked, setPicked] = useState<string[]>([]);
  const [opening, setOpening] = useState(false);
  const [outcome, setOutcome] = useState<DraftOutcome | null>(null);
  const accountOf = useCallback((ref: string | null | undefined) => ref ? accounts.find(item => item.ref === ref)?.name ?? '账号未知' : null, [accounts]);
  const docOf = (work: WorkSummary, index: number) => work.workId === currentWorkId ? currentDocument : documents[index]?.data?.revision.document;
  const savedSpots: Record<string, Spot> = {};
  for (const item of (personal ? undefined : savedCards.data) ?? []) savedSpots[`${item.workId}:${item.blockId}`] = { x: item.x, y: item.y };
  const savedSizes: Record<string, { w: number; h: number }> = {};
  const framePositions: Record<string, Spot> = {};
  for (const item of (personal ? undefined : saved.data) ?? []) {
    framePositions[item.workId] = { x: item.x, y: item.y };
    if (item.width && item.height) savedSizes[item.workId] = { w: item.width, h: item.height };
  }
  const spots: Record<string, Spot> = { ...(personal?.positions ?? savedSpots), ...cardMoved };
  const sizes: Record<string, { w: number; h: number }> = { ...savedSizes, ...sized };
  const positions: Record<string, Spot> = { ...framePositions, ...moved };
  const frames = layout(works, works.map(docOf), accountOf, heights, spots, sizes, positions, held, personal?.cards);
  // The drafts that already write under this idea, one account each; they decide who can still be picked.
  const drafted: IdeaDraftRow[] = idea ? works.flatMap((work, index) => {
    const document = docOf(work, index);
    return document?.ideaRef === idea.ideaRef && document.accountRef ? [{ workId: work.workId, accountRef: document.accountRef, title: document.title || work.title }] : [];
  }) : [];
  // Which accounts already write under the idea is known only once every draft of the idea has been read.
  const ideaReads = idea ? works.flatMap((work, index) => work.ideaRef === idea.ideaRef && work.workId !== currentWorkId ? [documents[index]] : []) : [];
  const reading = ideaReads.some(read => read?.isError) ? 'failed' : ideaReads.some(read => !read?.isSuccess) ? 'pending' : 'ready';
  const chosen = reading === 'ready' ? picked.filter(ref => !drafted.some(row => row.accountRef === ref)) : [];
  const pick = (ref: string) => setPicked(previous => previous.includes(ref) ? previous.filter(item => item !== ref) : [...previous, ref]);
  const openDrafts = async () => {
    if (!chosen.length || opening) return;
    setOpening(true);
    setOutcome(null);
    try {
      const opened = await onOpenIdeaDrafts(chosen);
      setPicked(previous => previous.filter(ref => !chosen.includes(ref)));
      setOutcome({ state: 'applied', text: openedText(opened, ref => accountOf(ref) ?? '账号未知') });
    } catch (cause) {
      const unknown = cause instanceof WorkbenchContractError || cause instanceof ApiError && (cause.failure.kind === 'network' || cause.failure.kind === 'invalid_response');
      setOutcome({ state: unknown ? 'unconfirmed' : 'rejected', text: api.errorText(cause) });
    } finally {
      setOpening(false);
    }
  };
  const [view, setView] = useState({ x: 64, y: 64, zoom: 1 });
  const [focus, setFocus] = useState<string | null>(null);
  const autoFitted = useRef(false);
  const revealedCard = useRef<string | null>(null);
  const viewport = useRef<HTMLDivElement | null>(null);
  const drag = useRef<{ x: number; y: number; panX: number; panY: number } | null>(null);
  const frameDrag = useRef<{ id: string; x: number; y: number; x0: number; y0: number; moved: boolean; spot?: Spot } | null>(null);
  const frameDragged = useRef(false);
  const cardDrag = useRef<{ id: string; workId: string; ox: number; oy: number; px: number; py: number; moved: boolean; spot?: Spot } | null>(null);
  const cardDragged = useRef(false);
  const resizeDrag = useRef<{ id: string; px: number; py: number; w: number; h: number; spot?: { w: number; h: number } } | null>(null);
  const current = frames.find(frame => frame.work.workId === currentWorkId);

  const cardKey = frames.map(frame => frame.cards.map(card => card.id).join(',')).join('|');
  useLayoutEffect(() => {
    const box = viewport.current;
    if (!box || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(entries => {
      setHeights(previous => {
        let changed = false;
        const next = { ...previous };
        for (const entry of entries) {
          const node = entry.target as HTMLElement;
          const id = node.dataset.card;
          const height = Math.round(node.offsetHeight);
          if (id && height > 0 && next[id] !== height) { next[id] = height; changed = true; }
        }
        return changed ? next : previous;
      });
    });
    box.querySelectorAll<HTMLElement>('.mcard[data-card]').forEach(node => observer.observe(node));
    return () => observer.disconnect();
  }, [cardKey]);

  function fit() {
    const box = viewport.current;
    if (!box || !frames.length) return;
    const x0 = Math.min(...frames.map(frame => frame.x));
    const y0 = Math.min(...frames.map(frame => frame.y));
    const x1 = Math.max(...frames.map(frame => frame.x + frame.w));
    const y1 = Math.max(...frames.map(frame => frame.y + frame.h));
    const pad = 40;
    const zoom = Math.min(1, Math.max(MIN_ZOOM, Math.min(
      (box.clientWidth - pad * 2) / (x1 - x0),
      (box.clientHeight - pad * 2 - 40) / (y1 - y0),
    )));
    setView({ zoom, x: pad - x0 * zoom, y: pad + 40 - y0 * zoom });
  }

  useEffect(() => {
    const box = viewport.current;
    const frame = frames.find(item => item.work.workId === currentWorkId) ?? frames[0];
    if (!ready || !box || !frame) return;
    const target = frame.cards.find(item => item.id === personal?.focusCard);
    // On narrow screens the desk starts hidden. Wait for the visible rows to settle before revealing the card.
    const measured = typeof ResizeObserver === 'undefined' || frame.cards.every(item => (heights[item.id] ?? 0) > 0);
    const card = measured ? target : undefined;
    if (autoFitted.current && (!card || card.id === revealedCard.current)) return;

    function center() {
      if (!box || !frame || (personal && box.clientWidth === 0) ||
        (autoFitted.current && (!card || card.id === revealedCard.current))) return;
      const defaultZoom = box.clientWidth > 0 ? Math.min(1, Math.max(MIN_ZOOM, (box.clientWidth - 48) / frame.w)) : 1;
      const fitted = { zoom: defaultZoom,
        x: Math.max(24, (box.clientWidth - frame.w * defaultZoom) / 2) - frame.x * defaultZoom,
        y: 72 - frame.y * defaultZoom };
      const alreadyFitted = autoFitted.current;
      autoFitted.current = true;
      if (card) revealedCard.current = card.id;
      setView(previous => {
        const next = alreadyFitted ? previous : fitted;
        if (!card) return next;
        const x = frame.x + card.x, y = frame.y + card.y;
        const height = heights[card.id] ?? CARD_ESTIMATE;
        if (next.x + x * next.zoom >= 0 && next.x + (x + CARD_W) * next.zoom <= box.clientWidth &&
          next.y + y * next.zoom >= 0 && next.y + (y + height) * next.zoom <= box.clientHeight - 52) return next;
        return { zoom: next.zoom,
          x: (box.clientWidth - CARD_W * next.zoom) / 2 - x * next.zoom,
          y: (box.clientHeight - 52 - height * next.zoom) / 2 - y * next.zoom };
      });
    }
    center();
    if (!personal || box.clientWidth > 0 || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(center);
    observer.observe(box);
    return () => observer.disconnect();
  }, [ready, frames, currentWorkId, personal, heights]);

  const focusFrame = (frame: Frame) => {
    const box = viewport.current;
    if (!box) return;
    const top = 72;
    const availW = Math.max(200, box.clientWidth - 64);
    const availH = Math.max(200, box.clientHeight - top - 96);
    const zoom = Math.min(1, Math.max(0.3, Math.min(availW / frame.w, availH / frame.h)));
    setFocus(frame.work.workId);
    setView({
      zoom,
      x: (box.clientWidth - frame.w * zoom) / 2 - frame.x * zoom,
      y: top + Math.max(0, (availH - frame.h * zoom) / 2) - frame.y * zoom,
    });
  };

  // Zooms around a point of the viewport (the pointer, or the middle for the buttons) so that point stays where it is.
  const zoomAt = useCallback((clientX: number, clientY: number, factor: number) => {
    const rect = viewport.current?.getBoundingClientRect();
    setView(currentView => {
      const zoom = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, Number((currentView.zoom * factor).toFixed(3))));
      if (zoom === currentView.zoom) return currentView;
      const px = clientX - (rect?.left ?? 0);
      const py = clientY - (rect?.top ?? 0);
      const ratio = zoom / currentView.zoom;
      return { zoom, x: px - (px - currentView.x) * ratio, y: py - (py - currentView.y) * ratio };
    });
  }, []);
  const zoomBy = (step: number) => {
    const rect = viewport.current?.getBoundingClientRect();
    if (rect) zoomAt(rect.left + rect.width / 2, rect.top + rect.height / 2, step);
  };

  // As on the demo's desk: the wheel moves the canvas and Ctrl/⌘ with it (a pinch on a trackpad sends the same) zooms.
  // Whatever floats over the canvas — settings, search, the tool bar, an open menu — scrolls its own content instead,
  // so reaching for a long settings panel never moves or resizes the canvas behind it. The listener is attached
  // natively because React's wheel listeners are passive and cannot cancel the page's own scrolling.
  const hasWorks = works.length > 0;
  useEffect(() => {
    const box = viewport.current;
    if (!box) return;
    const onWheel = (event: WheelEvent) => {
      if (event.target instanceof Element && event.target.closest(OVERLAYS)) return;
      event.preventDefault();
      // The panels are anchored to where they were opened; they would be left behind by a moving canvas.
      setEditor(null);
      setSettingsFor(null);
      if (event.ctrlKey || event.metaKey) zoomAt(event.clientX, event.clientY, Math.exp(-event.deltaY * 0.01));
      else setView(currentView => ({ ...currentView, x: currentView.x - event.deltaX, y: currentView.y - event.deltaY }));
    };
    box.addEventListener('wheel', onWheel, { passive: false });
    return () => box.removeEventListener('wheel', onWheel);
  }, [hasWorks, zoomAt]);

  const beginPan = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    if ((event.target as HTMLElement).closest('.frame, .desk-tools, .focus-bar, .d-search, .desk-editor')) return;
    drag.current = { x: event.clientX, y: event.clientY, panX: view.x, panY: view.y };
    event.currentTarget.setPointerCapture?.(event.pointerId);
  };
  const movePan = (event: React.PointerEvent<HTMLDivElement>) => {
    const start = drag.current;
    if (!start) return;
    if (Math.abs(event.clientX - start.x) + Math.abs(event.clientY - start.y) > 3) { setEditor(null); setSettingsFor(null); }
    setView(currentView => ({ ...currentView, x: start.panX + event.clientX - start.x, y: start.panY + event.clientY - start.y }));
  };
  const endPan = (event: React.PointerEvent<HTMLDivElement>) => {
    drag.current = null;
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
  };

  const worldOf = (clientX: number, clientY: number) => {
    const rect = viewport.current?.getBoundingClientRect();
    return rect ? { x: (clientX - rect.left - view.x) / view.zoom, y: (clientY - rect.top - view.y) / view.zoom } : null;
  };

  const saveFrame = async (frame: Frame, at: Spot = frame, size: { w: number; h: number } | null = sizes[frame.work.workId] ?? null) => {
    if (personal) return;
    try {
      await api.saveDeskPosition({
        domainRef: domain, workId: frame.work.workId, x: at.x, y: at.y,
        width: size?.w ?? null, height: size?.h ?? null,
      });
      setSaveFailed(false);
    } catch {
      setSaveFailed(true);
    }
  };

  const beginFrameDrag = (event: React.PointerEvent<HTMLElement>, frame: Frame) => {
    if (event.button !== 0 || (event.target as HTMLElement).closest('button, input, select, textarea, [contenteditable="true"]')) return;
    frameDrag.current = { id: frame.work.workId, x: event.clientX, y: event.clientY, x0: frame.x, y0: frame.y, moved: false };
    event.currentTarget.setPointerCapture?.(event.pointerId);
  };
  const moveFrame = (event: React.PointerEvent<HTMLElement>) => {
    const start = frameDrag.current;
    if (!start) return;
    if (!start.moved && Math.abs(event.clientX - start.x) + Math.abs(event.clientY - start.y) < 3) return;
    start.moved = true;
    setHeld(start.id);
    const spot = {
      x: Math.round(start.x0 + (event.clientX - start.x) / view.zoom),
      y: Math.round(start.y0 + (event.clientY - start.y) / view.zoom),
    };
    start.spot = spot;
    setMoved(previous => ({ ...previous, [start.id]: spot }));
  };
  const endFrame = async (event: React.PointerEvent<HTMLElement>) => {
    const start = frameDrag.current;
    if (!start) return;
    frameDrag.current = null;
    frameDragged.current = start.moved;
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
    if (!start.spot) { setHeld(null); return; }
    const frame = frames.find(item => item.work.workId === start.id);
    if (!frame) { setHeld(null); return; }
    // Released on another frame: it settles at the nearest place that is clear, and that is where it is saved.
    const landed = nearestFree({ ...start.spot, w: frame.w, h: frame.h }, frames.filter(item => item.work.workId !== start.id).map(({ x, y, w, h }) => ({ x, y, w, h })));
    setMoved(previous => ({ ...previous, [start.id]: landed }));
    setHeld(null);
    await saveFrame(frame, landed);
  };

  const beginCardDrag = (event: React.PointerEvent<HTMLElement>, frame: Frame, card: Card) => {
    if (event.button !== 0) return;
    if ((event.target as HTMLElement).closest('button, input, select, textarea, [contenteditable="true"]')) return;
    const world = worldOf(event.clientX, event.clientY);
    if (!world) return;
    cardDragged.current = false;
    cardDrag.current = {
      id: card.id, workId: frame.work.workId,
      ox: world.x - frame.x - card.x, oy: world.y - frame.y - card.y,
      px: event.clientX, py: event.clientY, moved: false,
    };
    event.currentTarget.setPointerCapture?.(event.pointerId);
    event.stopPropagation();
    setEditor(null);
    setSettingsFor(null);
  };
  const moveCard = (event: React.PointerEvent<HTMLElement>) => {
    const start = cardDrag.current;
    if (!start) return;
    if (!start.moved && Math.abs(event.clientX - start.px) + Math.abs(event.clientY - start.py) < 4) return;
    const world = worldOf(event.clientX, event.clientY);
    const frame = frames.find(item => item.work.workId === start.workId);
    if (!world || !frame) return;
    start.moved = true;
    cardDragged.current = true;
    setDraggingId(start.id);
    const spot = { x: Math.round(world.x - frame.x - start.ox), y: Math.round(world.y - frame.y - start.oy) };
    const placed = personal ? { x: Math.max(FRAME_INSET, spot.x), y: Math.max(FRAME_HEAD, spot.y) } : spot;
    start.spot = placed;
    setCardMoved(previous => ({ ...previous, [start.id]: placed }));
  };
  const endCard = async (event: React.PointerEvent<HTMLElement>) => {
    const start = cardDrag.current;
    if (!start) return;
    cardDrag.current = null;
    setDraggingId(null);
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
    if (!start.moved || !start.spot) return;
    if (personal) {
      personal.onMoveCard(start.id, start.spot);
      setCardMoved(previous => Object.fromEntries(Object.entries(previous).filter(([id]) => id !== start.id)));
      return;
    }
    try {
      await api.saveDeskCardPosition({ domainRef: domain, workId: start.workId, blockId: start.id, x: start.spot.x, y: start.spot.y });
      setSaveFailed(false);
    } catch {
      setSaveFailed(true);
    }
  };

  const beginResize = (event: React.PointerEvent<HTMLElement>, frame: Frame) => {
    if (event.button !== 0) return;
    event.stopPropagation();
    setEditor(null);
    setSettingsFor(null);
    resizeDrag.current = { id: frame.work.workId, px: event.clientX, py: event.clientY, w: frame.w, h: frame.h };
    setHeld(frame.work.workId);
    event.currentTarget.setPointerCapture?.(event.pointerId);
  };
  const moveResize = (event: React.PointerEvent<HTMLElement>) => {
    const start = resizeDrag.current;
    if (!start) return;
    const next = {
      w: Math.max(FRAME_MIN.w, Math.round(start.w + (event.clientX - start.px) / view.zoom)),
      h: Math.max(FRAME_MIN.h, Math.round(start.h + (event.clientY - start.py) / view.zoom)),
    };
    start.spot = next;
    setSized(previous => ({ ...previous, [start.id]: next }));
  };
  const endResize = async (event: React.PointerEvent<HTMLElement>) => {
    const start = resizeDrag.current;
    if (!start) return;
    resizeDrag.current = null;
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
    const frame = frames.find(item => item.work.workId === start.id);
    if (!start.spot || !frame) { setHeld(null); return; }
    // A frame cannot be stretched over its neighbour: it stops short of it, or goes back to the size it had.
    const fitted = fitSize(frame, frames.filter(item => item.work.workId !== start.id).map(({ x, y, w, h }) => ({ x, y, w, h })), FRAME_MIN) ?? { w: start.w, h: start.h };
    setSized(previous => ({ ...previous, [start.id]: fitted }));
    setHeld(null);
    await saveFrame(frame, frame, fitted);
  };

  const place = async (item: SourceItem) => {
    setPlacing(item.fragmentId);
    setPlaceError('');
    try {
      await onPlaceMaterial(item, 'inbox');
    } catch (cause) {
      setPlaceError(api.errorText(cause));
    } finally {
      setPlacing(null);
    }
  };

  const openCard = (card: Card, kind: 'memo' | 'role' | 'source', event: React.MouseEvent<HTMLElement> | React.KeyboardEvent<HTMLElement>) => {
    setSettingsFor(null);
    const trigger = event.currentTarget;
    if (personal) { personal.onOpenCard(card.id, kind === 'source' ? 'source' : 'material', trigger); return; }
    setEditor(previous => previous?.kind === kind && previous.blockId === card.id ? null : { kind, blockId: card.id, anchor: { element: trigger.closest('.mcard'), trigger } });
  };
  const openSettings = (frame: Frame, event: React.MouseEvent<HTMLElement>) => {
    setEditor(null);
    const trigger = event.currentTarget;
    setSettingsAnchor({ element: trigger.closest('.frame'), trigger });
    // A result belongs to the panel it was shown in.
    setOutcome(null);
    setSettingsFor(frame.work.workId);
  };

  if (!works.length) return <div className="desk immersive-desk no-search">
    <div className="viewport"><div className="viewport-grid" />
      <p className={styles.empty}>这个领域还没有稿件。先在写稿页建立一个选题，材料会铺在这里。</p>
    </div>
  </div>;

  const focused = frames.find(frame => frame.work.workId === focus) ?? null;
  const approvedTemplates = templates.filter(template => template.status === 'ok' && template.sourceAvailable);
  const selectedTemplate = currentDocument.writingTemplate;
  const templateKey = (template: WritingTemplateRef) => `${template.code}:${template.revision}`;
  const templateStale = selectedTemplate && !approvedTemplates.some(template => templateKey(template) === templateKey(selectedTemplate));
  const settingsFrame = frames.find(frame => frame.work.workId === settingsFor) ?? null;
  const editorCard = editor ? frames.flatMap(frame => frame.cards).find(card => card.id === editor.blockId) ?? null : null;
  const sources = shelf.data?.items ?? [];
  const placed = new Set((currentDocument.canvas.map(block => document_excerpt_key(currentDocument, block))));

  return <div className={`desk immersive-desk${focus ? ' is-focused' : ''}${shelfOpen ? '' : ' no-search'}`}>
    {shelfOpen ? <aside className="d-search" id="deskSearch" aria-label="找材料">
      <div className="material-shelf-head"><b>找材料</b>
        <button type="button" className="modal-x" aria-label="收起找材料" onClick={() => setShelfOpen(false)}><IntelligenceIcon name="close" size={16}/></button>
      </div>
      <div className="d-filters" role="group" aria-label="材料范围">
        <button type="button" aria-pressed={shelfScope === 'selected'} onClick={() => setShelfScope('selected')}>本篇材料</button>
        <button type="button" aria-pressed={shelfScope === 'all'} onClick={() => setShelfScope('all')}>全部材料</button>
      </div>
      <div className="find">
        <svg viewBox="0 0 20 20" aria-hidden="true"><circle cx="8.5" cy="8.5" r="5.5" /><path d="m13 13 4 4" /></svg>
        <input ref={searchInput} aria-label="搜索材料" placeholder="搜原笔记、评论、我方发布" value={query} onChange={event => setQuery(event.target.value)} autoComplete="off" />
      </div>
      <div className="d-filters" role="group" aria-label="材料类型">
        {shelfFilters.map(item => <button key={item.id || 'all'} type="button" aria-pressed={filter === item.id} onClick={() => setFilter(item.id)}>{item.label}</button>)}
      </div>
      <div className="shelf-results">
        <p className="search-summary">
          <span>共 <span className="data">{shelf.data ? shelf.data.total : '—'}</span> 条{query.trim() ? `，按“${query.trim()}”筛选` : ''}</span>
          <span className="search-target">放入选题框 · {current?.title ?? '未选稿件'}</span>
        </p>
        {shelf.isPending ? <div className="search-empty">正在找材料…</div> : null}
        {shelf.isError ? <div className="search-empty">暂时读不到材料<button type="button" className="btn sm" onClick={() => void shelf.refetch()}>重试</button></div> : null}
        {shelf.data && !sources.length ? <div className="search-empty">没有匹配的材料</div> : null}
        <div className="d-res">
          {(shelfScope === 'selected' ? sources : sources.slice(0, SHELF_LIMIT)).map(item => {
            const readable = item.qualification === 'readable';
            const already = placed.has(JSON.stringify([item.sourceKind, item.sourceRef, item.sourceVersion, item.blockRef, item.field, 0]));
            return <div key={item.fragmentId} className={`d-res-item${already ? ' on' : ''}`} draggable={false}>
              <div className="aux"><span className={`dot ${kindDot[item.sourceKind] ?? 'info'}`} />{kindLabel[item.sourceKind] ?? '材料'}{item.authorLabel ? ` · ${item.authorLabel}` : ''}</div>
              {item.sourceKind === 'comment'
                ? <div className="paper">{item.text}</div>
                : <div className="t">{item.title || item.text.slice(0, 40)}</div>}
              {item.sourceKind === 'comment' ? null : <div className="aux">{item.text.slice(0, 60)}</div>}
              <div className="row">
                {already ? <span className="aux">已在这个框里</span> : <button type="button" className="btn sm" disabled={placing === item.fragmentId || !readable} title={readable ? undefined : '这段来源现在不可引用'} onClick={() => void place(item)}>{placing === item.fragmentId ? '正在放进框…' : '放进框'}</button>}
              </div>
            </div>;
          })}
        </div>
        {placeError ? <p role="alert" className="search-empty">{placeError}</p> : null}
      </div>
    </aside> : null}
    <div className="viewport" ref={viewport}
      onPointerDown={beginPan} onPointerMove={movePan} onPointerUp={endPan} onPointerCancel={endPan}>
      <div className="viewport-grid" style={{
        backgroundSize: `${56 * view.zoom}px ${56 * view.zoom}px, ${14 * view.zoom}px ${14 * view.zoom}px`,
        backgroundPosition: `${view.x}px ${view.y}px, ${view.x}px ${view.y}px`,
      }} />
      <div className="world" style={{ transform: `translate(${view.x}px, ${view.y}px) scale(${view.zoom})` }}>
        {frames.map(frame => {
          const editable = frame.work.workId === currentWorkId;
          return <article key={frame.work.workId}
            className={`frame${frame.work.workId === currentWorkId ? ' sel' : ''}${frame.work.workId === focus ? ' focused-frame' : ''}`}
            style={{ left: frame.x, top: frame.y, width: frame.w, height: frame.h }} aria-label={`选题框：${frame.title}`}>
            <header className="frame-head" onPointerDown={event => beginFrameDrag(event, frame)}
              onPointerMove={moveFrame} onPointerUp={event => void endFrame(event)} onPointerCancel={event => void endFrame(event)}
              onClick={event => {
                if (frameDragged.current) { frameDragged.current = false; return; }
                if (personal || (event.target as HTMLElement).closest('button, input, select, textarea, [contenteditable="true"]')) return;
                openSettings(frame, event);
              }}>
              <div className="fh-row">
                <span className="fh-k data">{shortDate(frame.work.savedAt)}</span>
                <Editable className="ttl" value={frame.title} editable={editable} label="选题框标题" onCommit={onRenameTitle} />
                {frame.prepared ? <span className="fh-tag">系统备料</span> : null}
                <span className="grow" />
                <span className="cnt">{frame.cards.length} 张材料</span>
              </div>
              <div className="fh-row">
                <span className="fh-k">{personal ? '个人写案' : frame.accountName ?? '还没选账号'}</span>
                <span className="grow" />
                <button type="button" className="frame-command" onClick={() => {
                  setEditor(null); setSettingsFor(null);
                  if (focus === frame.work.workId) { setFocus(null); fit(); } else focusFrame(frame);
                }}>{focus === frame.work.workId ? '退出专注' : '专注'}</button>
                {!personal && <button type="button" className="frame-command" onClick={event => openSettings(frame, event)}>
                  <IntelligenceIcon name="adjust" size={18}/>设置
                </button>}
                <button type="button" className="btn sm" onClick={() => onOpenWork(frame.work.workId)}>{personal ? '写案' : '去稿件'}</button>
              </div>
            </header>
            {!personal && editable && frame.cards.length === 0 && <div className="frame-start">
              <strong>给这篇稿件放入第一张材料</strong>
              <span>从材料库选一条，点「放进框」，再标记它适合用在哪一段。</span>
              <div className="row">
                <button type="button" className="btn sm primary" onClick={() => {
                  setEditor(null); setSettingsFor(null); setShelfOpen(true);
                }}>从材料库挑选</button>
                <button type="button" className="btn sm" onClick={onAddNote}>写张便签</button>
              </div>
            </div>}
            {frame.cards.map(card => <div key={card.id} role="group" tabIndex={0} data-card={card.id}
              className={`mcard${card.note ? ' note' : ''}${editor?.blockId === card.id ? ' sel' : ''}${draggingId === card.id ? ' dragging' : ''}`}
              style={{ left: card.x, top: card.y }}
              aria-keyshortcuts={personal ? 'Alt+ArrowLeft Alt+ArrowRight Alt+ArrowUp Alt+ArrowDown' : undefined}
              aria-label={`${card.kind}：${card.text.slice(0, 40)}，${personal ? '按回车安排素材' : '按回车写思路'}`}
              onPointerDown={event => beginCardDrag(event, frame, card)}
              onPointerMove={moveCard} onPointerUp={event => void endCard(event)} onPointerCancel={event => void endCard(event)}
              onClick={event => {
                if (cardDragged.current) { cardDragged.current = false; return; }
                openCard(card, 'memo', event);
              }}
              onKeyDown={event => {
                if (event.target !== event.currentTarget) return;
                if (event.key === 'Enter') { event.preventDefault(); openCard(card, 'memo', event); }
                if (personal && event.altKey) {
                  const offset = { ArrowLeft: [-CARD_GAP, 0], ArrowRight: [CARD_GAP, 0], ArrowUp: [0, -CARD_GAP], ArrowDown: [0, CARD_GAP] }[event.key];
                  if (!offset) return;
                  event.preventDefault();
                  personal.onMoveCard(card.id, { x: Math.max(FRAME_INSET, card.x + offset[0]!), y: Math.max(FRAME_HEAD, card.y + offset[1]!) });
                }
              }}>
              <button type="button" className="card-expand" onClick={event => { event.stopPropagation(); openCard(card, 'source', event); }}>{personal ? '看出处' : '展开原文'}</button>
              <div className="mcard-type">
                <span className={`dot ${card.dot}`} />{card.kind}<span className="grow" />
                {!personal && <button type="button" className="mcard-x" aria-label={`移出桌面：${card.text.slice(0, 30)}`} onClick={event => { event.stopPropagation(); setEditor(null); onRemoveCard(card.id); }}>×</button>}
              </div>
              {card.note
                ? <Editable className="txt" value={card.text} editable={editable} label="便签内容" onCommit={next => onUpdateCard(card.id, { expression: next })} />
                : <p className="q paper">{card.text}</p>}
              <div className="mcard-foot">
                <button type="button" className={`role-chip${softRole(card.group) ? ' soft' : ''}`} aria-label="修改材料用途" onClick={event => { event.stopPropagation(); openCard(card, 'role', event); }}>{card.role}</button>
                <button type="button" className="mnote" aria-label="编辑材料思路" title={card.memo || '点一下，写思路'} onClick={event => { event.stopPropagation(); openCard(card, 'memo', event); }}>{card.memo || <span className="muted">点一下，写思路</span>}</button>
              </div>
            </div>)}
            <div className="frame-resize" aria-hidden="true"
              onPointerDown={event => beginResize(event, frame)}
              onPointerMove={moveResize} onPointerUp={event => void endResize(event)} onPointerCancel={event => void endResize(event)} />
          </article>;
        })}
      </div>
      {focused ? <div className="focus-bar">
        <button type="button" className="focus-back" onClick={() => { setEditor(null); setFocus(null); fit(); }}>
          <IntelligenceIcon name="back" size={18}/>返回全桌
        </button>
        <span><button type="button" className="btn sm primary" onClick={() => onOpenWork(focused.work.workId)}>{personal ? '写案' : '去稿件'}</button></span>
      </div> : null}
      {sourceFocus ? <DeskInspector title="来源原文" closeLabel="收起原文" onClose={onClearSourceFocus}>
        <div className="insp-body">
          <p className="insp-source">{currentDocument.excerpts.find(item => item.citation.sourceRef === sourceFocus.sourceRef && item.citation.sourceVersion === sourceFocus.sourceVersion && item.citation.start === sourceFocus.start && item.citation.end === sourceFocus.end)?.selectedText ?? '这段原文暂时读不到。'}</p>
          <p className="insp-source-meta">{kindLabel[sourceFocus.sourceKind] ?? '来源'} · 采集于 {new Date(sourceFocus.asOf).toLocaleDateString('zh-CN')}</p>
        </div>
      </DeskInspector> : null}
      {editorCard && editor?.kind === 'memo' && !sourceFocus ? <DeskInspector title="材料思路" anchor={editor.anchor} onClose={() => setEditor(null)}>
        <div className="insp-body">
          <p className="editor-caption">{editorCard.text}</p>
          {editorCard.note ? <>
            <label className="sr" htmlFor="desk-note-text">便签内容</label>
            <textarea className="input" id="desk-note-text" rows={4} placeholder="随手记下的一点想法" value={editorCard.expression} onChange={event => onUpdateCard(editorCard.id, { expression: event.target.value })} />
          </> : null}
          <label className="sr" htmlFor="desk-card-memo">材料思路</label>
          <textarea className="input" id="desk-card-memo" rows={4} placeholder="这张材料准备怎么用？" value={editorCard.memo} onChange={event => onUpdateCard(editorCard.id, { note: event.target.value })} />
        </div>
        <div className="insp-foot"><button type="button" className="btn sm" onClick={() => { editor.anchor.trigger.focus({ preventScroll: true }); setEditor(null); }}>完成</button></div>
      </DeskInspector> : null}
      {editorCard && editor?.kind === 'role' && !sourceFocus ? <DeskInspector title="材料用途" anchor={editor.anchor} onClose={() => setEditor(null)}>
        <div className="insp-body">
          <p className="editor-caption">{editorCard.text}</p>
          <div className="role-picks" role="group" aria-label="材料用途">
            {GROUPS.map(item => <button key={item.id} type="button" aria-pressed={editorCard.group === item.id} onClick={() => onUpdateCard(editorCard.id, { group: item.id })}>{item.label}</button>)}
          </div>
        </div>
      </DeskInspector> : null}
      {editorCard && editor?.kind === 'source' && !sourceFocus ? <DeskInspector title={`${editorCard.kind} · 原文与来源`} name="原文与来源" anchor={editor.anchor} width={440} onClose={() => setEditor(null)}>
        <div className="insp-body">
          <div className="insp-source">{editorCard.text}</div>
          <div className="insp-source-meta">{editorCard.meta}</div>
        </div>
      </DeskInspector> : null}
      {settingsFrame && !sourceFocus && !editorCard ? <DeskInspector title="选题框设置" closeLabel="关闭设置" anchor={settingsAnchor} width={340} onClose={() => setSettingsFor(null)}>
        <div className="insp-body">
          {settingsFrame.work.workId === currentWorkId ? <>
            <p className="editor-caption">改完自动保存到这篇稿件。</p>
            <label className="lbl" htmlFor="desk-frame-title">选题</label>
            <input id="desk-frame-title" className="input" value={settingsFrame.title} onChange={event => onRenameTitle(event.target.value)} />
            <p className="lbl">给哪个账号写</p>
            <SelectField label="给哪个账号写" value={currentDocument.accountRef ?? ''} options={[{ value: '', label: '不指定' }, ...accounts.map(account => ({ value: account.ref, label: account.name }))]} onChange={value => onPickAccount(value || null)} />
            {currentDocument.ideaRef || selectedTemplate ? <>
            <p className="lbl">写作样板</p>
            <SelectField label="写作样板" value={selectedTemplate ? templateKey(selectedTemplate) : ''}
              options={[
                { value: '', label: '不使用样板' },
                ...(templateStale ? [{ value: templateKey(selectedTemplate), label: `${selectedTemplate.code} · 第 ${selectedTemplate.revision} 版` }] : []),
                ...approvedTemplates.map(template => ({ value: templateKey(template), label: `${template.labels?.name ? `${template.labels.name} · ` : ''}${template.code} · 第 ${template.revision} 版` })),
              ]}
              onChange={value => {
                if (!value) onPickTemplate(null);
                else {
                  const template = approvedTemplates.find(item => templateKey(item) === value);
                  if (template) onPickTemplate({ code: template.code, revision: template.revision });
                }
              }} />
            {templateState === 'pending' ? <p className="aux">正在读取样板…</p>
              : templateState === 'error' ? <p className="aux">样板读取失败</p>
              : templateStale ? <p className="aux">所选版本当前不可用于新稿，请重新选择。</p>
              : !approvedTemplates.length ? <p className="aux">暂无可用样板</p> : null}
            </> : null}
            <IdeaDraftsBody idea={idea} ideaState={ideaState} hasIdea={!!currentDocument.ideaRef} isAnchor={!!idea && idea.anchorWorkId === currentWorkId}
              accounts={accounts} drafted={drafted} picked={chosen} reading={reading} opening={opening} outcome={outcome}
              onPick={pick} onOpenWork={onOpenWork} onOpenAnchor={() => { if (idea) onSwitchWork(idea.anchorWorkId); }} />
            <p className="lbl">材料 · {settingsFrame.cards.length} 张 · 每张写清用途和思路</p>
            {settingsFrame.cards.length ? settingsFrame.cards.map((card, index) => <div className="mrow" key={card.id}>
              <div className="mrow-top"><span className={`dot ${card.dot}`} /><span className="aux">{card.kind}</span><span className="mrow-text">{card.text}</span></div>
              <div className="mrow-edit">
                <SelectField compact label={`材料 ${index + 1} 用途`} value={card.group} options={GROUPS.map(item => ({ value: item.id, label: item.label }))} onChange={value => onUpdateCard(card.id, { group: value as CanvasGroup })} />
                <input className="input sm" aria-label={`材料 ${index + 1} 思路`} placeholder="写给 AI 的一句思路" value={card.memo} onChange={event => onUpdateCard(card.id, { note: event.target.value })} />
              </div>
            </div>) : <p className="aux">还没有材料。从左边点“找材料”，选“放进框”。</p>}
          </> : <>
            <p className="insp-source">{settingsFrame.title}</p>
            <p className="insp-source-meta">{settingsFrame.accountName ?? '还没选账号'} · {settingsFrame.cards.length} 张材料</p>
            <p className="editor-caption">这篇不是当前打开的稿件，切过去才能改标题和账号。</p>
            <button type="button" className="btn sm primary" onClick={() => onSwitchWork(settingsFrame.work.workId)}>切到这篇</button>
          </>}
        </div>
        {settingsFrame.work.workId === currentWorkId && idea && idea.anchorWorkId === currentWorkId
          ? <div className="insp-foot"><IdeaDraftsAction count={chosen.length} cards={settingsFrame.cards.length} opening={opening} onOpen={() => void openDrafts()} /></div>
          : null}
      </DeskInspector> : null}
      <div className="desk-tools">
        <div className="desk-tool-group material-tools" role="group" aria-label="材料与选题">
          <span className="desk-current">{current ? <>取材到 <b>{current.title}</b></> : '选一个选题框，开始组料'}</span>
          <button type="button" className="desk-tool" aria-expanded={personal ? undefined : shelfOpen} aria-controls={personal ? undefined : "deskSearch"} onClick={() => { setEditor(null); setSettingsFor(null); if (personal) personal.onFind(); else setShelfOpen(open => !open); }}>
            <IntelligenceIcon name="search" size={18}/>找材料
          </button>
          {!personal && <><span className="tool-divider" aria-hidden="true" />
          <button type="button" className="desk-tool" aria-label="添加便签" title="添加便签" onClick={onAddNote}>
            <IntelligenceIcon name="sticky" size={18}/>便签
          </button>
          <button type="button" className="desk-tool" aria-label="新建选题框" title="新建选题框" disabled={onCreateFramePending} onClick={() => void onCreateFrame()}>
            <IntelligenceIcon name="frame-add" size={18}/>{onCreateFramePending ? '正在建…' : '选题框'}
          </button></>}
        </div>
        <div className="desk-tool-group view-tools" role="group" aria-label="画布视图">
          <div className="zoom-box">
            <button type="button" aria-label="缩小" disabled={view.zoom <= MIN_ZOOM} onClick={() => zoomBy(0.8)}><IntelligenceIcon name="zoom-out" size={16}/></button>
            <span role="status" aria-label="画布缩放">{Math.round(view.zoom * 100)}%</span>
            <button type="button" aria-label="放大" disabled={view.zoom >= MAX_ZOOM} onClick={() => zoomBy(1.25)}><IntelligenceIcon name="zoom-in" size={16}/></button>
          </div>
          <button type="button" className="btn sm" onClick={() => { setFocus(null); fit(); }}><IntelligenceIcon name="fit" size={16}/>看全部</button>
        </div>
      </div>
      {saveFailed ? <span role="status" className="desk-hint">位置没有保存成功，刷新后会回到原位</span> : null}
    </div>
  </div>;
}

function document_excerpt_key(document: WorkDocument, block: CanvasBlock): string {
  const excerpt = block.excerptId ? document.excerpts.find(item => item.id === block.excerptId) : undefined;
  return excerpt ? JSON.stringify([excerpt.citation.sourceKind, excerpt.citation.sourceRef, excerpt.citation.sourceVersion, excerpt.citation.blockRef, excerpt.citation.field, excerpt.citation.start]) : '';
}
