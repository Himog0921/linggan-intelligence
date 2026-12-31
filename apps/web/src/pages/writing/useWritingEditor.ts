import { useCallback, useEffect, useRef, useState } from 'react';
import { getPlan, savePlan, type Plan } from './api';
import type { Cursor } from './draftFlow';
import { hasStatus, recheckedSources, writingError } from './presentation';

type Bookmark = { cursor?: Cursor; separators: Map<string,string> };
type Snapshot = { plan: Plan; bookmark: Bookmark };

type Status = 'saved' | 'dirty' | 'saving' | 'failed' | 'conflict';

function content(plan: Plan) {
  return JSON.stringify([plan.title, plan.document, plan.expression_pins ?? []], (_key, value: unknown) => {
    if (!value || typeof value !== 'object' || Array.isArray(value)) return value;
    return Object.fromEntries(Object.entries(value).sort(([left], [right]) => left.localeCompare(right)));
  });
}

export function useWritingEditor(initial: Plan, onSaved: (plan: Plan) => void) {
  const [draft, setDraft] = useState(initial);
  const [savedContent, setSavedContent] = useState(() => content(initial));
  const [status, setStatus] = useState<Status>('saved');
  const [message, setMessage] = useState('');
  const [conflict, setConflict] = useState<Plan | null>(null);
  const [canUndo, setCanUndo] = useState(false);
  const [composing, setComposing] = useState(false);
  const [checking, setChecking] = useState(false);
  const [sourceFailed, setSourceFailed] = useState(false);
  const [needsCheck, setNeedsCheck] = useState(false);
  const current = useRef(initial);
  const saved = useRef(initial);
  const before = useRef<Snapshot[]>([]);
  const after = useRef<Snapshot[]>([]);
  const saving = useRef<Promise<boolean> | null>(null);
  const uncertain = useRef<Plan | null>(null);
  const composition = useRef(false);

  const compose = (active: boolean) => { composition.current = active; setComposing(active); };
  const update = useCallback((next: Plan) => {
    current.current = next;
    setDraft(next);
  }, []);

  function edit(change: (plan: Plan) => Plan, bookmark: Bookmark, spacingChanged = false) {
    const old = current.current;
    const next = change(old);
    if (!spacingChanged && content(next) === content(old)) return;
    before.current = [...before.current.slice(-39), { plan:old, bookmark }];
    after.current = [];
    setCanUndo(true);
    update(next);
    const clean = content(next) === content(saved.current);
    setStatus(previous => previous === 'failed' || previous === 'conflict' || previous === 'saving' ? previous : clean ? 'saved' : 'dirty');
  }

  // Native undo can disappear when a save receipt refreshes the input.
  // Keep the selection alongside the document, never the old server revision.
  function restore(bookmark: Bookmark, redo: boolean) {
    const snapshot = (redo ? after : before).current.pop();
    if (!snapshot) return;
    const old = snapshot.plan;
    const destination = redo ? before : after;
    destination.current.push({plan:current.current, bookmark});
    setCanUndo(before.current.length > 0);
    const ids = new Set(old.document.materials.map(material => material.id));
    const next = { ...current.current, title: old.title, document: old.document, expression_pins: old.expression_pins, sources: current.current.sources.filter(source => ids.has(source.material_id)) };
    update(next);
    const clean = content(next) === content(saved.current);
    setStatus(previous => previous === 'conflict' || previous === 'saving' || uncertain.current ? previous : clean ? 'saved' : 'dirty');
    return snapshot.bookmark;
  }

  const refreshSources = useCallback((latest: Plan) => {
    update({ ...current.current, sources: recheckedSources(current.current, latest) });
  }, [update]);

  const acknowledge = useCallback((written: Plan, snapshot: Plan) => {
    const unchanged = content(current.current) === content(snapshot);
    saved.current = written;
    setSavedContent(content(written));
    uncertain.current = null;
    setNeedsCheck(false);
    const next = unchanged ? written : { ...current.current, revision: written.revision, updated_at: written.updated_at, sources: recheckedSources(current.current, written) };
    update(next);
    setStatus(unchanged ? 'saved' : 'dirty');
    setConflict(null);
    setMessage('');
    onSaved(written);
  }, [onSaved, update]);

  const save = useCallback(async () => {
    if (composition.current || conflict) return false;
    if (saving.current) return saving.current;
    if (!uncertain.current && content(current.current) === content(saved.current)) { setStatus('saved'); return true; }
    const snapshot = current.current;
    // A restored card may not have a check in the last receipt. The server checks
    // it again when saving. Only a confirmed unavailable source redacts the payload.
    const unavailable = new Set(snapshot.sources.filter(source => source.state === 'unavailable').map(source => source.material_id));
    const unlinked = new Set(snapshot.sources.filter(source => source.expression_only).map(source => source.material_id));
    const safeSnapshot = { ...snapshot, document: { ...snapshot.document,
      paragraphs: snapshot.document.paragraphs.map(paragraph => paragraph.material_id && (unavailable.has(paragraph.material_id) || unlinked.has(paragraph.material_id)) ? { ...paragraph, text: '' } : paragraph),
      materials: snapshot.document.materials.map(material => unavailable.has(material.id) ? { ...material, note: null } : material),
    } };
    setMessage('');
    setStatus('saving');
    const promise = (async () => {
      try {
        if (uncertain.current) {
          const latest = await getPlan(snapshot.plan_ref);
          if (latest.revision !== saved.current.revision) {
            if (content(latest) === content(uncertain.current)) {
              acknowledge(latest, uncertain.current);
              return content(current.current) === content(latest);
            }
            refreshSources(latest);
            setConflict(latest);
            setStatus('conflict');
            return false;
          }
          uncertain.current = null;
          setNeedsCheck(false);
          if (content(snapshot) === content(saved.current)) { setStatus('saved'); return true; }
        }
        const receipt = await savePlan(safeSnapshot);
        acknowledge(receipt, snapshot);
        return content(current.current) === content(receipt);
      } catch (cause) {
        if (hasStatus(cause, 409)) {
          try {
            const latest = await getPlan(snapshot.plan_ref);
            if (content(latest) === content(safeSnapshot)) { acknowledge(latest, snapshot); return true; }
            refreshSources(latest);
            setConflict(latest);
            setStatus('conflict');
            return false;
          } catch (lookup) {
            setMessage(writingError(lookup));
          }
        } else {
          if (![400, 401, 403, 404, 422].some(status => hasStatus(cause, status))) { uncertain.current = safeSnapshot; setNeedsCheck(true); }
          setMessage(writingError(cause));
        }
        setStatus('failed');
        return false;
      } finally {
        saving.current = null;
      }
    })();
    saving.current = promise;
    return promise;
  }, [acknowledge, conflict, refreshSources]);

  const dirty = content(draft) !== savedContent;
  useEffect(() => {
    if (!dirty || composing || status !== 'dirty') return;
    const timer = window.setTimeout(() => { void save(); }, 900);
    return () => window.clearTimeout(timer);
  }, [draft, dirty, composing, status, save]);

  const recheck = useCallback(async (signal?: AbortSignal) => {
    setChecking(true);
    try {
      const latest = await getPlan(initial.plan_ref, signal);
      if (signal?.aborted) return null;
      if (latest.revision >= saved.current.revision) {
        setSourceFailed(false);
        const dirtyBeforeRead = content(current.current) !== content(saved.current);
        if (!saving.current && !dirtyBeforeRead && !uncertain.current) {
          if (latest.revision > saved.current.revision) { before.current = []; after.current = []; setCanUndo(false); }
          acknowledge(latest, current.current);
        } else {
          refreshSources(latest);
          setConflict(previous => previous && latest);
        }
      }
      return latest;
    } catch {
      if (signal?.aborted) return null;
      setSourceFailed(true);
      return null;
    } finally {
      if (!signal?.aborted) setChecking(false);
    }
  }, [initial.plan_ref, acknowledge, refreshSources]);

  useEffect(() => {
    let request: AbortController | null = null;
    function refresh() {
      request?.abort();
      request = new AbortController();
      void recheck(request.signal);
    }
    window.addEventListener('focus', refresh);
    return () => { window.removeEventListener('focus', refresh); request?.abort(); };
  }, [recheck]);

  useEffect(() => {
    function protect(event: BeforeUnloadEvent) {
      if (!saving.current && !uncertain.current && content(current.current) === content(saved.current)) return;
      event.preventDefault();
      event.returnValue = '';
    }
    window.addEventListener('beforeunload', protect);
    return () => window.removeEventListener('beforeunload', protect);
  }, []);

  function takeServerVersion() {
    if (!conflict) return;
    before.current = [];
    after.current = [];
    setCanUndo(false);
    acknowledge(conflict, current.current);
  }

  const safeDraft = checking || sourceFailed ? { ...draft, sources: [] } : draft;
  return { draft: safeDraft, dirty, status, message, conflict, takeServerVersion, canUndo, checking, sourceFailed, needsCheck, composing, compose, edit, restore, save, recheck };
}
