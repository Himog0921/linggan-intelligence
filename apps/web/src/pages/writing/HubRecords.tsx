import { useState } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { Link, useLocation, useNavigate } from 'react-router';
import { formatCountBoundary, humanMoment } from '../../shared/formatting';
import { getPlan, writingUrl, type Receipt, type Plan } from './api';
import { loadDelivery, type Delivered } from './editions/delivered';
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
    <p className={s.hint}>图文快照保存在交付时的浏览器。换设备后，可打开运营稿件核对已交接的内容。</p>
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
  const {state,pathname,search} = useLocation();
  const navigate = useNavigate();
  const done = state?.completedWork === receipt.work;
  const [open,setOpen] = useState(false);
  function close() {
    setOpen(false);
    if (done) void navigate(pathname+search,{replace:true,state:{...state,completedWork:null,deliveryNotice:null}});
  }
  const plan = useQuery({
    queryKey: ['writing',memberRef,'hub-preview',domain,receipt.plan,receipt.revision],
    queryFn: ({signal}) => getPlan(receipt.plan,signal), gcTime: 0, retry: false,
  });
  const original = plan.data?.domain_ref === domain ? plan.data : null;
  const edition = original && loadDelivery(memberRef,domain,receipt);
  const current = original?.revision === receipt.revision ? original : null;
  const first = edition?.images[0];
  const target = workHref(domain,receipt.work);
  const version = '原稿第 ' + formatCountBoundary(receipt.revision).exact + ' 版';
  return <div className={s.record}>
    {first && <Preview art={first} />}
    <div><small className={s.badge + ' ' + s.green}>已交付</small>
      <h3>{edition?.title || current?.title || (plan.isPending ? '正在读取…' : '运营稿件副本')}</h3>
      <small>{edition ? [edition.account, formatCountBoundary(edition.images.length).exact+' 张图',humanMoment(edition.at)].filter(Boolean).join(' · ') : version}</small>
      {!current && !edition && !plan.isPending && <p className={s.hint}>{plan.isError ? '原稿暂不可用' : '原稿已改版'}，请查看交付副本。</p>}
    </div>
    <div className={s.row}>
      {edition ? <><button className={s.btn + ' ' + s.sm} onClick={() => setOpen(true)}>查看交付</button><Download edition={edition} /></> :
        <Link className={s.btn + ' ' + s.sm} to={target}>查看交付</Link>}
    </div>
    {(open || done) && original && edition && <HubReceipt current={original} receipt={receipt} close={close}
      edition={edition} done={done} notice={done ? state.deliveryNotice : undefined} />}
  </div>;
}

function Download({edition}: {edition:Delivered}) {
  const [message, setMessage] = useState('');
  const download = useMutation({
    mutationFn: () => deliver(edition.images,edition.title,copyFor(edition),edition.memo),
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

const copyFor = ({title,body,tags}:Delivered)=>[title,body,tags].filter(Boolean).join('\n\n');

export function HubReceipt({ current, receipt, close, edition, done, notice }: {
  current: Plan; receipt: Receipt; close: () => void; edition:Delivered; done?: boolean; notice?: string;
}) {
  const domain = current.domain_ref;
  const go = useHubNavigation(domain);
  const [message, setMessage] = useState('');
  const { images, memo } = edition;
  const text = copyFor(edition);
  const target = workHref(domain,receipt.work);
  const copy = async () => {
    try { await navigator.clipboard.writeText(text); setMessage('文案已复制'); }
    catch { setMessage('无法写入剪贴板，请选中文案手动复制。'); }
  };
  return <HubDialog title={done ? '交付完成' : '交付版本'} wide close={close}>
      <small className={s.badge + ' ' + s.green}>已生成交付快照</small><h2>{edition.title}</h2>
      <p>{[edition.account,humanMoment(edition.at),formatCountBoundary(images.length).exact+' 张图'].filter(Boolean).join(' · ')}</p>
      {notice && <p role="status">{notice}</p>}
      <div className={s.miniPics}>{images.map((art,i) => art ? <Preview art={art} key={i} /> : <span key={i}>此页需重新拆图</span>)}</div>
      <div className={s.end}><button className={s.btn} onClick={() => void copy()}><StudioIcon name="copy" />复制文案</button><Download edition={edition} /></div>
      {message && <p role="status">{message}</p>}<p className={s.pre}>{edition.body}</p>{edition.tags && <p>{edition.tags}</p>}
      {memo && <><h3>置顶评论备忘</h3><p>{memo}</p></>}
      <div className={s.between}>
        <Link to={writingUrl(domain,current.plan_ref)} className={s.text}>回到原稿</Link>
        <Link to={target} className={s.btn + ' ' + s.sm}>运营副本与登记发布</Link>
        <button className={s.text} onClick={() => go('pool')}>再写一篇 <StudioIcon name="arrow" /></button>
      </div>
    </HubDialog>;
}
