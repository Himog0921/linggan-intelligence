import { ExternalResearch } from './CorpusJudgment';
import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import { useQuery } from '@tanstack/react-query';
import { fetchDossier } from './dossierApi';
import { dossierKey } from './evidenceKeys';
import { dossierTabStatus } from './dossierTabStatus';
import { hideCachedReading } from './dossierPresent';
import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react';
import { CommentDeepCollect } from './CommentDeepCollect';
import { CollectionDetails } from './CollectionDetails';
import { DossierPanel } from './DossierPanel';
import { InspectorToolIcon } from './InspectorToolIcon';
import { Lightbox } from './Lightbox';
import { ObservationRecordSection } from './ObservationRecordSection';
import { AuthorFact, Engagement } from './WorkParts';
import { publishedCopy } from './evidencePresent';
import { SourceNote } from './Primitives';
import { ReadingPanel, type PanelContext } from './ReadingPanel';
import { InspectorResearchAction } from './InspectorResearchAction';
import { EvidenceTemplateAction } from './EvidenceTemplateAction';
import { errorCode } from './evidenceFeedback';
import { useToast } from './toastContext';
import { apiPath } from './evidencePaths';
import { workTitle } from './evidencePresent';
import { PANELS, TABS, type PanelWidth, type TabKey } from './evidenceQuery';
import type { WorkDetail, WorkItem } from './evidenceTypes';
import { mediaObjects, type ViewerObject } from './mediaObjects';
import { reobservationAccess } from './reobservationAccess';
import { useCommentChannel } from './useCommentChannel';
import { useInspectorTabScroll } from './useInspectorTabScroll';
import { useReobservation } from './useReobservation';
import page from './EvidencePage.module.css';
import styles from './Inspector.module.css';
import dossierStyles from './DossierDocument.module.css';
import actionStyles from '../../../shared/ActionButton.module.css';

export interface DetailState {
  status: 'idle' | 'loading' | 'error' | 'ready' | 'incomplete';
  data: WorkDetail | null;
  error: unknown;
  /** 作品是按地址里的 `work` 直读的（不在已读到的页内）。 */
  direct: boolean;
}

export interface InspectorProps {
  domain: string;
  selectedRef: string | null;
  listItem: WorkItem | null;
  detail: DetailState;
  tab: TabKey;
  width: PanelWidth;
  /** 抽屉模式（≤1180px）：检查器是盖在列表上的抽屉，宽度控件与「×」隐藏。 */
  drawer: boolean;
  open: boolean;
  onTab: (tab: TabKey) => void;
  onWidth: (width: PanelWidth) => void;
  onClose: () => void;
  onBack: () => void;
  onRetry: () => void;
  /** 重新读取作品详情；返回是否成功（复观测终态后用来对账）。 */
  onRefresh: () => Promise<boolean>;
}

const WIDTH_LABELS: Record<PanelWidth, string> = { normal: '标准', wide: '加宽', focus: '专注' };
const WIDTH_TITLES: Record<PanelWidth, string> = { normal: '标准宽度', wide: '加宽', focus: '专注' };

function stateText(props: Pick<InspectorProps, 'selectedRef' | 'detail'>): { text: string; code: string | null } | null {
  const { selectedRef, detail } = props;
  if (selectedRef === null) return { text: '尚未选择作品', code: null };
  if (detail.status === 'loading' || detail.status === 'idle') return { text: '正在读取当前作品详情', code: null };
  if (detail.status === 'incomplete') return { text: '来源信息不完整', code: null };
  if (detail.status === 'error') {
    const code = errorCode(detail.error);
    return code === 'material_not_found' && detail.direct ? { text: '当前领域无法读取这篇作品', code } : { text: '当前作品详情读取失败', code };
  }
  return null;
}

function unavailableNote(detail: DetailState): string | null {
  if (detail.status === 'incomplete') return '来源信息不完整：列表没有提供可用的同源 detailUrl。';
  if (detail.status !== 'error') return null;
  return errorCode(detail.error) === 'material_not_found' && detail.direct
    ? '这篇作品可能未收录于所选领域，或当前缺少可读取的材料；请切换领域或从作品列表重新选择。'
    : '当前详情未读取，列表通道仍可查看，但不能据此补造检查器内容。';
}

interface BodyProps {
  detail: WorkDetail;
  listItem: WorkItem | null;
  domain: string;
  tab: TabKey;
  onRefresh: () => Promise<boolean>;
}

/** 一件作品的面板内容。按作品引用重建：评论原文、复观测结果、底稿状态都不跨作品保留。 */
function WorkBody({ detail, listItem, domain, tab, onRefresh }: BodyProps) {
  const { item, inspector, channels } = detail;
  const commentsUrl = apiPath(channels.commentsUrl);
  const comments = useCommentChannel(commentsUrl);
  const toast = useToast();
  const workLabel = workTitle(item);
  const reobservation = useReobservation({
    actionPath: reobservationAccess(item, channels.reobservation).actionPath,
    onTerminal: onRefresh,
    onReceipt: result => {
      if (result.tone === 'success') {
        toast.notify({ key: `${item.ref}:reobserve`, tone: 'success', text: result.text, context: workLabel });
      } else if (result.tone === 'unknown') {
        toast.notify({ key: `${item.ref}:reobserve`, tone: 'unknown', text: '提交结果未确认，请核对原请求', context: workLabel });
      }
    },
  });
  const [viewer, setViewer] = useState<{ objects: readonly ViewerObject[]; index: number } | null>(null);
  const fragment = (listItem ?? item).fragment;
  const context: PanelContext = {
    item,
    inspector,
    channels: { ...channels, commentsUrl },
    listItem,
    comments,
    onOpenViewer: index => setViewer({ objects: mediaObjects(inspector, fragment), index }),
  };
  const recheck = () => void onRefresh();
  return (
    <>
      <Panel id="overview" active={tab === 'overview'}>
        <ReadingPanel context={context} domain={domain} active={tab === 'overview'} />
      </Panel>
      <Panel id="dossier" active={tab === 'dossier'}>
        <DossierPanel
          work={item.ref}
          domain={domain}
          active={tab === 'dossier'}
        />
      </Panel>
      {/* 采集记录（Mog 2026-10-23、2026-11-02）：先答「看过几次、数字怎么变、要不要再看、评论要不要采全」；
          来源、采集时间、材料状态、停止原因与必要编号收进文末默认收起的「采集详情」。 */}
      <Panel id="trace" active={tab === 'trace'}>
        <ObservationRecordSection item={item} inspector={inspector} channel={channels.reobservation} domain={domain} state={reobservation} onRecheck={recheck} />
        <CommentDeepCollect item={item} inspector={inspector} domain={domain} />
        <CollectionDetails context={context} />
      </Panel>
      {viewer ? <Lightbox objects={viewer.objects} index={viewer.index} onIndex={index => setViewer({ ...viewer, index })} onClose={() => setViewer(null)} /> : null}
    </>
  );
}

function Panel({ id, active, children }: { id: TabKey; active: boolean; children: React.ReactNode }) {
  return (
    <div role="tabpanel" id={`evidence-panel-${id}`} aria-labelledby={`evidence-tab-${id}`} hidden={!active}>
      {children}
    </div>
  );
}

/**
 * 检查器：头部（宽度、关闭、状态、三个标签）与三个面板。标签 `role=tab`，漫游焦点，← → Home End 切换；
 * 抽屉模式下 Esc 关闭、「← 返回当前作品」把所选行滚入视野。关闭着的抽屉是惰性的（不在 tab 顺序里、读屏读不到）。
 */
export function Inspector(props: InspectorProps) {
  const { domain, selectedRef, listItem, detail, tab, width, drawer, open, onTab, onWidth, onClose, onBack, onRetry, onRefresh } = props;
  const titleId = useId();
  const surface = useRef<HTMLElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  useInspectorTabScroll(body, selectedRef, tab, detail.status === 'ready' && detail.data !== null);
  const tabs = useRef<Record<string, HTMLButtonElement | null>>({});
  const state = stateText(props);
  const note = unavailableNote(detail);
  const work = detail.data?.item ?? listItem;
  // Subscribe to the canonical reading already fetched by the active panel; never prepare on read.
  const canonical = useQuery({ queryKey: dossierKey(domain, selectedRef ?? ''), queryFn: ({ signal }) => fetchDossier(selectedRef ?? '', domain, signal), enabled: false, gcTime: 0 });
  const dossier = hideCachedReading(canonical.error) ? undefined : canonical.data?.dossier;
  const readingStatus = dossierTabStatus(dossier, canonical.error, canonical.isFetching);
  const title = dossier && work ? dossier.note.displayTitle ?? '无标题' : work ? workTitle(work) : '请选择一个作品材料集合';
  const originalUrl = work?.platform === 'xhs' ? detail.data?.inspector.sourceNoteUrl : null;
  const originalLink = originalUrl ? (
    <a className={`${actionStyles.action} ${actionStyles.outline} ${styles.openOriginal}${drawer ? '' : ` ${styles.openOriginalTool}`}`} href={originalUrl} target="_blank" rel="noopener noreferrer"><IntelligenceIcon name="external" size={16}/>打开原文</a>
  ) : null;

  useEffect(() => {
    if (drawer && open) back.current?.focus({ preventScroll: true });
  }, [drawer, open]);

  // S1只读非模态抽屉：内层浮层优先；拖出抽屉不算点空白，列表仍可直接切换作品。
  useEffect(() => {
    if (!drawer || !open) return;
    let outside = false;
    const blocked = () => document.querySelector('dialog[open], [role="listbox"]') !== null;
    const isOutside = (event: PointerEvent) => event.target instanceof Node && !surface.current?.contains(event.target);
    const down = (event: PointerEvent) => { outside = !blocked() && isOutside(event); };
    const up = (event: PointerEvent) => {
      if (outside && !blocked() && isOutside(event)) onClose();
      outside = false;
    };
    const cancel = () => { outside = false; };
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented || blocked()) return;
      event.preventDefault(); onClose();
    };
    document.addEventListener('keydown', onKey);
    document.addEventListener('pointerdown', down, true);
    document.addEventListener('pointerup', up, true);
    document.addEventListener('pointercancel', cancel, true);
    return () => {
      document.removeEventListener('keydown', onKey);
      document.removeEventListener('pointerdown', down, true);
      document.removeEventListener('pointerup', up, true);
      document.removeEventListener('pointercancel', cancel, true);
    };
  }, [drawer, open, onClose]);

  function onTabKey(event: KeyboardEvent) {
    const keys = ['ArrowLeft', 'ArrowRight', 'Home', 'End'];
    if (!keys.includes(event.key)) return;
    event.preventDefault();
    const index = TABS.findIndex(([key]) => key === tab);
    let next = index;
    if (event.key === 'ArrowLeft') next = (index - 1 + TABS.length) % TABS.length;
    if (event.key === 'ArrowRight') next = (index + 1) % TABS.length;
    if (event.key === 'Home') next = 0;
    if (event.key === 'End') next = TABS.length - 1;
    const target = TABS[next]?.[0];
    if (target) {
      onTab(target);
      tabs.current[target]?.focus();
    }
  }

  return (
    <aside ref={surface} className={`${styles.inspector}${tab === 'dossier' ? ` ${dossierStyles.dossierInspector}` : ''}`} aria-labelledby={titleId} data-width={width} data-drawer-open={drawer && open} inert={drawer && !open ? true : undefined}>
      <header className={styles.head}>
        <button ref={back} type="button" className={styles.back} onClick={onBack}>
          ← 返回当前作品
        </button>
        <h2 id={titleId} className="v7-sr-only">
          {title}
        </h2>
        {drawer ? null : (
          <div className={styles.tools}>
            {originalLink}
            <div className={styles.widths} role="group" aria-label="检查器宽度">
              {PANELS.map(candidate => (
                <button key={candidate} type="button" aria-pressed={width === candidate} title={WIDTH_TITLES[candidate]} onClick={() => onWidth(candidate)}>
                  <InspectorToolIcon name={candidate}/>
                  <span className="v7-sr-only">{WIDTH_LABELS[candidate]}</span>
                </button>
              ))}
            </div>
            <button type="button" className={styles.close} title="关闭检查器" onClick={onClose}>
              <InspectorToolIcon name="close"/>
              <span className="v7-sr-only">关闭检查器</span>
            </button>
          </div>
        )}
        {work ? <div className={styles.workSummary}>
          {drawer ? originalLink : null}
          <h3 className={styles.workTitle} title={title} data-work-title>{title}</h3>
          {dossier?.note.displayTitleBasis === 'cover' ? <span className={styles.workPlatform}>封面整理标题</span> : null}
          <div className={styles.workByline}>
            <AuthorFact item={work} />
            <span className={styles.workPlatform}>{work.platform.toUpperCase()}</span>
            <span className={styles.workDate}>{publishedCopy(work.display, { compact: true, withFieldName: false })}</span>
          </div>
          <div className={styles.workActions}>
            <Engagement engagement={work.display.engagement} />
            <div className={styles.researchAction}>
              <ExternalResearch item={work}><InspectorResearchAction
                key={`research:${domain}:${work.ref}`}
                domain={domain}
                work={work.ref}
                revision={dossier?.revision}
                asOf={dossier?.asOf}
                onSubmitted={() => onTab('dossier')}
              /></ExternalResearch>
              {tab === 'dossier' && dossier?.materials.some(material => ['body', 'image', 'audio'].includes(material.kind)
                && material.sourceState === 'present' && material.blocks.length > 0)
                ? <EvidenceTemplateAction key={`template:${domain}:${work.ref}`} domainRef={domain} workRef={work.ref} materialRevision={dossier.materialRevision} hasAuthorBody={dossier.materials.some(material => material.kind === 'body' && material.sourceState === 'present' && material.blocks.length > 0)} /> : null}
            </div>
          </div>
        </div> : null}
        <div className={styles.state} role="status" data-empty={state === null}>
          {state ? (
            <>
              <strong>{state.text}</strong>
              {detail.status === 'error' ? (
                <button type="button" className={page.textButton} onClick={onRetry}>
                  重试读取
                </button>
              ) : null}
            </>
          ) : null}
        </div>
        <div className={styles.tabs} role="tablist" aria-label="作品证据详情" onKeyDown={onTabKey}>
          {TABS.map(([key, label]) => (
            <button
              key={key}
              ref={element => {
                tabs.current[key] = element;
              }}
              type="button"
              role="tab"
              id={`evidence-tab-${key}`}
              aria-controls={`evidence-panel-${key}`}
              aria-selected={tab === key}
              aria-label={key === 'dossier' && readingStatus ? `研究底稿，${readingStatus.description}` : undefined}
              tabIndex={tab === key ? 0 : -1}
              onClick={() => onTab(key)}
            >
              {label}
              {key === 'dossier' && readingStatus ? <span className={styles.tabStatus} data-tone={readingStatus.tone} title={readingStatus.description} aria-hidden="true">{readingStatus.label}</span> : null}
            </button>
          ))}
        </div>
      </header>
      <div ref={body} className={`${styles.body}${tab === 'dossier' ? ` ${dossierStyles.dossierHost}` : ''}`} data-current-tab={tab}>
        {detail.status === 'ready' && detail.data && selectedRef ? (
          <WorkBody key={selectedRef} detail={detail.data} listItem={listItem} domain={domain} tab={tab} onRefresh={onRefresh} />
        ) : (
          TABS.map(([key]) => (
            <Panel key={key} id={key} active={tab === key}>
              {tab === key && note ? <SourceNote>{note}</SourceNote> : null}
            </Panel>
          ))
        )}
      </div>
    </aside>
  );
}
