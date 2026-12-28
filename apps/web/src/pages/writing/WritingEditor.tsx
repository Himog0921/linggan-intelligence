import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Link, useBlocker, useLocation, useNavigate, useSearchParams } from 'react-router';
import { ActionButton } from '../../shared/ActionButton';
import { EmptyState } from '../../shared/EmptyState';
import { InlineNotice } from '../../shared/InlineNotice';
import { SelectField } from '../../shared/SelectField';
import { useDiscoveryReturn } from '../insights/discoveryReturn';
import type { Spot } from '../workbench/deskLayout';
import { pickKey, writingUrl, type Material, type Paragraph, type Plan, type Resolved, type Slot } from './api';
import { combination, orderedMaterials, organize, type Suggestion } from './organize';
import { materialLabel, readableParagraphs, recheckedSources, slotLabel } from './presentation';
import { WritingCanvas } from './WritingCanvas';
import { ForkWritingAction } from './ForkWritingAction';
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

export function WritingEditor({ initial, role, onSaved }: { initial: Plan; role: string; onSaved: (plan: Plan) => void }) {
  const editor = useWritingEditor(initial, onSaved);
  const { draft, edit } = editor;
  const [params] = useSearchParams();
  const requestedMaterial = params.get('material');
  const [pane, setPane] = useState<Pane>(requestedMaterial ? 'materials' : 'write');
  const [sourceId, setSourceId] = useState<string | null>(null);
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
  const [forkDestination, setForkDestination] = useState<string | null>(null);
  const navigate = useNavigate();
  const { state: routeState } = useLocation();
  const pendingEdits = editor.dirty || editor.needsCheck || editor.status === 'saving';
  const blocked = useBlocker(pendingEdits);
  useEffect(() => {
    if (forkDestination && !pendingEdits) void navigate(forkDestination, { state: routeState });
  }, [forkDestination, navigate, pendingEdits, routeState]);
  const { plan_ref: planId, domain_ref: domain, document: doc } = draft;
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
    setPane(next);
    setNotice('');
    setCopied(null);
    if (next === 'preview') void editor.recheck();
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
    const key = pickKey(candidate.material.source, candidate.pin);
    const duplicate = doc.materials.find(material =>
      pickKey(material.source, draft.expression_pins?.find(pin => pin.material_id === material.id), material.slot) === key);
    if (duplicate) { openMaterial(duplicate.id, 'material'); return; }
    const id = crypto.randomUUID();
    const source = candidate.source && { ...candidate.source, material_id: id };
    edit(current => ({ ...current, sources: source ? [...current.sources, source] : current.sources,
      expression_pins: candidate.pin ? [...(current.expression_pins ?? []), { ...candidate.pin, material_id: id }] : current.expression_pins,
      document: { ...current.document, materials: [...current.document.materials, { ...candidate.material, id }] },
    }));
    setMaterialFocus(id);
    setNotice('已加入本篇备选素材。');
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
  return <>
    <div className={styles.header}>
      <h1>{title}</h1>
      <div className={styles.actions}>
        <Link to={writingUrl(domain)} state={routeState}>我的写案</Link>
        <Link {...discovery}>回发现找素材</Link>
        <ForkWritingAction plan={draft} save={editor.save} recheck={editor.recheck} onCreated={setForkDestination} />
        <ActionButton variant="quiet" onClick={() => setHandoff(true)}>另存成稿</ActionButton>
      </div>
    </div>
    {editor.message && <InlineNotice tone="error">{editor.message}</InlineNotice>}
    {editor.conflict && <InlineNotice tone="warning" action={<ActionButton onClick={() => setCompare(true)}>比较版本</ActionButton>}>
      服务器已有新版本，当前编辑仍保留在这里。
    </InlineNotice>}
    {editor.sourceFailed && <InlineNotice tone="warning" action={<ActionButton onClick={() => void editor.recheck()}>重新核对</ActionButton>}>
      未能核对来源，关联内容暂时隐藏。
    </InlineNotice>}
    <div className={`${styles.layout} ${pane === 'canvas' ? styles.canvasOnly : ''}`}>
      <section aria-label="写案无限画布" className={`${styles.canvas} ${pane === 'canvas' ? styles.showCanvas : ''}`}>
        <WritingCanvas plan={draft} checking={editor.checking} focusCard={materialFocus} onTitle={title => edit(current => ({ ...current, title }))} onWrite={() => show('write')}
          onMoveCard={moveCard} onOpenCard={openMaterial} onFind={() => show('materials')} />
      </section>
      <section className={styles.workspace} aria-label="写案编辑区">
        <div className={styles.top}>
          <div className={styles.tabs} role="group" aria-label="写案视图">
            <ActionButton size="compact" variant="quiet" aria-pressed={pane === 'write'} onClick={() => show('write')}>写案</ActionButton>
            <ActionButton size="compact" variant="quiet" aria-pressed={pane === 'materials'} onClick={() => show('materials')}>素材</ActionButton>
            <ActionButton size="compact" variant="quiet" aria-pressed={pane === 'preview'} onClick={() => show('preview')}>预览写案</ActionButton>
            <ActionButton size="compact" variant="quiet" aria-pressed={pane === 'canvas'} onClick={() => show('canvas')}>看画布</ActionButton>
          </div>
          <div className={styles.actions}>
            <ActionButton size="compact" variant="quiet" disabled={!editor.canUndo || editor.composing} onClick={editor.undo}>撤销</ActionButton>
            <ActionButton size="compact" variant="outline" busy={editor.status === 'saving'} disabled={editor.composing || (!editor.dirty && !editor.needsCheck) || !!editor.conflict}
              onClick={() => void editor.save()}>{editor.needsCheck ? '核实保存结果' : editor.status === 'failed' ? '重试保存' : '保存'}</ActionButton>
            <span className={styles.status} role="status">{saveLabel[editor.status]}</span>
          </div>
        </div>
        <div ref={panel} className={styles.panel}>
          {notice && <p className={styles.status} role="status">{notice}</p>}
          {pane === 'write' && <>
            <label className={styles.formField}>写案标题
              <input value={draft.title} placeholder="自己起个标题" maxLength={200}
                onCompositionStart={() => editor.compose(true)} onCompositionEnd={() => editor.compose(false)}
                onChange={event => edit(current => ({ ...current, title: event.target.value }))} />
            </label>
            <div className={styles.actions}>
              <ActionButton variant="primary" disabled={doc.paragraphs.length >= 256} onClick={() => addParagraph()}>我来补写</ActionButton>
              <ActionButton variant="quiet" onClick={() => show('materials')}>{doc.materials.length ? `看素材 · ${doc.materials.length} 份` : '整理素材'}</ActionButton>
            </div>
            {doc.paragraphs.length === 0 && <EmptyState title="从一段话开始">可以直接补写，也可以从素材中采用一条。</EmptyState>}
            {doc.paragraphs.map((paragraph, index) => {
              const material = doc.materials.find(item => item.id === paragraph.material_id);
              const from = material && sources.get(material.id);
              const hidden = !!paragraph.material_id && (from?.state !== 'available' || from.expression_only);
              const id = `writing-paragraph-${paragraph.id}`;
              return <article key={paragraph.id} className={styles.card}>
                <div className={styles.rowHeader}>
                  <label htmlFor={hidden ? undefined : id}>{material?.slot ? slotLabel[material.slot] : `第 ${index + 1} 段`}</label>
                  <div className={styles.actions}>
                    {material && <ActionButton size="compact" variant="quiet" onClick={() => source(material.id)}>看出处</ActionButton>}
                    <ActionButton size="compact" variant="quiet" disabled={index === 0} aria-label={`上移第 ${index + 1} 段`} onClick={() => edit(current => ({
                      ...current, document: { ...current.document, paragraphs: afterParagraph(current.document.paragraphs, paragraph.id, -1) },
                    }))}>上移</ActionButton>
                    <ActionButton size="compact" variant="quiet" disabled={index === doc.paragraphs.length - 1} aria-label={`下移第 ${index + 1} 段`} onClick={() => edit(current => ({
                      ...current, document: { ...current.document, paragraphs: afterParagraph(current.document.paragraphs, paragraph.id, 1) },
                    }))}>下移</ActionButton>
                  </div>
                </div>
                {hidden ? <p className={styles.status}>{editor.checking ? '正在核对关联来源…' : '关联内容已隐藏。'}</p> : <div className={styles.formField}>
                  <textarea id={id} rows={3} value={paragraph.text} placeholder="写下自己的想法" maxLength={20000}
                    onCompositionStart={() => editor.compose(true)} onCompositionEnd={() => editor.compose(false)}
                    onChange={event => edit(current => ({ ...current, document: { ...current.document, paragraphs: current.document.paragraphs.map(item => item.id === paragraph.id ? { ...item, text: event.target.value } : item) } }))} />
                </div>}
                <ActionButton size="compact" variant="quiet" onClick={() => removeParagraph(paragraph)}>{material ? '放回备选' : '移除此段'}</ActionButton>
              </article>;
            })}
          </>}
          {pane === 'materials' && <>
            <div className={styles.rowHeader}><h2>这篇的素材</h2><Link {...discovery}>继续选材</Link></div>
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
            <RelatedMaterials plan={draft} onPick={addMaterial} />
          </>}
          {pane === 'preview' && <>
            <div className={styles.rowHeader}>
              <h2>写案预览</h2>
              <ActionButton variant="primary" busy={copying} disabled={editor.checking} onClick={() => void copy()}>复制写案</ActionButton>
            </div>
            {!editor.checking && <div className={styles.paper} aria-label="写案内容">
              <strong>{title}</strong>
              {readableParagraphs(draft).map(paragraph => <p key={paragraph.id}>{paragraph.text}</p>)}
            </div>}
            {editor.checking ? <p role="status">正在核对出处…</p> : <WritingSourceIndex plan={draft} open={source} />}
            {copied && !editor.checking && !editor.sourceFailed && copied.ids.every(id => sources.get(id)?.state === 'available') && <textarea className={styles.copied} value={copied.text} onFocus={event => event.target.select()} readOnly rows={5} aria-label="手工复制写案" />}
            <ActionButton variant="quiet" onClick={() => show('write')}>返回修改</ActionButton>
          </>}
        </div>
      </section>
    </div>
    {sourceId && <SourceDetails material={doc.materials.find(item => item.id === sourceId)} source={sources.get(sourceId)} checking={editor.checking}
      pinned={draft.expression_pins?.some(pin => pin.material_id === sourceId)}
      replace={() => {
        const material = doc.materials.find(item => item.id === sourceId);
        if (material) { setSourceId(null); setReplacement(material); }
      }}
      pending={!editor.sourceFailed && !sources.has(sourceId) && doc.materials.some(material => material.id === sourceId)}
      domain={domain} plan={planId} onClose={() => setSourceId(null)} />}
    {replacement && <ReplaceMaterial plan={draft} material={replacement} close={() => setReplacement(null)} replace={replaceMaterial}/>}
    {handoff && <HandoffDialog plan={draft} role={role} onClose={() => setHandoff(false)} onWrite={() => { setHandoff(false); addParagraph(); }} />}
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
    {available && source.limits && <p className={styles.status}>{source.limits}</p>}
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
