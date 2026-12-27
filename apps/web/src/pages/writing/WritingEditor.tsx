import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Link, useBlocker, useLocation, useNavigate } from 'react-router';
import { ActionButton } from '../../shared/ActionButton';
import { EmptyState } from '../../shared/EmptyState';
import { InlineNotice } from '../../shared/InlineNotice';
import { SelectField } from '../../shared/SelectField';
import { useDiscoveryReturn } from '../insights/discoveryReturn';
import type { Spot } from '../workbench/deskLayout';
import { sourceKey, writingUrl, type Material, type Paragraph, type Plan, type Resolved, type Slot } from './api';
import { combination, organize, type Suggestion } from './organize';
import { materialLabel, readableParagraphs, slotLabel, verifiedQuoteOpening } from './presentation';
import { WritingCanvas } from './WritingCanvas';
import { ForkWritingAction } from './ForkWritingAction';
import { WritingSourceIndex } from './WritingSourceIndex';
import { RelatedMaterials } from './RelatedMaterials';
import { HandoffDialog, SourceDetails, WritingDialog } from './WritingDialogs';
import { useWritingEditor } from './useWritingEditor';
import styles from './Writing.module.css';

type Pane = 'write' | 'materials' | 'preview' | 'canvas';
type Adoption = { id: string; text: string; slot: Slot };
const slots = (Object.keys(slotLabel) as Slot[]).map(value => ({ value, label: slotLabel[value] }));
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
  const [pane, setPane] = useState<Pane>('write');
  const [sourceId, setSourceId] = useState<string | null>(null);
  const [materialFocus, setMaterialFocus] = useState<string | null>(null);
  const [retired, setRetired] = useState<string[]>([]);
  const [replacement, setReplacement] = useState<Adoption | null>(null);
  const [handoff, setHandoff] = useState(false);
  const [compare, setCompare] = useState(false);
  const [copied, setCopied] = useState<{ text: string; ids: string[] } | null>(null);
  const [notice, setNotice] = useState('');
  const [copying, setCopying] = useState(false);
  const [oldText, setOldText] = useState<Record<string, string>>({});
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
  const suggestions = new Map(organize(draft).map(suggestion => [suggestion.materialId, suggestion]));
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
    if (next !== 'materials') setMaterialFocus(null);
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

  function addParagraph() {
    const id = crypto.randomUUID();
    addFocus.current = `writing-paragraph-${id}`;
    show('write');
    edit(current => ({ ...current, document: { ...current.document, paragraphs: [...current.document.paragraphs, { id, text: '', material_id: null }] } }));
  }

  function removeParagraph(paragraph: Paragraph) {
    const material = paragraph.material_id;
    if (material && sources.get(material)?.state === 'available') setOldText(previous => ({ ...previous, [material]: paragraph.text }));
    edit(current => ({ ...current, document: { ...current.document,
      paragraphs: current.document.paragraphs.filter(item => item.id !== paragraph.id),
      materials: current.document.materials.map(item => item.id === material && item.usage === 'adopted'
        && !current.document.paragraphs.some(other => other.id !== paragraph.id && other.material_id === material) ? { ...item, usage: 'candidate' } : item),
    } }));
    if (material) setNotice('这项素材已放回备选。');
  }

  function removeMaterial(material: Material) {
    edit(current => ({ ...current, document: { ...current.document,
      materials: current.document.materials.filter(item => item.id !== material.id),
      layout: Object.fromEntries(Object.entries(current.document.layout).filter(([id]) => id !== material.id)),
    } }));
    setNotice('已从这份写案移出。');
  }

  function addMaterial(material: Material, source: Resolved) {
    if (doc.materials.some(item => sourceKey(item.source) === sourceKey(material.source))) return;
    if (doc.materials.length >= 64) { setNotice('本篇已有 64 份素材，请先移出一份。'); return; }
    edit(current => ({ ...current, sources: [...current.sources, source], document: { ...current.document,
      materials: [...current.document.materials, material],
    } }));
    setNotice('已加入本篇备选素材。');
  }

  async function copyArrangement() {
    if (copying || !arrangement) return;
    setCopying(true);
    setCopied(null);
    setNotice('');
    try {
      const latest = await editor.recheck();
      const checked = latest && combination({ ...draft, sources: latest.sources });
      if (!checked || checked.text !== arrangement.text || arrangement.materialIds.some(id => !checked.materialIds.includes(id))) {
        setNotice('未能核对这则建议的全部依据，请查看素材后重试。');
        return;
      }
      try {
        await navigator.clipboard.writeText(checked.text);
        setNotice('已复制编排建议。');
      } catch {
        setCopied({ text: checked.text, ids: checked.materialIds });
        setNotice('请选择下方建议并手工复制。');
      }
    } finally {
      setCopying(false);
    }
  }

  function apply(adoption: Adoption, replaced?: Paragraph) {
    if (sources.get(adoption.id)?.state !== 'available') return;
    const replacedMaterial = replaced?.material_id;
    if (replaced && replacedMaterial && sources.get(replacedMaterial)?.state === 'available') setOldText(previous => ({ ...previous, [replacedMaterial]: replaced.text }));
    const id = replaced?.id ?? crypto.randomUUID();
    const paragraph = { id, text: adoption.text, material_id: adoption.id };
    edit(current => {
      const rest = current.document.paragraphs;
      const paragraphs = replaced ? rest.map(item => item.id === replaced.id ? paragraph : item)
        : adoption.slot === 'opening' ? [paragraph, ...rest] : [...rest, paragraph];
      const materials = current.document.materials.map(item => {
        if (item.id === adoption.id) {
          const reference = item.usage === 'reference_only' || sources.get(item.id)?.expression_only;
          return { ...item, usage: reference ? 'reference_only' as const : 'adopted' as const, slot: adoption.slot };
        }
        return item.id === replaced?.material_id && item.usage === 'adopted'
          && !paragraphs.some(other => other.material_id === item.id) ? { ...item, usage: 'candidate' as const } : item;
      });
      return { ...current, document: { ...current.document, paragraphs, materials } };
    });
    setReplacement(null);
    show('write');
    addFocus.current = `writing-paragraph-${id}`;
    setNotice(replaced ? '已替换这一段，旧素材已放回备选。' : '已放入写案，可以继续修改。');
  }

  async function copy() {
    if (copying) return;
    setCopying(true);
    setCopied(null);
    setNotice('');
    try {
      const latest = await editor.recheck();
      if (!latest) { setNotice('未能核对来源，请重试复制。'); return; }
      const paragraphs = readableParagraphs(draft, latest.sources);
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

  const replacementTargets = doc.paragraphs.filter(paragraph => paragraph.material_id && sources.get(paragraph.material_id)?.state === 'available');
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
        <WritingCanvas plan={draft} checking={editor.checking} onTitle={title => edit(current => ({ ...current, title }))} onWrite={() => show('write')}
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
              <ActionButton variant="primary" disabled={doc.paragraphs.length >= 256} onClick={addParagraph}>我来补写</ActionButton>
              <ActionButton variant="quiet" onClick={() => show('materials')}>{doc.materials.length ? `看素材 · ${doc.materials.length} 份` : '整理素材'}</ActionButton>
            </div>
            {doc.paragraphs.length === 0 && <EmptyState title="从一段话开始">可以直接补写，也可以从素材中采用一条。</EmptyState>}
            {doc.paragraphs.map((paragraph, index) => {
              const material = doc.materials.find(item => item.id === paragraph.material_id);
              const from = material && sources.get(material.id);
              const hidden = !!paragraph.material_id && from?.state !== 'available';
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
                {hidden ? <p className={styles.status}>{editor.checking ? '正在核对关联来源…' : '关联来源暂不可用，这段内容已隐藏。'}</p> : <div className={styles.formField}>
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
            {arrangement && <aside className={styles.card} aria-label="编排建议">
              <div className={styles.rowHeader}>
                <h3>编排建议</h3>
                <ActionButton size="compact" busy={copying} onClick={() => void copyArrangement()}>复制建议</ActionButton>
              </div>
              <p>{arrangement.text}</p>
              <ul className={styles.materialList} aria-label="共同依据">{arrangement.materialIds.map(id => <li key={id}>
                <ActionButton size="compact" variant="quiet" onClick={() => source(id)}>
                  看出处 · {sources.get(id)?.title || '素材'} · {sources.get(id)?.text?.slice(0, 32) || '表达参考'}
                </ActionButton>
              </li>)}</ul>
              {copied && !editor.checking && !editor.sourceFailed && copied.ids.every(id => sources.get(id)?.state === 'available') && <textarea className={styles.copied} value={copied.text} onFocus={event => event.target.select()} readOnly rows={3} aria-label="手工复制建议" />}
            </aside>}
            {doc.materials.length === 0 && <EmptyState kind="no_material" title="还没有素材">从发现选一条读者原话、作品或选题写法。</EmptyState>}
            {doc.materials.filter(material => !retired.includes(material.id)).map(material => <MaterialCard key={material.id}
              material={material} source={sources.get(material.id)} suggestion={suggestions.get(material.id)}
              pending={!editor.checking && !editor.sourceFailed && !sources.has(material.id)}
              used={adopted.has(material.id)} supplemental={!!sources.get(material.id)?.profile_ref && !adopted.has(material.id) && usedProfiles.has(sources.get(material.id)!.profile_ref)}
              canAdd={doc.paragraphs.length < 256} canReplace={replacementTargets.length > 0} previousText={oldText[material.id]}
              onApply={apply} onReplace={setReplacement} onChange={change => changeMaterial(material.id, change)}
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
    {sourceId && <SourceDetails source={sources.get(sourceId)} checking={editor.checking}
      pending={!editor.sourceFailed && !sources.has(sourceId) && doc.materials.some(material => material.id === sourceId)}
      domain={domain} plan={planId} onClose={() => setSourceId(null)} />}
    {replacement && <WritingDialog title="替换已有段落" onClose={() => setReplacement(null)}>
      <p>请选择要换掉的一段。采用后的内容可以继续编辑。</p>
      {sources.get(replacement.id)?.state === 'available' ? <blockquote className={styles.quote}>{replacement.text}</blockquote> : <p>来源暂不可用，无法替换。</p>}
      {replacementTargets.map((paragraph, index) => <ActionButton key={paragraph.id} disabled={sources.get(replacement.id)?.state !== 'available'} onClick={() => apply({ ...replacement, slot: doc.materials.find(item => item.id === paragraph.material_id)?.slot ?? replacement.slot }, paragraph)}>
        替换{index + 1} · {paragraph.text.slice(0, 44)}
      </ActionButton>)}
    </WritingDialog>}
    {handoff && <HandoffDialog plan={draft} role={role} onClose={() => setHandoff(false)} onWrite={() => { setHandoff(false); addParagraph(); }} />}
    {compare && editor.conflict && <WritingDialog title="比较写案版本" onClose={() => setCompare(false)}>
      <p>当前编辑 · {title}</p>
      <div className={styles.paper}>{readableParagraphs(draft).map(paragraph => <p key={paragraph.id}>{paragraph.text}</p>)}</div>
      <p>服务器版本 {editor.conflict.revision} · {editor.conflict.title || '未命名写案'}</p>
      <div className={styles.paper}>{readableParagraphs(editor.conflict, draft.sources).map(paragraph => <p key={paragraph.id}>{paragraph.text}</p>)}</div>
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

function MaterialCard({ material, source, suggestion, pending, used, supplemental, canAdd, canReplace, previousText,
  onApply, onReplace, onChange, onSource, onHide, onRemove, onCompose }: {
  material: Material; source?: Resolved; suggestion?: Suggestion; pending: boolean; used: boolean; supplemental: boolean;
  canAdd: boolean; canReplace: boolean; previousText?: string; onApply: (adoption: Adoption) => void; onReplace: (adoption: Adoption) => void;
  onChange: (change: Partial<Material>) => void; onSource: () => void; onHide: () => void; onRemove: () => void; onCompose: (active: boolean) => void;
}) {
  const available = source?.state === 'available';
  const reference = material.usage === 'reference_only' || source?.expression_only;
  const slot = material.slot ?? suggestion?.slot ?? (reference ? 'reference' : 'body');
  const selectionQuote = material.source.kind === 'selection_fragment' && material.source.slot_key === 'quote';
  const quote = source && (selectionQuote ? verifiedQuoteOpening(source) : source.text);
  const rawAllowed = available && !reference && material.source.kind !== 'work' && suggestion?.mode !== 'check' && !!quote;
  const recommended = suggestion?.mode !== 'check' && (!reference || suggestion?.mode === 'reference') ? suggestion?.text : undefined;
  const reusablePrevious = reference ? undefined : previousText;
  const arrangement = available ? reusablePrevious || recommended : undefined;
  const adoption = arrangement?.trim() ? { id: material.id, text: arrangement, slot } : null;
  // Only the suggested adaptation is a storyboard. The selected quote keeps its own role.
  const rawSlot: Slot = material.slot ?? (material.source.kind === 'reader_quote' && slot === 'visual' ? 'body' : slot);
  const raw = rawAllowed ? { id: material.id, text: quote, slot: rawSlot } : null;
  const rawLabel = material.source.kind === 'reader_quote' || selectionQuote ? '只用原话' : '采用选题素材';
  const title = available ? source.title || materialLabel(material) : pending ? '等待保存时核对来源' : '来源暂不可用';
  return <article className={styles.card} tabIndex={-1} data-writing-material={material.id} aria-label={title}>
    <div className={styles.rowHeader}>
      <span className={styles.status}>{used ? '已采用' : supplemental ? '同篇补充' : reference ? '表达参考' : '备选素材'} · {materialLabel(material)}</span>
      <ActionButton size="compact" variant="quiet" onClick={onSource}>看出处</ActionButton>
    </div>
    <h3>{title}</h3>
    {available && rawAllowed && <blockquote className={styles.quote}>{source.text}</blockquote>}
    {available && suggestion && !used && <>
      <p><strong>{suggestion.title}</strong> · {suggestion.reason}</p>
      {arrangement && arrangement !== source.text && <p>{arrangement}</p>}
    </>}
    <div className={styles.slot}>
      <SelectField compact label="放在哪" value={slot} options={slots} onChange={value => onChange({ slot: value as Slot })} />
    </div>
    {available && <label className={styles.formField}>材料思路
      <textarea rows={2} maxLength={2000} value={material.note ?? ''} onCompositionStart={() => onCompose(true)} onCompositionEnd={() => onCompose(false)}
        placeholder="记下这张素材怎么用" onChange={event => onChange({ note: event.target.value })} />
    </label>}
    <div className={styles.actions}>
      {!used && adoption && <ActionButton size="compact" variant="primary" disabled={!canAdd} onClick={() => onApply(adoption)}>{reusablePrevious ? '恢复上次写法' : '采用写法'}</ActionButton>}
      {!used && raw && <ActionButton size="compact" variant={adoption ? 'outline' : 'primary'} disabled={!canAdd} onClick={() => onApply(raw)}>{rawLabel}</ActionButton>}
      {!used && available && <ActionButton size="compact" variant="quiet" disabled={!canAdd} onClick={() => onApply({ id: material.id, text: '', slot })}>自己安排</ActionButton>}
      {!used && canReplace && (adoption || raw) && <ActionButton size="compact" variant="outline" onClick={() => onReplace((adoption ?? raw)!)}>替换已有段落</ActionButton>}
      {!used && <ActionButton size="compact" variant="quiet" onClick={onRemove}>移出这篇</ActionButton>}
      <ActionButton size="compact" variant="quiet" onClick={onHide}>收起</ActionButton>
    </div>
  </article>;
}
