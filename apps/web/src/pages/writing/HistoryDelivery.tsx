import { useEffect, useLayoutEffect, useRef, useState, type ComponentProps } from 'react';
import { hashKey, useQuery, useQueryClient } from '@tanstack/react-query';
import { Link } from 'react-router';
import { ApiError } from '../../shared/api';
import { formatCountBoundary } from '../../shared/formatting';
import { RequestIdentities } from '../../shared/requestIdentity';
import { creationPublicationHref } from '../ops/api';
import { OpsConfirmDialog } from '../ops/ui';
import { CreationPublicationButton } from '../workbench/CreationPublicationButton';
import type { Draft } from '../workbench/memberWorkbenchApi';
import type { Revision, WorkDocument } from '../workbench/workbenchModel';
import { PublicationLinker, type PublicationPending } from '../workbench/assets/PublicationLinker';
import * as api from '../workbench/assets/assetsApi';
import { blockedFindings, type CopyReady } from '../workbench/assets/assetsModel';
import { StudioIcon as Icon } from './StudioIcon';
import { WritingDialog } from './WritingDialogs';
import { count } from './editions/graphics';
import s from './editions/Editions.module.css';

type Admin = {
  document: WorkDocument; saveCurrent: () => Promise<Revision>;
  accessible?: boolean; onPending?: (pending: boolean) => void; onSkipBridge?: () => void;
};
type Props = Omit<ComponentProps<typeof CreationPublicationButton>, 'domainRef'> & {
  domain: string; title: string; body: string; tags: string[]; accountName?: string;
  canPublish: boolean; publications?: Draft['publications']; admin?: Admin;
};

export function HistoryDelivery({ workId, domain, title, body, tags, accountName, canPublish, admin,
  publications, disabled, onRegistered, existingVersion, saveCurrent }: Props) {
  const [pending, setPending] = useState<PublicationPending | null>(null);
  const [copying, setCopying] = useState(false);
  const locked = !!disabled || copying || admin?.accessible === false;
  const client = useQueryClient();
  const links = useQuery({
    queryKey: ['creation-assets','publication-links',workId], gcTime: 0, retry: false,
    queryFn: ({signal}) => api.publicationLinks(workId,signal), enabled: !!admin && admin.accessible !== false,
  });
  const records = admin ? links.data : publications;
  const length = count(title);
  return <section className={s.studio} aria-label="稿件交付与登记">
    <h3>交付检查</h3>
    <div className={s.check} data-ok={length > 0 && length <= 20}>
      <Icon name={length > 0 && length <= 20 ? 'check' : 'write'} />
      {length ? '笔记标题' : '请补充标题'} <small>{formatCountBoundary(length).exact} / 20 字</small>
    </div>
    <div className={s.check} data-ok={!!body.trim()}>
      <Icon name={body.trim() ? 'check' : 'write'} />
      {body.trim() ? '正文与话题' : '请补充正文'}
      <small>{formatCountBoundary(count(body)).exact} 字 · {formatCountBoundary(tags.length).exact} 个话题</small>
    </div>
    <div className={s.packet}><Icon name="book" />发布账号 <small>{accountName || '待选账号'}</small></div>
    {admin && admin.accessible !== false && <AdminCopy workId={workId} domain={domain} admin={admin}
      disabled={!!disabled || !!pending} copying={copying} setCopying={setCopying} />}
    <div className={s.sectiontitle}><h3>发布记录</h3></div>
    {records?.map(link => link.available ?
      <Link className={s.packet} key={link.linkRef} to={creationPublicationHref(domain, link.publicationRef)}>
        <Icon name="link" />{link.title || '查看已关联发布记录'} <small>{link.publishedOn || '日期未填'}</small>
      </Link> : <p className={s.hint} key={link.linkRef}>已关联的发布记录当前不可用。</p>)}
    {admin && links.isError && <button className={s.text} onClick={() => void links.refetch()}>重新读取发布记录</button>}
    {canPublish || admin ? <>
      {!canPublish && <p className={s.hint}>请选择有登记权限的发布账号。</p>}
      <p className={s.hint}>在平台发布后，登记链接与日期。{existingVersion ? '沿用已保存的稿件版本。' : '登记前会先保存当前版本。'}</p>
      <div className={s.end}>
        {canPublish && <CreationPublicationButton workId={workId} domainRef={domain} existingVersion={existingVersion}
          saveCurrent={saveCurrent} disabled={locked || !!pending || !title.trim() || !accountName}
          onRegistered={() => {
            if (admin) void client.invalidateQueries({queryKey:['creation-assets','publication-links',workId]});
            onRegistered?.();
          }} />}
        {admin && <PublicationLinker workId={workId} domainRef={domain} saveCurrent={admin.saveCurrent}
          pending={pending} onPending={value => { setPending(value); admin.onPending?.(!!value); }} disabled={locked} />}
      </div>
    </> : !records?.length && <p className={s.hint}>仅可为本人稿件和有权限的账号登记发布。</p>}
  </section>;
}

// Only the administrator API issues checked copy receipts. Never reconstruct a
// clipboard payload from visible paragraphs or mark a manual copy on dismissal.
function AdminCopy({ workId, domain, admin, disabled, copying, setCopying }: {
  workId: string; domain: string; admin: Admin; disabled: boolean; copying: boolean; setCopying: (value: boolean) => void;
}) {
  const client = useQueryClient();
  const [requests] = useState(() => new RequestIdentities());
  const [manual, setManual] = useState<CopyReady>();
  const [confirm, setConfirm] = useState<string>();
  const [message, setMessage] = useState('');
  const [skip, setSkip] = useState(false);
  const fingerprint = hashKey([api.checkDocument(admin.document)]);
  const [settled, setSettled] = useState(fingerprint);
  useEffect(() => {
    if (settled === fingerprint) return;
    const timer = setTimeout(() => setSettled(fingerprint), 450);
    return () => clearTimeout(timer);
  }, [fingerprint, settled]);
  const current = useRef(0);
  useLayoutEffect(() => () => { current.current++; }, [workId, fingerprint]);
  const checks = useQuery({
    queryKey: ['creation-assets','checks',workId,fingerprint], enabled: settled === fingerprint,
    queryFn: ({signal}) => api.checkDraft(admin.document, signal, workId), retry: false, gcTime: 0,
  });
  const report = settled === fingerprint && checks.isSuccess && !checks.isFetching ? checks.data : null;
  const must = report?.findings.some(item => item.level === 'must');
  const allowed = !!report && !must && !disabled && !copying && !confirm;

  async function record(receiptRef: string) {
    setConfirm(receiptRef);
    setCopying(true);
    try {
      await api.confirmCopy(workId, receiptRef, { requestId: requests.keyFor('confirm', receiptRef) });
      requests.settle('confirm');
      setConfirm(undefined);
      setMessage('已复制到剪贴板。发布后请登记链接。');
      void client.invalidateQueries({queryKey:['creation-assets','copy-status',workId]});
      void client.invalidateQueries({queryKey:['creation-works',domain]});
    } catch {
      setMessage('文案已复制，复制记录尚未确认。');
    } finally { setCopying(false); }
  }

  async function copy(titleOnly: boolean) {
    if (!allowed) return;
    const before = current.current;
    setMessage('');
    setCopying(true);
    try {
      const saved = await admin.saveCurrent();
      if (before !== current.current) return;
      if (titleOnly) {
        const preview = await api.copyPreview(workId);
        if (before !== current.current) return;
        if (preview.workId !== workId || preview.revisionId !== saved.id || preview.title.trim() !== saved.document.title.trim()) {
          setMessage('标题或来源已变化，请重新核对。');
          return;
        }
        try { await navigator.clipboard.writeText(preview.title.trim()); setMessage('已复制标题。'); }
        catch { setMessage('无法自动复制，请手动选中标题复制。'); }
        return;
      }
      const ready = await api.prepareCopy(workId, { expectedRevision: saved.id, requestId: requests.keyFor('copy', saved.id) });
      requests.settle('copy');
      if (before !== current.current || ready.workId !== workId || ready.revisionId !== saved.id) {
        setMessage('稿件版本已经变化，请核对后重新复制。');
        return;
      }
      try { await navigator.clipboard.writeText(ready.text); }
      catch {
        if (before === current.current) setManual(ready);
        return;
      }
      await record(ready.receiptRef);
    } catch (error) {
      if (!titleOnly && error instanceof ApiError && error.answered) requests.settle('copy');
      if (blockedFindings(error)) {
        setMessage('检查未通过，请先处理必改项。');
        void checks.refetch();
      } else setMessage('未复制。' + api.assetsErrorText(error));
    } finally { setCopying(false); }
  }

  return <>
    {checks.isError ? <button className={s.text} onClick={() => void checks.refetch()}>检查失败，点击重试</button> :
      !report ? <p className={s.hint} role="status">正在核对当前稿件…</p> : <>
        {report.findings.map((item,i) => <div key={i} className={s.check} data-ok={item.level === 'must' ? false : undefined}>
          <Icon name={item.level === 'must' ? 'x' : 'note'} />
          <span>{item.level === 'must' ? '必改' : item.level === 'warn' ? '提醒' : '提示'} · {item.message}</span>
        </div>)}
        {report.notRun.map(item => <p key={item.rule} className={s.hint}>未检查 · {item.reason}</p>)}
        {admin.onSkipBridge && report.findings.some(item => item.fixes.some(fix => fix.action === 'skipBridge')) &&
          <button className={s.text} disabled={disabled || copying} onClick={() => setSkip(true)}>这篇不植入</button>}
      </>}
    <div className={s.end}>
      <button className={s.btn} disabled={!allowed || !admin.document.title.trim()} onClick={() => void copy(true)}>复制标题</button>
      <button className={s.primary} disabled={!allowed} onClick={() => void copy(false)}>
        <Icon name="copy" />复制到小红书
      </button>
    </div>
    {message && <p role="status" className={s.hint}>{message}</p>}
    {confirm && !copying && <button className={s.text} onClick={() => void record(confirm)}>重试确认复制记录</button>}
    {skip && <OpsConfirmDialog title="这篇不植入？" confirmLabel="确认不植入" onCancel={() => setSkip(false)}
      onConfirm={() => { setSkip(false); if (!disabled && !copying) admin.onSkipBridge?.(); }}>
      这篇稿件将跳过衔接句，保存后重新检查。
    </OpsConfirmDialog>}
    {manual && <WritingDialog title="请手动复制" variant="v13" onClose={() => setManual(undefined)}>
      <p className={s.hint}>浏览器未允许自动复制。请选中文字复制，再点「我已复制」。</p>
      <textarea className={s.control} aria-label="待复制的文字" rows={10} readOnly value={manual.text} onFocus={e => e.currentTarget.select()} />
      <div className={s.end}>
        <button className={s.btn} onClick={() => setManual(undefined)}>取消</button>
        <button className={s.primary} onClick={() => { setManual(undefined); void record(manual.receiptRef); }}>我已复制</button>
      </div>
    </WritingDialog>}
  </>;
}
