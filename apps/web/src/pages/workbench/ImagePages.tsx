import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { humanMoment } from '../../shared/formatting';
import { newImagePage as newPage } from './imagePageFactory';
import { ActionButton } from '../../shared/ActionButton';
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import type { AssetRecord, Citation, ExportRecord, ImagePage, Revision, WorkDocument } from './workbenchModel';
import { ExportWorkflow, exportPackageUrl, exportPageUrl } from './exportWorkflow';
import type { ExportProgress, ExportTransport } from './exportWorkflow';
import { previewSplit, renderPage } from './renderer';
import styles from './ImagePages.module.css';
import { ApiError } from '../../shared/api';
import { SelectField } from '../../shared/SelectField';

export type ImagePagesStep = 'cover' | 'inner' | 'export';
interface Props {
  step?: ImagePagesStep;
  handoff?: ReactNode;
  onStepChange?: (step: 'body' | ImagePagesStep) => void;
  onOpenSource?: (excerptId: string) => void;
  document: WorkDocument;
  workId: string;
  currentRevisionId?: string;
  sourceRevision?: Revision;
  onReadRevision?: (revision: string) => Promise<Revision>;
  onQualifySources?: (citations: Citation[]) => Promise<boolean>;
  sourceCheckGeneration?: () => number;
  sourceResetSequence?: number;
  onChange: (document: WorkDocument) => void;
  onUploadAsset: (file: File) => Promise<AssetRecord>;
  disabled?: boolean;
  onSave?: () => Promise<Revision>;
  exports?: ExportRecord[];
  onExportComplete?: (record: ExportRecord) => void;
  exportTransport?: ExportTransport;
  onUndo?: () => void;
  onRedo?: () => void;
  canUndo?: boolean;
  canRedo?: boolean;
}
interface BodyChange { pageId: string; blockId: string; before: string; after: string; protected?: boolean }
const LABELS: Record<ImagePage['kind'], string> = { cover: '封面', opinion: '观点', voice: '原声', steps: '步骤' };

function CanvasPreview({ page, workId, compact = false }: {page: ImagePage; workId: string; compact?: boolean}) {
  const host = useRef<HTMLCanvasElement>(null);
  const [status, setStatus] = useState('正在检查字体与图片');
  const [error, setError] = useState(false);
  const [statusPage, setStatusPage] = useState<ImagePage | null>(null);
  const [paintedPage, setPaintedPage] = useState<ImagePage | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    // Draw on a detached canvas so an older async render cannot overwrite a newer preview.
    void renderPage(page, { signal: controller.signal,
      assetUrl: page.assetId ? `/ops/api/creation/works/${workId}/assets/${page.assetId}` : undefined,
    }).then(result => {
      if (controller.signal.aborted || !host.current) return;
      host.current.width = result.canvas.width; host.current.height = result.canvas.height;
      host.current.getContext('2d')?.drawImage(result.canvas, 0, 0);
      setStatusPage(page); setPaintedPage(page);
      setError(result.issues.length > 0);
      setStatus(result.issues.length ? [...new Set(result.issues.map(issue => issue.message))].join('；') : '画幅检查通过');
    }).catch((cause: unknown) => {
      if (controller.signal.aborted) return;
      setStatusPage(page); setPaintedPage(null);
      setError(true); setStatus(cause instanceof Error ? cause.message : '预览失败，请重新打开或替换图片');
    });
    return () => controller.abort();
  }, [page, workId]);
  return <figure className={compact ? styles.thumbnailPreview : styles.preview}>
    <canvas ref={host} width={1080} height={1440} style={{visibility: paintedPage === page ? 'visible' : 'hidden'}} aria-label={`${LABELS[page.kind]}预览：${page.title || '尚未填写'}`} />
    <figcaption role={compact ? undefined : "status"} className={error ? styles.error : styles.note}>{!compact && <span className={styles.stageCaption}>1080 × 1440 · 3:4</span>}{(!compact || error) && (statusPage === page ? status : '正在检查字体与图片')}</figcaption>
  </figure>;
}


const progressLabel = (value: ExportProgress) => ({ saving: '正在保存作品', freezing: '正在冻结保存版本',
  rendering: `正在绘制第 ${value.page ?? ''} / ${value.total ?? ''} 张`, uploading: `正在登记第 ${value.page ?? ''} / ${value.total ?? ''} 张`,
  finalizing: '正在核对并打包', complete: '图文包已生成，可下载' })[value.stage];

export function ImagePages(props: Props) {
  const { document: documentValue, workId, onChange, disabled = false } = props;
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [deleted, setDeleted] = useState<{page: ImagePage; index: number; baseline?: Revision; sources: WorkDocument['derivedSources']; excerptIds: string[]; citations: Citation[]}[]>([]);
  const [titleProposal, setTitleProposal] = useState<string | null>(null);
  const [titleUndo, setTitleUndo] = useState<{pageId: string; before: string; after: string} | null>(null);
  const [split, setSplit] = useState<{original: ImagePage; pages: ImagePage[]} | null>(null);
  const [allPreview, setAllPreview] = useState(false);
  const [inspectionId, setInspectionId] = useState<string | null>(null);
  const inspectionDialog = useRef<HTMLDialogElement>(null);
  const [validation, setValidation] = useState<{document: WorkDocument; issues: string[]} | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState('');
  const [pendingUpload, setPendingUpload] = useState<{file: File; pageId: string} | null>(null);
  const [error, setError] = useState('');
  const [localExports, setLocalExports] = useState<ExportRecord[]>([]);
  const [lastGeneratedDocument, setLastGeneratedDocument] = useState<WorkDocument | null>(null);
  const [bodyChanges, setBodyChanges] = useState<BodyChange[]>([]);
  const dismissedChanges = useRef(new Set<string>());
  const latestDocument = useRef(documentValue);
  const contentGeneration = useRef(0);
  const lastEpoch = useRef(documentValue.experienceEpoch);
  const lastSourceReset = useRef(props.sourceResetSequence);
  const [exportRetryAvailable, setExportRetryAvailable] = useState(false);
  const [exportUnconfirmed, setExportUnconfirmed] = useState(false);
  useLayoutEffect(() => {
    latestDocument.current = documentValue;
    if (lastEpoch.current === documentValue.experienceEpoch && lastSourceReset.current === props.sourceResetSequence) return;
    lastEpoch.current = documentValue.experienceEpoch;
    lastSourceReset.current = props.sourceResetSequence;
    contentGeneration.current += 1;
    setDeleted([]); setTitleProposal(null); setTitleUndo(null); setSplit(null);
    setValidation(null); setLastGeneratedDocument(null); setBodyChanges([]);
    dismissedChanges.current.clear();
  }, [documentValue, props.sourceResetSequence]);
  const workflow = useRef<ExportWorkflow | null>(null);
  const editablePages = documentValue.pages.filter(item => props.step === 'cover' ? item.kind === 'cover' : props.step === 'inner' ? item.kind !== 'cover' : true);
  const page = editablePages.find(item => item.id === selectedId) ?? editablePages[0];
  const selected = page?.id;

  useEffect(() => {
    if (inspectionId && inspectionDialog.current && !inspectionDialog.current.open) inspectionDialog.current.showModal();
  }, [inspectionId]);
  useEffect(() => {
    if (props.step !== 'export' && !allPreview) return;
    const controller = new AbortController();
    void (async () => {
      const issues: string[] = [];
      if (!documentValue.title.trim()) issues.push('补上笔记标题');
      if (!documentValue.paragraphs.some(item => item.text.trim())) issues.push('补上正文内容');
      if (!documentValue.pages.some(item => item.kind === 'cover')) issues.push('添加封面');
      for (const item of documentValue.pages) {
        try {
          const result = await renderPage(item, {signal: controller.signal,
            assetUrl: item.assetId ? `/ops/api/creation/works/${workId}/assets/${item.assetId}` : undefined});
          issues.push(...result.issues.map(issue => `${LABELS[item.kind]}「${item.title || '未命名'}」：${issue.message}`));
        } catch (cause) {
          if (controller.signal.aborted) return;
          issues.push(`${LABELS[item.kind]}：${cause instanceof Error ? cause.message : '画幅检查失败'}`);
        }
      }
      if (!controller.signal.aborted) setValidation({document: documentValue, issues: [...new Set(issues)]});
    })();
    return () => controller.abort();
  }, [allPreview, documentValue, props.step, workId]);

  useEffect(() => {
    let active = true;
    const digest = async (value: string) => Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(value))),
      byte => byte.toString(16).padStart(2,'0')).join('');
    // Material-use hashes survive navigation/reload; local component history alone cannot prove A09.
    const findPersistedChanges = async () => {
      const changes: BodyChange[] = [];
      for (const bodyUse of documentValue.uses) {
        if (bodyUse.target.kind !== 'paragraph' || bodyUse.state === 'needs_review') continue;
        const target = bodyUse.target;
        const paragraph = documentValue.paragraphs.find(item => item.id === target.paragraphId);
        if (!paragraph || await digest(paragraph.text) === bodyUse.placedTextHash) continue;
        for (const pageUse of documentValue.uses) {
          if (pageUse.target.kind !== 'pageBlock' || pageUse.canvasId !== bodyUse.canvasId) continue;
          const pageTarget = pageUse.target;
          const block = documentValue.pages.find(item => item.id === pageTarget.pageId)?.blocks.find(item => item.id === pageTarget.blockId);
          if (!block || block.text === paragraph.text) continue;
          const change: BodyChange = {pageId: pageTarget.pageId, blockId: pageTarget.blockId, before: block.text, after: paragraph.text,
            protected: pageUse.state !== 'current' || await digest(block.text) !== pageUse.placedTextHash};
          const key = JSON.stringify([change.pageId, change.blockId, change.after]);
          if (!dismissedChanges.current.has(key) && !changes.some(item => item.pageId === change.pageId && item.blockId === change.blockId && item.after === change.after)) changes.push(change);
        }
      }
      if (active) setBodyChanges(changes);
    };
    void findPersistedChanges().catch(() => { /* Existing unsaved-change prompts remain; no hash guess authorizes replacement. */ });
    return () => { active = false; };
  }, [documentValue]);


  const replacePage = (updated: ImagePage) => onChange({ ...documentValue, pages: documentValue.pages.map(item => item.id === updated.id ? updated : item) });
  const patch = (update: Partial<ImagePage>) => { if (page) replacePage({ ...page, ...update }); setSplit(null); };
  const applyTemplate = (templateVersion: string) => {
    if (!page) return;
    onChange({...documentValue, pages: documentValue.pages.map(item => page.kind === 'cover' || item.id === page.id ? {...item, templateVersion} : item)});
    setSplit(null);
  };
  const applyPalette = (palette: ImagePage['style']['palette']) => {
    if (!page) return;
    onChange({...documentValue, pages: documentValue.pages.map(item => page.kind === 'cover' || item.id === page.id ? {...item, style:{...item.style,palette}} : item)});
    setSplit(null);
  };
  const addPage = (kind: ImagePage['kind']) => {
    const added = newPage(kind);
    const cover = documentValue.pages.find(item => item.kind === 'cover');
    if (kind !== 'cover' && cover) { added.templateVersion = cover.templateVersion; added.style = {...cover.style}; }
    onChange({ ...documentValue, pages: kind === 'cover' ? [added, ...documentValue.pages] : [...documentValue.pages, added] });
    setSelectedId(added.id);
  };
  const movePage = (direction: -1 | 1) => {
    if (!page || page.kind === 'cover') return;
    const pages = [...documentValue.pages], index = pages.findIndex(item => item.id === page.id), next = index + direction;
    const neighbor = pages[next];
    if (!neighbor || neighbor.kind === 'cover') return;
    pages[index] = neighbor; pages[next] = page; onChange({ ...documentValue, pages });
  };
  const deletePage = () => {
    if (!page || page.kind === 'cover') return;
    const sources = documentValue.derivedSources.filter(source => 'pageId' in source.target && source.target.pageId === page.id);
    const excerptIds = documentValue.uses.flatMap(use => 'pageId' in use.target && use.target.pageId === page.id && use.excerptId ? [use.excerptId] : []);
    const citations = [...sources.map(source => source.citation), ...excerptIds.flatMap(id => {
      const excerpt = documentValue.excerpts.find(item => item.id === id);
      return excerpt ? [excerpt.citation] : [];
    })];
    setDeleted(current => [...current, {page, index: documentValue.pages.findIndex(item => item.id === page.id), baseline: props.sourceRevision, sources, excerptIds, citations}]);
    onChange({ ...documentValue, pages: documentValue.pages.filter(item => item.id !== page.id) });
    setSelectedId(null); setSplit(null);
  };
  const recoverPage = async () => {
    const last = deleted.at(-1); if (!last || busy) return;
    const generation = props.sourceCheckGeneration?.();
    setBusy(true); setError('');
    try {
      if (last.sources.length || last.excerptIds.length) {
        const baseline = last.baseline;
        const oldPage = baseline?.document.pages.find(item => item.id === last.page.id);
        const knownSources = last.sources.every(item => baseline?.document.derivedSources.some(source => JSON.stringify(source) === JSON.stringify(item)));
        const knownExcerpts = last.excerptIds.every(id => baseline?.document.excerpts.some(excerpt => excerpt.id === id));
        if (baseline && oldPage && knownSources && knownExcerpts && props.onReadRevision) {
          const source = await props.onReadRevision(baseline.id);
          const original = source.document.pages.find(item => item.id === last.page.id);
          const unavailable = last.excerptIds.some(id => source.document.excerpts.find(excerpt => excerpt.id === id)?.selectedText === null || !source.document.excerpts.some(excerpt => excerpt.id === id));
          if (!original || JSON.stringify(original) !== JSON.stringify(oldPage) || unavailable) { setError('来源当前不可用或图页已变化，暂不能恢复此页。'); return; }
        } else if (last.citations.length < last.sources.length + last.excerptIds.length || !props.onQualifySources || !await props.onQualifySources(last.citations)) {
          setError('来源当前不可用或无法核验，暂不能恢复此页。'); return;
        }
      }
      if (props.sourceCheckGeneration && generation !== props.sourceCheckGeneration()) {
        setError('来源状态已变化，请重新核验后再恢复此页。'); return;
      }
      const latest = latestDocument.current;
      const pages = [...latest.pages]; pages.splice(Math.min(last.index, pages.length), 0, last.page);
      const sources = [...latest.derivedSources];
      for (const item of last.sources) if (!sources.some(source => JSON.stringify(source) === JSON.stringify(item))) sources.push(item);
      onChange({ ...latest, pages, derivedSources: sources }); setDeleted(current => current.slice(0, -1)); setSelectedId(last.page.id);
    } catch { setError('无法核验来源，暂不能恢复此页。'); }
    finally { setBusy(false); }
  };
  const upload = async (file?: File, retryPageId?: string) => {
    if (!file) return;
    const targetId = retryPageId ?? page?.id;
    if (!targetId || !latestDocument.current.pages.some(item => item.id === targetId)) {
      setError('原目标页已不存在，待核对的图片仍保留；请先恢复原目标页再重试。');
      return;
    }
    setPendingUpload({file,pageId:targetId});
    setBusy(true); setError('');
    try {
      const asset = await props.onUploadAsset(file);
      const latest = latestDocument.current;
      if (!latest.pages.some(item => item.id === targetId)) {
        setError('图片已登记，但原目标页已不存在；待核对的图片仍保留，请先恢复原目标页再重试。');
        return;
      }
      onChange({ ...latest, pages: latest.pages.map(item => item.id === targetId ? { ...item, assetId: asset.id, crop: {x: 0, y: 0, width: 1, height: 1} } : item) });
      setMessage('自有图片已上传；保存作品后保留图片关联');
      setPendingUpload(null);
    } catch (cause) {
      if (cause instanceof ApiError && cause.answered) { setPendingUpload(null); setError('服务器未接纳这张图片，原图片仍保留。请检查图片格式与大小后重新选择。'); }
      else setError('图片上传结果尚未确认，原文件与原图片保留。请核实原请求并重试图片上传。');
    } finally { setBusy(false); }
  };
  const runExport = async (mode: 'new' | 'retry', record?: ExportRecord, singlePageId?: string) => {
    if (!props.exportTransport || !props.onSave) return;
    if (!workflow.current) workflow.current = new ExportWorkflow(props.exportTransport);
    setBusy(true); setError('');
    try {
      const progress = (value: ExportProgress) => setMessage(progressLabel(value));
      const result = record ? await workflow.current.resume(record, progress) : mode === 'retry' ? await workflow.current.retry(progress) :
        await workflow.current.start(workId, props.onSave, progress, singlePageId);
      setLocalExports(current => [result, ...current.filter(item => item.id !== result.id)]);
      props.onExportComplete?.(result);
      if (mode === 'new' && latestDocument.current.experienceEpoch === documentValue.experienceEpoch) setLastGeneratedDocument(documentValue);
      if (singlePageId) setMessage('单页 PNG 已生成，可在下方下载；其余图页可继续生成图文包');
    } catch (cause) {
      const prefix = workflow.current.hasUnconfirmed ? '生成结果尚未确认，请先核实原请求' : '生成未完成';
      setError(cause instanceof Error ? `${prefix}：${cause.message}。可重试当前冻结版本；若已修正文案，请生成新版。` : `${prefix}，请重试当前版本`);
    } finally { setExportRetryAvailable(workflow.current?.canRetry ?? false); setExportUnconfirmed(workflow.current?.hasUnconfirmed ?? false); setBusy(false); }
  };
  const records = [...localExports, ...(props.exports ?? []).filter(item => !localExports.some(local => local.id === item.id))];
  const locked = disabled || busy;
  const affected = bodyChanges.filter(change => change.pageId === selected);
  const showingExport = props.step === 'export' || allPreview;
  const currentValidation = validation?.document === documentValue ? validation.issues : null;
  const sourceLinks = page ? documentValue.uses.flatMap(use => {
    if (!('pageId' in use.target) || use.target.pageId !== page.id) return [];
    const canvas = documentValue.canvas.find(item => item.id === use.canvasId);
    const excerpt = documentValue.excerpts.find(item => item.id === (use.excerptId ?? canvas?.excerptId));
    return excerpt ? [{use, excerpt, canvas}] : [];
  }).filter((item,index,items) => items.findIndex(value => value.excerpt.id === item.excerpt.id) === index) : [];
  const needsCover = !documentValue.pages.some(item => item.kind === 'cover');
  const showStrip = !!page && (props.step === 'inner' || !props.step);
  const handoff = <div className={styles.handoff}>{props.handoff}</div>;
  const exportActions = <>
    <ActionButton busy={busy} variant="primary" disabled={locked || exportUnconfirmed || !props.onSave || !props.exportTransport || !documentValue.accountRef || !documentValue.pages.length || (showingExport && (currentValidation === null || currentValidation.length > 0))}
      onClick={() => { void runExport('new'); }}>保存并生成图文包</ActionButton>
    {exportRetryAvailable && error && <ActionButton busy={busy} disabled={locked} onClick={() => { void runExport('retry'); }}>重试当前冻结版本</ActionButton>}
    {!documentValue.accountRef && <p className={styles.note}>导出前先在作品中选择账号。</p>}
  </>;
  return <section className={styles.root} aria-label="封面与内页" data-step={props.step ?? 'all'}>
    <div className={styles.toolbar}>
      <div className={styles.actions}>
        {!showingExport && props.onUndo && <ActionButton variant="soft" disabled={locked || !props.canUndo} onClick={props.onUndo}>撤销图页编辑</ActionButton>}
        {!showingExport && props.onRedo && <ActionButton variant="soft" disabled={locked || !props.canRedo} onClick={props.onRedo}>重做图页编辑</ActionButton>}
        {!showingExport && deleted.length > 0 && <ActionButton disabled={locked || documentValue.pages.length >= 30} onClick={() => void recoverPage()}>恢复删除页</ActionButton>}
      </div>
      {!props.step && <ActionButton aria-pressed={allPreview} onClick={() => setAllPreview(value => !value)}>{allPreview ? '返回编辑' : '整组预览'}</ActionButton>}
    </div>
    {error && <p role="alert" className={styles.error}>{error}</p>}
    {pendingUpload && <ActionButton disabled={locked} onClick={() => { void upload(pendingUpload.file, pendingUpload.pageId); }}>核实并重试原图片上传</ActionButton>}
    {message && <p role="status" className={styles.note}>{lastGeneratedDocument && JSON.stringify(lastGeneratedDocument) !== JSON.stringify(documentValue) ? "作品有新编辑，当前版本尚未导出。历史图文包保留原内容。" : message}</p>}
    {showingExport ? <>
      {!needsCover && handoff}
      {documentValue.pages.length > 0 && <div className={styles.exportHeading}><h2>整组预览</h2><p>共 {documentValue.pages.length} 张图片 · 点击放大检查</p></div>}
      <div className={styles.exportLayout}>
        <div>
          {needsCover && <div className={styles.empty}>
            <h3>这篇运营稿还没有封面</h3>
            {handoff}
            <p>制作封面后可以预览整组图片。只需要文字时，回正文检查并复制。</p>
            <div className={styles.actions}>
              <ActionButton variant="primary" disabled={locked || (!props.onStepChange && documentValue.pages.length >= 30)}
                onClick={() => {
                  setAllPreview(false);
                  if (props.onStepChange) props.onStepChange('cover');
                  else addPage('cover');
                }}>制作封面</ActionButton>
              {props.onStepChange && <ActionButton onClick={() => props.onStepChange?.('body')}>回正文检查与复制</ActionButton>}
            </div>
          </div>}
          <div className={styles.previewGrid}>{documentValue.pages.map((item,index) => <div key={item.id} className={styles.previewItem}>
          <button className={styles.previewButton} onClick={() => setInspectionId(item.id)} aria-label={`放大${LABELS[item.kind]}：${item.title || '尚未填写'}`}>
            <CanvasPreview page={item} workId={workId} compact/>
            <span className={styles.previewLabel}>{String(index + 1).padStart(2,'0')} · {LABELS[item.kind]} <span><IntelligenceIcon name="zoom-in" size={16}/> 放大</span></span>
          </button>
          <ActionButton variant="quiet" onClick={() => { setSelectedId(item.id); setAllPreview(false); props.onStepChange?.(item.kind === 'cover' ? 'cover' : 'inner'); }}>编辑此页</ActionButton>
        </div>)}</div>
        </div>
        <aside className={styles.exportPanel}>
          <section><h3>笔记正文</h3><div className={styles.exportCopy}><strong>{documentValue.title || '尚未填写标题'}</strong><p>{documentValue.paragraphs.map(item => item.text).join('\n\n')}</p>{documentValue.tags.length > 0 && <p>{documentValue.tags.map(tag => `#${tag}`).join(' ')}</p>}</div>
            {!needsCover && <ActionButton disabled={!props.onStepChange} onClick={() => props.onStepChange?.('body')}>前往正文检查与复制</ActionButton>}
          </section>
          <section><h3>导出前检查</h3>{currentValidation === null ? <p className={styles.note} role="status">正在检查字体、图片与文字画幅…</p> : currentValidation.length ? currentValidation.map(issue => <p key={issue} className={styles.error}>{issue}</p>) : <>
            <p className={styles.check}>✓ 标题与正文已填写</p><p className={styles.check}>✓ {documentValue.pages.length} 张图片完整，文字未溢出</p></>}
            <div className={styles.exportButtons}>{exportActions}</div><p className={styles.note}>ZIP · PNG 1080 × 1440 · 正文.txt</p>
          </section>
        </aside>
      </div>
    </> : <>
      {page && handoff}
      {showStrip && <div className={styles.stripHeading}><span>封面之后的 {documentValue.pages.filter(item => item.kind !== 'cover').length} 张内页</span><span>点击切换，调整顺序</span></div>}
      {showStrip && <nav aria-label="图页顺序" className={styles.pageTabs}>{editablePages.map(item => {
        const index = documentValue.pages.indexOf(item);
        return <button key={item.id} aria-current={item.id === selected ? 'page' : undefined} onClick={() => { setSelectedId(item.id); setTitleProposal(null); setSplit(null); }}>
          <CanvasPreview page={item} workId={workId} compact/>
          <span>{String(index + 1).padStart(2, '0')} {LABELS[item.kind]} · {item.title || '尚未填写'}{bodyChanges.some(change => change.pageId === item.id) ? ' · 正文已更新' : ''}</span>
        </button>;
      })}<button className={styles.addThumb} disabled={locked || documentValue.pages.length >= 30} onClick={() => addPage('opinion')}><span className={styles.plus}>＋</span>添加内页</button></nav>}
      {!page ? <div className={styles.empty}>
        <h3>{props.step === 'cover' ? '为这篇运营稿制作封面' : '这篇运营稿还没有内页'}</h3>
        {handoff}
        <p>{props.step === 'cover' ? '可以沿用正文标题，也可以为封面另写一句。' : '从一张观点页开始，也可以改成原声或步骤。'}</p>
        <ActionButton disabled={locked || documentValue.pages.length >= 30} variant="primary"
          onClick={() => addPage(props.step === 'cover' ? 'cover' : 'opinion')}>{props.step === 'cover' ? '添加封面' : '添加内页'}</ActionButton>
      </div> : <div className={styles.editorLayout}>
        <div className={styles.controls}>
          <fieldset disabled={locked}>
            <legend>{page.kind === 'cover' ? '封面' : `第 ${editablePages.indexOf(page) + 1} 张内页`}</legend>
            <label>{page.kind === 'cover' ? '封面标题' : '内页标题'}<textarea aria-label="图页标题" rows={3} value={page.title} onChange={event => patch({title: event.target.value})}/></label>
            {page.kind === 'cover' && <ActionButton variant="quiet" onClick={() => setTitleProposal(documentValue.title)}>预览带入正文标题</ActionButton>}
            {titleProposal !== null && <div className={styles.notice}><p>将使用：{titleProposal || '正文标题尚未填写'}</p><div className={styles.actions}>
              <ActionButton disabled={!titleProposal} onClick={() => { setTitleUndo({pageId: page.id, before: page.title, after: titleProposal}); patch({title: titleProposal}); setTitleProposal(null); }}>确认带入标题</ActionButton><ActionButton variant="soft" onClick={() => setTitleProposal(null)}>取消带入</ActionButton></div></div>}
            {titleUndo?.pageId === page.id && <ActionButton variant="quiet" disabled={page.title !== titleUndo.after} onClick={() => { patch({title: titleUndo.before}); setTitleUndo(null); }}>撤销标题带入</ActionButton>}
            <label>副标题<textarea aria-label="副标题" rows={2} value={page.subtitle} onChange={event => patch({subtitle: event.target.value})}/></label>
            {page.kind !== 'cover' && <label>内页结构<SelectField label="内页结构" value={page.kind} options={[{ value: 'opinion', label: '观点' }, { value: 'voice', label: '原声' }, { value: 'steps', label: '步骤' }]} onChange={value => patch({kind: value as ImagePage['kind']})} /></label>}
            {page.kind === 'cover' ? <details className={styles.additionalCopy}><summary>更多封面文案{page.blocks.some(item => item.text.trim()) ? ' · 已填写' : ''}</summary>            {page.blocks.map((block, index) => <div key={block.id}><label>{page.kind === 'steps' ? `步骤 ${index + 1}` : `文案 ${index + 1}`}<textarea aria-label={page.kind === 'steps' ? `步骤 ${index + 1}` : `文案 ${index + 1}`} rows={page.kind === 'cover' ? 2 : 5} value={block.text} onChange={event => patch({blocks: page.blocks.map(item => item.id === block.id ? {...item, text: event.target.value} : item)})}/></label><ActionButton variant="quiet" onClick={() => patch({blocks: page.blocks.filter(item => item.id !== block.id)})}>移除文案 {index + 1}</ActionButton></div>)}
            <ActionButton variant="quiet" disabled={page.blocks.length >= 30} onClick={() => patch({blocks: [...page.blocks, {id: crypto.randomUUID(), text: ''}]})}>＋ 添加文案</ActionButton>
</details> : <>            {page.blocks.map((block, index) => <div key={block.id}><label>{page.kind === 'steps' ? `步骤 ${index + 1}` : `文案 ${index + 1}`}<textarea aria-label={page.kind === 'steps' ? `步骤 ${index + 1}` : `文案 ${index + 1}`} rows={page.kind === 'cover' ? 2 : 5} value={block.text} onChange={event => patch({blocks: page.blocks.map(item => item.id === block.id ? {...item, text: event.target.value} : item)})}/></label><ActionButton variant="quiet" onClick={() => patch({blocks: page.blocks.filter(item => item.id !== block.id)})}>移除文案 {index + 1}</ActionButton></div>)}
            <ActionButton variant="quiet" disabled={page.blocks.length >= 30} onClick={() => patch({blocks: [...page.blocks, {id: crypto.randomUUID(), text: ''}]})}>＋ 添加文案</ActionButton>
</>}
            <div className={styles.controlSection}><span className={styles.fieldLabel}>{page.kind === 'cover' ? '整组排版' : '这一页的排版'}</span><div className={styles.templatePicks}>{[['creation-v3-type','留白大字','大字'],['creation-v3-split','双色分栏','Aa'],['creation-v3-list','清单笔记','01']].map(([value,label,mark]) => <button key={value} className={styles.templatePick} data-template={value} aria-pressed={page.templateVersion === value} onClick={() => applyTemplate(value!)}><span className={styles.templateArt}>{mark}</span>{label}</button>)}</div>
              <label className={styles.srOnly}>模板<SelectField label="图页模板" value={page.templateVersion} options={[{ value: 'creation-v3-type', label: '留白大字' }, { value: 'creation-v3-split', label: '双色分栏' }, { value: 'creation-v3-list', label: '清单笔记' }, { value: 'creation-v1', label: '旧版 · 图像在上' }, { value: 'creation-v1-editorial', label: '旧版 · 标题在上' }]} onChange={applyTemplate} /></label>
              <span className={styles.fieldLabel}>配色</span><div className={styles.palettePicks}>{(['cream','sage','ink'] as const).map(value => <button key={value} aria-label={`配色：${{cream:'米白',sage:'鼠尾草绿',ink:'墨绿'}[value]}`} aria-pressed={page.style.palette === value} className={styles.palettePick} data-palette={value} onClick={() => applyPalette(value)}><span/></button>)}</div>
              <label className={styles.srOnly}>配色<SelectField label="图页配色" value={page.style.palette} options={[{ value: 'cream', label: '米白' }, { value: 'sage', label: '鼠尾草绿' }, { value: 'ink', label: '墨绿' }]} onChange={value => applyPalette(value as ImagePage['style']['palette'])} /></label>
              <label>文字对齐<SelectField label="图页文字对齐" value={page.style.alignment ?? 'start'} options={[{ value: 'start', label: '居左' }, { value: 'center', label: '居中' }, { value: 'end', label: '居右' }]} onChange={value => patch({style: {...page.style, alignment: value as ImagePage['style']['alignment']}})} /></label>
            </div>
            <details className={styles.controlSection} open={!!page.assetId}><summary>自有图片与裁切{page.assetId ? ' · 已关联' : ''}</summary><label><span><IntelligenceIcon name="upload" size={16}/> 自有图片</span><input aria-label="自有图片" type="file" disabled={pendingUpload !== null} accept="image/png,image/jpeg,image/webp" onChange={event => { void upload(event.target.files?.[0]); event.target.value = ''; }}/></label>
              {page.assetId && <><div className={styles.twoFields}>{(['x','y','width','height'] as const).map(key => <label key={key}>{({x:'横向位置',y:'纵向位置',width:'裁切宽度',height:'裁切高度'})[key]}<input type="number" min={key === 'width' || key === 'height' ? 1 : 0} max={100} value={Math.round(page.crop[key] * 100)} onChange={event => { const raw = Number(event.target.value) / 100; const crop = {...page.crop, [key]: Math.min(1, Math.max(key === 'width' || key === 'height' ? 0.01 : 0, raw))}; crop.x = Math.min(crop.x, 1 - crop.width); crop.y = Math.min(crop.y, 1 - crop.height); patch({crop}); }}/></label>)}</div><ActionButton variant="danger" onClick={() => patch({assetId: null})}>移除图片</ActionButton></>}
            </details>
            <div className={styles.controlSection}><ActionButton onClick={() => { const generation = contentGeneration.current; setBusy(true); setError(''); void previewSplit(page, {assetUrl: page.assetId ? `/ops/api/creation/works/${workId}/assets/${page.assetId}` : undefined}).then(pages => { if (contentGeneration.current === generation) setSplit({original: page, pages}); }).catch((cause: unknown) => setError(cause instanceof Error ? cause.message : '拆页预览失败')).finally(() => setBusy(false)); }}>预览长文拆页</ActionButton>
              {page.kind !== 'cover' && <div className={styles.pageTools}><div className={styles.actions}><ActionButton onClick={() => movePage(-1)} disabled={locked || documentValue.pages.indexOf(page) <= (documentValue.pages[0]?.kind === 'cover' ? 1 : 0)}><IntelligenceIcon name="move-up" size={16}/>上移</ActionButton><ActionButton onClick={() => movePage(1)} disabled={locked || documentValue.pages.at(-1)?.id === selected}><IntelligenceIcon name="move-down" size={16}/>下移</ActionButton></div><ActionButton variant="quiet" onClick={deletePage}>删除此页</ActionButton></div>}
              {(!props.step || props.step === 'inner') && <div className={styles.actions}>{(['opinion','voice','steps'] as const).map(kind => <ActionButton variant="quiet" key={kind} disabled={documentValue.pages.length >= 30} onClick={() => addPage(kind)}>添加{LABELS[kind]}页</ActionButton>)}</div>}
            </div>
          </fieldset>
          {sourceLinks.length > 0 && <section className={styles.sourceLinks}><h3>这一页的材料</h3>{sourceLinks.map(({use,excerpt,canvas}) => <div key={excerpt.id}><blockquote>{excerpt.selectedText ?? '原文暂不可展示'}</blockquote>{canvas?.expression && <p>{canvas.expression}</p>}<span className={styles.note}>{use.state === 'needs_review' ? '来源待核对' : use.contentOrigin === 'expression' ? '我的表达 · 保留出处' : '来源摘录'}</span>{props.onOpenSource && <ActionButton variant="quiet" onClick={() => props.onOpenSource?.(excerpt.id)}>回到出处 ↗</ActionButton>}</div>)}</section>}
          {affected.length > 0 && <div className={styles.notice}><p>关联正文已修改。核对后可带入此页。</p>{affected.map(change => { const current = page.blocks.find(block => block.id === change.blockId); const protectedEdit = change.protected || current?.text !== change.before; return <div key={change.blockId}><p>{change.after}</p><p className={styles.note}>{protectedEdit ? '此处已手动修改，保留当前文字。' : '确认后替换此段，其余图页保持原稿。'}</p><ActionButton disabled={locked || protectedEdit} onClick={() => { patch({blocks: page.blocks.map(block => block.id === change.blockId ? {...block, text: change.after} : block)}); setBodyChanges(items => items.filter(item => item !== change)); }}>带入这一段</ActionButton><ActionButton onClick={() => { dismissedChanges.current.add(JSON.stringify([change.pageId, change.blockId, change.after])); setBodyChanges(items => items.filter(item => item !== change)); }}>保留图页原稿</ActionButton></div>; })}</div>}
        </div>
        <div className={styles.editPreview}><div className={styles.canvasStage}><CanvasPreview page={page} workId={workId}/></div>{split && <div className={styles.notice}><p>拆页预览：{split.pages.length} 张；确认后替换当前页。关联文字拆开后需要重新核对出处。</p><div className={styles.previewGrid}>{split.pages.map(item => <CanvasPreview key={item.id} page={item} workId={workId}/>)}</div><ActionButton disabled={locked || documentValue.pages.length - 1 + split.pages.length > 30 || page !== split.original} onClick={() => { const index = documentValue.pages.findIndex(item => item.id === page.id), pages = [...documentValue.pages]; pages.splice(index, 1, ...split.pages); onChange({...documentValue, pages}); setSplit(null); }}>确认拆页</ActionButton><ActionButton variant="soft" onClick={() => setSplit(null)}>取消拆页</ActionButton></div>}</div>
      </div>}
    </>}
    {(showingExport || !props.step) && <div className={styles.exportArea}>
      {!showingExport && <div className={styles.actions}>{exportActions}<ActionButton busy={busy} disabled={locked || exportUnconfirmed || !selected || !props.onSave || !props.exportTransport || !documentValue.accountRef} onClick={() => { if (selected) void runExport('new', undefined, selected); }}>保存并生成此页 PNG</ActionButton></div>}
      {lastGeneratedDocument && JSON.stringify(lastGeneratedDocument) !== JSON.stringify(documentValue) && <p className={styles.note}>作品有新编辑。生成新版图文包后下载；历史包保留生成时的内容。</p>}
      {records.length > 0 && <details open={showingExport}><summary>已生成与中断的图文包（{records.length}）</summary>{records.map(record => <div key={record.id} className={styles.exportRecord}><p>{record.state === 'complete' ? '已完成图文包' : record.state === 'failed' ? '生成失败' : record.pages.some(item => item.sha256) ? '部分图页已生成' : '生成中断'} · {record.pages.length} 张图片 · {record.createdAt && Number.isFinite(Date.parse(record.createdAt)) ? humanMoment(record.createdAt) : "生成时间未记录"} · {record.revisionId === props.currentRevisionId ? "当前已保存版本" : "历史冻结版本"}</p><details><summary>版本详情</summary><p>冻结版本 {record.revisionId}</p></details><div className={styles.actions}>{record.pages.filter(item => item.sha256).map(item => <a key={item.pageId} href={exportPageUrl(record.id, item.pageId)} download={`${String(item.ordinal).padStart(2, '0')}.png`}>下载第 {item.ordinal} 张 PNG</a>)}</div>{record.state === 'complete' ? <a href={exportPackageUrl(record.id)} download>重新下载图文包</a> : <ActionButton busy={busy} disabled={locked || exportUnconfirmed || !props.exportTransport} onClick={() => { void runExport('retry', record); }}>继续生成原冻结版本</ActionButton>}</div>)}</details>}
    </div>}
    {props.step && <footer className={styles.stepFooter}><ActionButton onClick={() => props.onStepChange?.(props.step === 'cover' ? 'body' : props.step === 'inner' ? 'cover' : 'inner')}>← {props.step === 'cover' ? '返回正文' : props.step === 'inner' ? '返回封面' : '继续编辑'}</ActionButton>{props.step !== 'export' && <ActionButton variant="primary" onClick={() => props.onStepChange?.(props.step === 'cover' ? 'inner' : 'export')}>{props.step === 'cover' ? '编辑内页' : '整组预览'} →</ActionButton>}</footer>}
    {inspectionId && <dialog ref={inspectionDialog} className={styles.inspection} onClose={() => setInspectionId(null)}><div className={styles.inspectionHeader}><h2>检查图片</h2><ActionButton aria-label="关闭图片预览" onClick={() => { inspectionDialog.current?.close(); setInspectionId(null); }}><IntelligenceIcon name="close" size={16}/></ActionButton></div>{documentValue.pages.find(item => item.id === inspectionId) && <CanvasPreview page={documentValue.pages.find(item => item.id === inspectionId)!} workId={workId}/>}{message && <p role="status" className={styles.note}>{lastGeneratedDocument && JSON.stringify(lastGeneratedDocument) !== JSON.stringify(documentValue) ? "作品有新编辑，当前版本尚未导出。历史图文包保留原内容。" : message}</p>}{error && <p role="alert" className={styles.error}>{error}</p>}{records.filter(record => record.pages.some(item => item.pageId === inspectionId && item.sha256)).slice(0,1).map(record => <p key={record.id}><a href={exportPageUrl(record.id,inspectionId)} download>下载冻结版本 {record.revisionId.slice(0,8)} 的 PNG</a></p>)}<div className={styles.actions}><ActionButton busy={busy} disabled={locked || exportUnconfirmed || !props.onSave || !props.exportTransport || !documentValue.accountRef} onClick={() => { void runExport('new',undefined,inspectionId); }}>保存并生成此页 PNG</ActionButton><ActionButton onClick={() => { const inspected = documentValue.pages.find(item => item.id === inspectionId); setSelectedId(inspectionId); setInspectionId(null); setAllPreview(false); if (inspected) props.onStepChange?.(inspected.kind === 'cover' ? 'cover' : 'inner'); }}>编辑此页</ActionButton></div></dialog>}
  </section>;
}
