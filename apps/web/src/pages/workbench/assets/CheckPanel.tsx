import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { keepPreviousData, useQuery, useQueryClient } from '@tanstack/react-query';
import { ActionButton } from '../../../shared/ActionButton';
import { ApiError } from '../../../shared/api';
import { RequestIdentities } from '../../../shared/requestIdentity';
import { ModalDialog } from '../../../corpus/ModalDialog';
import { OpsConfirmDialog } from '../../ops/ui';
import type { Citation, Revision, WorkDocument } from '../workbenchModel';
import { readWork } from '../workbenchApi';
import * as api from './assetsApi';
import { blockedFindings, type Experience, type Finding, type Fix, type Level, type Location, type Sentence } from './assetsModel';
import { adoptTitle, applyRange, bridgeFromSentence, countByLevel, identityCommand, insertExperience, nextSentence, withBridge, withoutTag } from './assetsText';
import { BridgeSlot } from './BridgeSlot';
import { IdentityForm } from './IdentityForm';
import { MaterialsTab } from './MaterialsTab';
import { PreviewTab } from './PreviewTab';
import { TitlesTab, type TitleTools } from './TitlesTab';
import styles from './Assets.module.css';
import { SelectField } from '../../../shared/SelectField';

export type PanelView = 'review' | 'checks' | 'materials' | 'titles' | 'preview';
type SaveState = 'saved' | 'dirty' | 'saving' | 'failed' | 'unknown' | 'conflict';
const CHECK_DELAY_MS = 450;

async function writeClipboard(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** Holds the last value that has been still for a moment, and never while a Chinese input is open. */
function useSettled(document: WorkDocument, hold: boolean) {
  const key = JSON.stringify(api.checkDocument(document));
  const [state, setState] = useState({ key, document });
  useEffect(() => {
    if (hold || state.key === key) return;
    const timer = window.setTimeout(() => setState({ key, document }), CHECK_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [key, document, hold, state.key]);
  return { settled: state.document, settledKey: state.key, currentKey: key };
}

/**
 * Checks and copy for one draft (CREATION-ASSETS-001 S1a). The rules live on the server: this panel
 * shows what they found, applies the fixes the server offered through the normal save, and only
 * copies the saved revision once nothing is left in 必改.
 */
export function CheckPanel({ workId, domainRef, document, revision, saveState, composing, locked, active, pendingConfirmation, setPendingConfirmation, confirmationIdentities, tagsDraft, onTagsChange, edit, saveCurrent, onGoCover, onOpenSource, view, onViewChange, onGoDesk = () => undefined, onPlaceCard = () => undefined, onOpenAssets = () => undefined, titleTools, copyContainer, titleContainer, onReviewMount, sensitiveVisible = true, withdrawalInvalidated = false }: {
  workId: string; domainRef: string; document: WorkDocument; revision: Revision; saveState: SaveState; composing: boolean; locked: boolean; active: boolean;
  pendingConfirmation: string | null; setPendingConfirmation: (receipt: string | null) => void; confirmationIdentities: RequestIdentities;
  tagsDraft: string; onTagsChange: (value: string) => void; edit: (next: WorkDocument) => void; saveCurrent: () => Promise<Revision>; onGoCover: () => void;
  copyContainer?: HTMLElement | null;
  onReviewMount?: (node: HTMLDivElement | null) => void;
  titleContainer?: HTMLElement | null;
  onOpenSource?: (source: Citation) => void;
  /** Which sidebar tab is showing, when the page wants to drive it (e.g. 找标题 in the editor). */
  view?: PanelView; onViewChange?: (view: PanelView) => void;
  /** Sidebar shortcuts: open the desk, open the placement dialog for a desk card, open the asset library on a tab. */
  onGoDesk?: () => void; onPlaceCard?: (blockId: string) => void; onOpenAssets?: (kind: 'experience') => void;
  /** Title generation as the page runs it; absent where the page has none (tests, read-only views). */
  titleTools?: TitleTools;
  sensitiveVisible?: boolean; withdrawalInvalidated?: boolean;
}) {
  const uid = useId();
  const queryClient = useQueryClient();
  const [identities] = useState(() => new RequestIdentities());
  const [notice, setNotice] = useState('');
  const [copying, setCopying] = useState(false);
  const [manual, setManual] = useState<{ text: string; receiptRef: string } | null>(null);
  const [ownView, setOwnView] = useState<PanelView>('checks');
  const panelView = view ?? ownView;
  const setPanelView = (next: PanelView) => { setOwnView(next); onViewChange?.(next); };
  const access = useRef({ permitted: active && sensitiveVisible && !withdrawalInvalidated, generation: 0 });
  const permitted = active && sensitiveVisible && !withdrawalInvalidated;
  useLayoutEffect(() => {
    access.current = { permitted, generation: access.current.generation + 1 };
    return () => { access.current = { permitted: false, generation: access.current.generation + 1 }; };
  }, [permitted]);
  const [identityOpen, setIdentityOpen] = useState(false);
  const [bioConfirm, setBioConfirm] = useState(false);
  const [bridgeConfirm, setBridgeConfirm] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  const accountSelect = useRef<HTMLSpanElement>(null);
  const bridgeText = useRef<HTMLTextAreaElement>(null);
  const slotTop = useRef<HTMLDivElement>(null);
  const settings = useRef<HTMLDetailsElement>(null);
  const skipChosen = useRef(false);
  // Discard cached clipboard text when a referenced experience is withdrawn.
  useEffect(() => { if (withdrawalInvalidated) {
    // eslint-disable-next-line react-hooks/set-state-in-effect
    setManual(null);
  } }, [withdrawalInvalidated]);
  const checkInput = useMemo(() => ({ ...document, tags: tagsDraft.split(/\s+/u).filter(Boolean) }), [document, tagsDraft]);
  const { settled, settledKey, currentKey } = useSettled(checkInput, composing);
  const fresh = settledKey === currentKey && !composing;

  const accounts = useQuery({ queryKey: ['creation-assets', 'accounts', domainRef], queryFn: ({ signal }) => api.listAccounts(domainRef, signal), enabled: active, gcTime: 0 });
  const report = useQuery({
    queryKey: ['creation-assets', 'checks', workId, settledKey], queryFn: ({ signal }) => api.checkDraft(settled, signal, workId),
    retry: false, staleTime: 0, gcTime: 0, placeholderData: keepPreviousData,
  });
  const refetchReport = report.refetch;
  const wasActive = useRef(active);
  useEffect(() => {
    if (active && !wasActive.current) void refetchReport();
    wasActive.current = active;
  }, [active, refetchReport]);
  useEffect(() => {
    if (!active || typeof BroadcastChannel === 'undefined') return;
    const channel = new BroadcastChannel('linggan-creation-experience-events');
    channel.onmessage = event => { if (event.data === 'persona-changed' || event.data === 'identity-changed') void queryClient.invalidateQueries({ queryKey: ['creation-assets', 'checks', workId] }); };
    return () => channel.close();
  }, [active, queryClient, workId]);
  const state = report.data?.bridgeState ?? null;
  const usable = useQuery({
    queryKey: ['creation-assets', 'candidates', document.accountRef], enabled: state === 'ready' && !!document.accountRef,
    queryFn: ({ signal }) => api.candidates(document.accountRef ?? '', signal), gcTime: 0,
  });
  const copied = useQuery({ queryKey: ['creation-assets', 'copy-status', workId], queryFn: ({ signal }) => api.copyStatus(workId, signal), gcTime: 0 });

  const findings = report.data?.findings ?? [];
  const counts = countByLevel(findings);
  const account = accounts.data?.find(item => item.accountRef === document.accountRef) ?? null;
  const reportOk = report.isSuccess && fresh && !report.isFetching;
  const wasCopied = copied.data?.copied?.revisionId === revision.id && saveState === 'saved';
  const saveBlocked = saveState === 'failed' || saveState === 'unknown' || saveState === 'conflict';
  const canCopy = reportOk && counts.must === 0 && !saveBlocked && !copying && !locked && !composing && !pendingConfirmation;
  const copyWhy = composing ? '请先完成中文输入' : saveBlocked ? '稿件还没有保存成功' : !reportOk ? '正在检查…' : counts.must > 0 ? '必改清零后才能复制' : '';
  const fixable = reportOk && !locked && !busy;
  const bridgeSummary = document.bridge?.skip ? '这篇不植入' : document.bridge?.sentence ? `${reportOk ? state === 'ready' ? '已放入' : '已选，当前不放入' : report.isError ? '已选，核验失败' : '已选，等待核验'}：${document.bridge.sentence.text}` : '尚未放入衔接句';

  useEffect(() => {
    if (!active || !reportOk || state !== 'ready' || !report.data?.findings.some(f => f.rule === 'R-M4') || locked || busy || copying
      || bridgeConfirm !== null || skipChosen.current || document.bridge?.skip || document.bridge?.sentence || !usable.data?.items.length) return;
    const first = usable.data.items[0];
    if (first) edit(withBridge(document, { skip: false, sentence: bridgeFromSentence(first) }));
  }, [active, reportOk, report.data, state, locked, busy, copying, bridgeConfirm, document, usable.data, edit]);

  function reload() {
    void queryClient.invalidateQueries({ queryKey: ['creation-assets'] });
  }
  function select(element: HTMLInputElement | HTMLTextAreaElement | null, start: number, end: number) {
    if (!element) return;
    element.focus();
    element.setSelectionRange(Math.min(start, element.value.length), Math.min(end, element.value.length));
  }
  function locate(location: Location) {
    const root = window.document;
    switch (location.kind) {
      case 'paragraph': return select(root.querySelector<HTMLTextAreaElement>(`[data-paragraph="${location.id}"]`), location.start, location.end);
      case 'title': return select(root.querySelector<HTMLInputElement>('input[aria-label="正文标题"]'), location.start, location.end);
      case 'bridge': if (settings.current) settings.current.open = true; return select(bridgeText.current, location.start, location.end);
      case 'tag': return root.querySelector<HTMLInputElement>('input[aria-label="确认发布标签"]')?.focus();
      case 'cover': return onGoCover();
      case 'slot': if (settings.current) settings.current.open = true; return slotTop.current?.scrollIntoView?.({ block: 'nearest' });
      case 'text': return undefined;
    }
  }
  /** Rewrites the located text through the ordinary edit, so undo, autosave and the checks all follow. */
  function rewrite(location: Location, replacement: string | null) {
    if (location.kind === 'paragraph') {
      const target = document.paragraphs.find(paragraph => paragraph.id === location.id);
      if (!target) return;
      const text = applyRange(target.text, location.start, location.end, replacement);
      edit({ ...document, paragraphs: document.paragraphs.map(paragraph => paragraph.id === location.id ? { ...paragraph, text } : paragraph) });
    } else if (location.kind === 'title') {
      edit({ ...document, title: applyRange(document.title, location.start, location.end, replacement) });
    } else if (location.kind === 'bridge' && document.bridge?.sentence) {
      const sentence = document.bridge.sentence;
      edit(withBridge(document, { sentence: { ...sentence, text: applyRange(sentence.text, location.start, location.end, replacement), edited: true } }));
    }
  }
  async function pick(swap: boolean) {
    const items = usable.data?.items ?? (document.accountRef ? (await api.candidates(document.accountRef)).items : []);
    const next = nextSentence(items, swap ? document.bridge?.sentence?.sentenceCode ?? null : null);
    if (next) edit(withBridge(document, { skip: false, sentence: bridgeFromSentence(next) }));
    else setNotice('这个身份还没有审核通过的衔接句，先去资产库的“衔接句”里添加并审核。');
  }
  /** Puts one of our own past titles into the draft through the ordinary edit; the checks then look at it like any other text. */
  function adoptOwnTitle(kind: 'cover' | 'note', text: string) {
    const next = adoptTitle(document, kind, text);
    if (next) edit(next); else setNotice('这篇已经有 30 页图，不能再加封面页，先删掉一页再用作封面。');
  }
  function chooseBridge(sentence: Sentence) {
    edit(withBridge(document, { skip: false, sentence: bridgeFromSentence(sentence) }));
  }
  function insertFromLibrary(experience: Experience) {
    const next = insertExperience(document, experience);
    if (next) edit(next);
  }
  async function fix(finding: Finding, action: Fix) {
    if (!fixable) return;
    setNotice('');
    try {
      switch (action.action) {
        case 'skipBridge': return setBridgeConfirm(true);
        case 'autoPickBridge': return await pick(false);
        case 'swapBridge': return await pick(true);
        case 'chooseAccount': if (settings.current) settings.current.open = true; return accountSelect.current?.querySelector('button')?.focus();
        case 'openIdentity': return setIdentityOpen(true);
        case 'confirmBioWritten': return setBioConfirm(true);
        case 'editByHand': return locate(finding.location);
        case 'deleteMatch': return rewrite(finding.location, null);
        case 'replaceText': return rewrite(finding.location, action.replacement);
        case 'removeTag': return finding.location.kind === 'tag' ? onTagsChange(withoutTag(tagsDraft, finding.location.index)) : undefined;
        case 'copyBioSuggestion':
          setNotice((await writeClipboard(action.text)) ? '已复制建议简介：去账号简介里粘贴，改好后回来点“我已改好简介”。' : `没能自动复制，请手动复制：${action.text}`);
          return;
      }
    } catch (error) {
      setNotice(api.assetsErrorText(error));
    }
  }
  async function confirmBio() {
    if (!account || busy) return;
    setBusy(true);
    try {
      const requestId = identities.keyFor('bio', JSON.stringify({ revision: account.identity?.revision ?? 0, bio: true }));
      await api.putIdentity(account.accountRef, identityCommand(account.identity, { bioDisclosesRelation: true }, requestId));
      identities.settle('bio');
      setBioConfirm(false);
      reload();
    } catch (error) {
      if (error instanceof ApiError && error.answered) identities.settle('bio');
      setNotice(api.assetsErrorText(error));
    } finally {
      setBusy(false);
    }
  }
  async function saveBack(sentence: { group: 'parent' | 'coach'; text: string }) {
    setBusy(true);
    try {
      const body = { group: sentence.group, text: sentence.text, origin: 'saved_back' as const };
      const requestId = identities.keyFor('save-back', JSON.stringify(body));
      const receipt = await api.createSentence({ ...body, requestId });
      identities.settle('save-back');
      setNotice(`已存回衔接句库（${receipt.sentence.code}），待审核后才会被别的稿子用到。`);
      reload();
    } catch (error) {
      const refused = blockedFindings(error);
      if (error instanceof ApiError && error.answered) identities.settle('save-back');
      setNotice(refused ? `没有存回：${refused[0]?.message ?? '含有不能入库的说法'}` : api.assetsErrorText(error));
    } finally {
      setBusy(false);
    }
  }
  async function confirmClipboard(receiptRef: string) {
    const requestId = confirmationIdentities.keyFor('confirm', receiptRef);
    await api.confirmCopy(workId, receiptRef, { requestId });
    confirmationIdentities.settle('confirm');
    await Promise.all([
      queryClient.invalidateQueries({ queryKey: ['creation-assets', 'copy-status', workId] }),
      queryClient.invalidateQueries({ queryKey: ['creation-works', domainRef] }),
    ]);
  }
  async function recordClipboard(receiptRef: string, warnCount = 0) {
    setPendingConfirmation(receiptRef);
    setCopying(true);
    try {
      await confirmClipboard(receiptRef);
      setPendingConfirmation(null);
      setNotice(warnCount ? `已复制到剪贴板（还有 ${warnCount} 条提醒没处理）。这不等于已发布。` : '已复制到剪贴板，已记录为已复制。这不等于已发布。');
    } catch (error) {
      setNotice(`复制已完成，记录结果未确认：${api.assetsErrorText(error)}`);
    } finally {
      setCopying(false);
    }
  }
  async function copy() {
    if (!canCopy || !access.current.permitted) return;
    const generation = access.current.generation;
    const stillCurrent = () => access.current.permitted && access.current.generation === generation;
    setCopying(true);
    setNotice('');
    let saved: Revision;
    try {
      saved = await saveCurrent();
    } catch {
      setNotice('保存没有完成，所以没有复制，当前输入仍保留。');
      setCopying(false);
      return;
    }
    if (!stillCurrent()) { setCopying(false); setNotice('稿件状态已变化，没有复制。'); return; }
    try {
      const requestId = identities.keyFor('copy', saved.id);
      const ready = await api.prepareCopy(workId, { requestId, expectedRevision: saved.id });
      identities.settle('copy');
      if (!stillCurrent()) { setNotice('稿件状态已变化，没有复制。'); return; }
      const written = await writeClipboard(ready.text);
      if (!written && !stillCurrent()) { setNotice('稿件状态已变化，没有复制。'); return; }
      if (!written) {
        setManual({ text: ready.text, receiptRef: ready.receiptRef });
        return;
      }
      await recordClipboard(ready.receiptRef, ready.warnCount);
    } catch (error) {
      const refused = blockedFindings(error);
      if (error instanceof ApiError && error.answered) identities.settle('copy');
      setNotice(refused ? '还有必须先改的问题，没有复制。' : api.assetsErrorText(error));
      if (refused) reload();
    } finally {
      setCopying(false);
    }
  }
  async function copyTitle() {
    if (!access.current.permitted) return;
    const generation = access.current.generation;
    const stillCurrent = () => access.current.permitted && access.current.generation === generation;
    setCopying(true);
    try {
      const saved = await saveCurrent();
      if (!stillCurrent()) { setNotice('稿件状态已变化，没有复制标题。'); return; }
      const latest = await readWork(workId);
      if (!stillCurrent()) { setNotice('稿件状态已变化，没有复制标题。'); return; }
      if (latest.experienceResetRequired || latest.revision.id !== saved.id) {
        setNotice('稿件已发生变化，请先重新读取并处理撤回的经历，再复制标题。');
        return;
      }
      if (latest.revision.document.title !== saved.document.title ||
          (latest.revision.document.title.includes('[来源当前不可使用]') && latest.sourceStatuses.some(source => source.state === 'restricted' || source.state === 'unavailable'))) {
        setNotice('标题中的来源当前不可使用，请先处理来源，再复制标题。');
        return;
      }
      setNotice((await writeClipboard(latest.revision.document.title.trim())) ? '标题已复制。' : '没能自动复制，请手动选中标题复制。');
    } catch {
      setNotice('保存或核验没有完成，所以没有复制标题。');
    } finally {
      setCopying(false);
    }
  }

  const mustItems = findings.filter(finding => finding.level === 'must');
  const warnItems = findings.filter(finding => finding.level === 'warn');
  const hintItems = findings.filter(finding => finding.level === 'hint');
  const checkItem = (finding: Finding, index: number, lvl: Level) => <div key={`${finding.rule}-${index}`} className={`chk-item ${lvl === 'must' ? 'bad' : lvl === 'hint' ? 'info' : ''}`} data-level={lvl}>
    <p>{finding.message}</p>
    <div className="row">
      {finding.location.kind !== 'slot' && finding.location.kind !== 'text' && !finding.fixes.some(f => f.action === 'editByHand') ? <ActionButton variant="quiet" disabled={!fixable} onClick={() => locate(finding.location)}>找到位置</ActionButton> : null}
      {finding.fixes.map(item => <ActionButton key={item.action + item.label} variant="quiet" disabled={!fixable} onClick={() => void fix(finding, item)}>{item.label}</ActionButton>)}
    </div>
  </div>;
  const checkFold = (key: string, label: string, dot: string, items: Finding[], lvl: Level) => items.length ? <details className="r-sec check-fold" key={key}>
    <summary><h3><span className={`dot ${dot}`} />{label} <span className="data check-count">{items.length}</span></h3>
      <svg className="check-chevron" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m6 3 5 5-5 5" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" /></svg></summary>
    <div className="check-items" role="region" aria-label={label}>{items.map((finding, index) => checkItem(finding, index, lvl))}</div>
  </details> : null;
  const copyPanel = <section aria-label="复制" className={`${styles.copy} ${copyContainer ? styles.footerCopy : ''}`}>
    {copyContainer && reportOk ? <>
      <button type="button" className="chk-sum" onClick={() => setPanelView('checks')}><span className={`dot ${counts.must ? 'bad' : 'ok'}`} />必改 <b>{counts.must}</b><span className={`dot ${counts.warn ? 'warn' : 'unk'}`} />提醒 <b>{counts.warn}</b></button>
      <span className="aux">{counts.must ? '必改清零后才能复制' : '复制时自动补空行、去重复话题'}{wasCopied ? ' · 已复制（还没有发布）' : ''}</span>
    </> : <p>{wasCopied ? '已复制（还没有发布）' : '草稿中'}</p>}
    {!copyContainer && !canCopy && copyWhy ? <p className={styles.hint}>{copyWhy}</p> : null}
    <div className={styles.actions}>
      <ActionButton variant="primary" busy={copying} disabled={!canCopy} title={!canCopy && copyWhy ? copyWhy : undefined} onClick={() => void copy()}>{copying ? '复制中…' : '复制到小红书'}</ActionButton>
      {!copyContainer && !titleContainer ? <ActionButton variant="outline" disabled={!document.title.trim() || !canCopy} onClick={() => void copyTitle()}>复制标题</ActionButton> : null}
    </div>
    {pendingConfirmation ? <p role="status">复制记录结果未确认。<ActionButton variant="outline" disabled={copying} onClick={() => void recordClipboard(pendingConfirmation)}>重新确认记录</ActionButton></p> : null}
    {notice ? <p role="status">{notice}</p> : null}
  </section>;
  return <aside className="right" aria-label="检查与复制">
    <nav className="r-tabs" aria-label="写稿侧栏">
      {([['checks','检查'],['materials','素材'],['titles','标题'],['preview','预览']] as const).map(([value,label]) => <button type="button" key={value} aria-current={panelView === value ? 'page' : undefined} onClick={() => setPanelView(value)}>{label}{value === 'checks' && reportOk && findings.length > 0 ? <span className={counts.must ? 'n bad' : 'n'} aria-label={`${findings.length} 条检查结果`}>{findings.length}</span> : null}</button>)}
    </nav>
    {onReviewMount && <div ref={onReviewMount} className="r-body review-rail" hidden={panelView !== 'review'} />}
    <div className="r-body" hidden={panelView !== 'checks'}>
    <section aria-label="检查结果" aria-live="polite">
      {report.isPending ? <p>正在检查…</p> : report.isError ? <p role="alert" className={styles.problem}>检查读取失败。{api.assetsErrorText(report.error)}<ActionButton variant="quiet" onClick={() => void report.refetch()}>重试</ActionButton></p> : <>
        {mustItems.length ? <div className="r-sec"><h3><span className="dot bad" />必须先改 <span className="data muted">{mustItems.length}</span></h3><div className="check-items" role="region" aria-label="必须先改">{mustItems.map((finding, index) => checkItem(finding, index, 'must'))}</div></div>
          : <p className="check-clear"><span className="dot ok" />{warnItems.length ? '没有阻断项，可以复制。' : '没有要改的了，可以复制。'}{!reportOk ? '（更新中）' : ''}</p>}
        {checkFold('warn', '提醒', 'warn', warnItems, 'warn')}
        {checkFold('hint', '发布时记得', 'info', hintItems, 'hint')}
        <div className="auto-note">复制到小红书时自动处理：段落之间补上空行（ㅤ），重复的话题只留一个。</div>
        {report.data?.notRun.map(item => <p key={item.rule} className={styles.hint}>未检查：{item.reason}。</p>)}
      </>}
    </section>
    <details ref={settings}><summary>账号与衔接设置 · {bridgeSummary}</summary><div ref={slotTop}>
      <label>所属账号
        <span ref={accountSelect}><SelectField label="所属账号" disabled={locked || accounts.isPending} value={document.accountRef ?? ''} options={[{ value: '', label: '还没选' }, ...(document.accountRef && !account && !accounts.isPending ? [{ value: document.accountRef, label: '当前账号（不在可写稿的小红书账号里）' }] : []), ...(accounts.data ?? []).map(item => ({ value: item.accountRef, label: item.accountName }))]} onChange={value => edit({ ...document, accountRef: value || null })} /></span>
      </label>
      {accounts.isError ? <p role="alert" className={styles.problem}>账号读取失败，可以<ActionButton variant="quiet" onClick={() => void accounts.refetch()}>重试</ActionButton></p> : null}
      {account ? <p className={styles.hint}>{account.identity ? '' : '这个号的身份还没有填写。'}<ActionButton variant="quiet" disabled={locked} onClick={() => setIdentityOpen(true)}>编辑账号身份</ActionButton></p> : null}
    </div>
    <BridgeSlot state={report.data ? state : null} document={document} usable={usable.data?.items ?? null} disabled={!fixable} textRef={bridgeText}
      onChange={next => { skipChosen.current = next.bridge?.skip === true; edit(next); }}
      onSkipChange={setBridgeConfirm} onSaveBack={sentence => void saveBack(sentence)} />
    {state === 'ready' && usable.isPending ? <p>正在读取可用衔接句…</p> : null}
    {state === 'ready' && usable.isError ? <p role="alert" className={styles.problem}>衔接句读取失败。<ActionButton variant="quiet" onClick={() => void usable.refetch()}>重试</ActionButton></p> : null}
    </details>
    </div>
    <section className="r-body" hidden={panelView !== 'materials'} aria-label="稿件素材">
      <MaterialsTab document={document} domainRef={domainRef} account={account} bridgeState={state} bridgeItems={usable.data?.items ?? null} bridgeFailed={usable.isError}
        enabled={permitted && panelView === 'materials'} locked={locked || composing} onUseBridge={chooseBridge} onInsertExperience={insertFromLibrary}
        onPlaceCard={onPlaceCard} onGoDesk={onGoDesk} onOpenAssets={onOpenAssets} onOpenSource={onOpenSource} />
    </section>
    <section className="r-body" hidden={panelView !== 'titles'} aria-label="稿件标题">
      <TitlesTab document={document} coverTitle={document.pages.find(page => page.kind === 'cover')?.title ?? ''} onGoCover={onGoCover} tools={titleTools}
        onCopyTitle={copyContainer ? () => void copyTitle() : undefined} copyDisabled={!document.title.trim() || !canCopy}
        domainRef={domainRef} enabled={permitted && panelView === 'titles'} usingLocked={locked || composing} onUseOurTitle={adoptOwnTitle} />
    </section>
    <section className="r-body" hidden={panelView !== 'preview'} aria-label="稿件预览">
      <PreviewTab document={document} workId={workId} tagsDraft={tagsDraft} savedRevisionId={revision.id} unsaved={saveState !== 'saved'} enabled={permitted && panelView === 'preview'} />
    </section>
    {copyContainer ? createPortal(copyPanel, copyContainer) : copyPanel}
    {titleContainer ? createPortal(<ActionButton variant="outline" className={styles.titleCopy} disabled={!document.title.trim() || !canCopy} onClick={() => void copyTitle()}>复制标题</ActionButton>, titleContainer) : null}
    {bridgeConfirm !== null ? <OpsConfirmDialog title={bridgeConfirm ? '这篇不植入？' : '恢复本篇衔接？'}
      confirmLabel={bridgeConfirm ? '确认不植入' : '确认恢复'} onCancel={() => setBridgeConfirm(null)} onConfirm={() => {
        setBridgeConfirm(null);
        if (!fixable) return;
        skipChosen.current = bridgeConfirm;
        edit(withBridge(document, { skip: bridgeConfirm }));
      }}>
      {bridgeConfirm ? '确认后会自动保存这篇稿件的衔接设置。本篇不会放入衔接句，可在「账号与衔接设置」里恢复。' : '确认后会自动保存这篇稿件的衔接设置，并重新核对当前账号是否可以使用衔接句。'}
    </OpsConfirmDialog> : null}
    {identityOpen && document.accountRef && account ? <ModalDialog labelledBy={`${uid}-identity`} className={styles.dialog} onClose={() => setIdentityOpen(false)}>
      <IdentityForm accountRef={account.accountRef} accountName={account.accountName} identity={account.identity}
        onSaved={() => { setIdentityOpen(false); reload(); }} onStale={reload} onCancel={() => setIdentityOpen(false)} />
    </ModalDialog> : null}
    {bioConfirm && account ? <ModalDialog labelledBy={`${uid}-bio`} className={styles.dialog} onClose={() => setBioConfirm(false)}>
      <h3 id={`${uid}-bio`}>确认简介已写明</h3>
      <p>你已经在“{account.accountName}”的小红书简介里写明了和机构的关系吗？确认后，这个号才会出现衔接句。</p>
      <div className={styles.actions}>
        <ActionButton variant="primary" busy={busy} onClick={() => void confirmBio()}>确认已写明</ActionButton>
        <ActionButton variant="outline" disabled={busy} onClick={() => setBioConfirm(false)}>取消</ActionButton>
      </div>
    </ModalDialog> : null}
    {manual && sensitiveVisible ? <ModalDialog labelledBy={`${uid}-manual`} className={styles.dialog} onClose={() => setManual(null)}>
      <h3 id={`${uid}-manual`}>请手动复制</h3>
      <p>浏览器没有允许自动复制。请选中下面的文字复制，再点“我已复制”。</p>
      <textarea readOnly aria-label="待复制的文字" rows={10} value={manual.text} data-initial-focus onFocus={event => event.currentTarget.select()} />
      <div className={styles.actions}>
        <ActionButton variant="primary" onClick={() => {
          const receiptRef = manual.receiptRef;
          setManual(null);
          void recordClipboard(receiptRef);
        }}>我已复制</ActionButton>
        <ActionButton variant="outline" onClick={() => setManual(null)}>放弃</ActionButton>
      </div>
    </ModalDialog> : null}
  </aside>;
}
