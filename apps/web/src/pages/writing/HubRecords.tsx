import { useState } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { formatCountBoundary, humanMoment } from '../../shared/formatting';
import { getPlan, writingUrl, type Receipt, type Plan } from './api';
import { key, readLocal } from './editions/editions';
import { artwork, copyText, readDeck } from './editions/graphics';
import { Preview } from './editions/Preview';
import { deliver } from './editions/download';
import { useHandoffs, workHref } from './handoffHistory';
import { useHubNavigation, type Scope } from './hubData';
import { HubDialog } from './HubShared';
import { StudioIcon } from './StudioIcon';
import s from './WritingHub.module.css';

export function HubRecords({ scope }: { scope: Scope }) {
  const { receipts, unavailable, pending } = useHandoffs(scope.memberRef,scope.domain);
  const go = useHubNavigation(scope.domain);
  return <>
    <div className={s.head}><h1>交付记录 {!pending && !unavailable && <sup>{formatCountBoundary(receipts.length).exact}</sup>}</h1>
      <button className={s.btn} onClick={() => go('home')}>返回我的创作</button></div>
    <p className={s.hint}>文字副本已交接到运营稿件。图页按此浏览器保存的设置生成，原稿改版后请打开运营副本核对交付内容。</p>
    {unavailable && <p className={s.hint}>远端记录暂时不可用，仅显示本机回执。</p>}
    {pending && <p role="status">正在核对交付记录…</p>}
    {!pending && !unavailable && !receipts.length &&
      <div className={s.empty}>还没有交付记录。写完稿件后，在顶部切换到「预览」即可交付。<br /><br />
        <button className={s.btn} onClick={() => go('pool')}>选择一个题目</button></div>}
    {receipts.map(receipt => <RecordRow key={receipt.work} receipt={receipt} scope={scope} />)}
  </>;
}

function RecordRow({ scope, receipt }: { scope: Scope; receipt: Receipt }) {
  const { domain, memberRef } = scope;
  const [open, setOpen] = useState(false);
  const plan = useQuery({
    queryKey: ['writing',memberRef,'hub-preview',domain,receipt.plan,receipt.revision],
    queryFn: ({signal}) => getPlan(receipt.plan,signal), gcTime: 0, retry: false,
  });
  const current = plan.data?.domain_ref === domain && plan.data.revision === receipt.revision ? plan.data : null;
  const first = current && artwork(current, readDeck(current))[0];
  const target = workHref(domain,receipt.work);
  const version = '原稿第 ' + formatCountBoundary(receipt.revision).exact + ' 版';
  return <div className={s.record}>
    {first && <Preview art={first} />}
    <div><small className={s.badge + ' ' + s.green}>已交付</small>
      <h3>{current?.title || (plan.isPending ? '正在读取…' : '运营稿件副本')}</h3>
      <small>{version}{current && <> · {formatCountBoundary(1 + readDeck(current).pages.length).exact} 张图 · 原稿保存于 {humanMoment(current.updated_at)}</>}</small>
      {!current && !plan.isPending && <p className={s.hint}>{plan.isError ? '原稿暂不可用' : '原稿已改版'}，请查看交付副本。</p>}
    </div>
    <div className={s.row}>
      {current ? <><button className={s.btn + ' ' + s.sm} onClick={() => setOpen(true)}>查看交付</button><Download current={current} /></> :
        <Link className={s.btn + ' ' + s.sm} to={target}>查看交付</Link>}
    </div>
    {open && current && <HubReceipt current={current} receipt={receipt} close={() => setOpen(false)} />}
  </div>;
}

function Download({ current, accountName }: { current: Plan; accountName?: string | null }) {
  const [message, setMessage] = useState('');
  const download = useMutation({
    mutationFn: () => {
      const deck = readDeck(current);
      return deliver(artwork(current,deck,accountName || undefined),current.title,copyText(current,deck.tags),readLocal(key(current,'memo'),''));
    },
    onError: e => setMessage(e.message),
    onSuccess: () => setMessage('已生成图文包'),
  });
  return <>
    <button className={s.primary + ' ' + s.sm} onClick={() => download.mutate()} disabled={download.isPending}>
      <StudioIcon name="download" />{download.isPending ? '正在生成…' : '下载交付包'}
    </button>
    {message && <small role="status">{message}</small>}
  </>;
}

export function HubReceipt({ current, receipt, close, accountName, done, titleOnly, notice }: {
  current: Plan; receipt: Receipt; close: () => void; accountName?: string | null; done?: boolean; titleOnly?: boolean; notice?: string;
}) {
  const domain = current.domain_ref;
  const go = useHubNavigation(domain);
  const [message, setMessage] = useState('');
  const deck = readDeck(current);
  const images = artwork(current,deck,accountName || undefined);
  const text = copyText(current,deck.tags);
  const memo = readLocal<string>(key(current,'memo'),'');
  const version = '原稿第 ' + formatCountBoundary(receipt.revision).exact + ' 版';
  const target = workHref(domain,receipt.work);
  const copy = async () => {
    try { await navigator.clipboard.writeText(text); setMessage('文案已复制'); }
    catch { setMessage('无法写入剪贴板，请选中文案手动复制。'); }
  };
  return <HubDialog title={done ? '交付完成' : '交付版本'} wide close={close}>
      <small className={s.badge + ' ' + s.green}>已交付 · {version}</small><h2>{current.title}</h2>
      <p>{accountName && accountName + ' · '}{formatCountBoundary(images.length).exact} 张图 · {titleOnly ? '仅标题已交接' : '文字副本已交接'}，图页请单独下载。</p>
      {notice && <p role="status">{notice}</p>}
      <div className={s.miniPics}>{images.map((art,i) => art ? <Preview art={art} key={i} /> : <span key={i}>此页需重新拆图</span>)}</div>
      <div className={s.end}><button className={s.btn} onClick={() => void copy()}><StudioIcon name="copy" />复制文案</button><Download current={current} accountName={accountName} /></div>
      {message && <p role="status">{message}</p>}<p className={s.pre}>{text}</p>
      {memo && <><h3>置顶评论备忘</h3><p>{memo}</p></>}
      <div className={s.between}>
        {done ? <button className={s.text} onClick={close}>回到原稿</button> :
          <Link to={writingUrl(domain,current.plan_ref)} className={s.text}>回到原稿</Link>}
        <Link to={target} className={s.btn + ' ' + s.sm}>运营副本与登记发布</Link>
        <button className={s.text} onClick={() => go('pool')}>再写一篇 <StudioIcon name="arrow" /></button>
      </div>
    </HubDialog>;
}
