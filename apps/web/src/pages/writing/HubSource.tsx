import type { ReactNode } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { bookmark } from '../insights/api';
import { bookmarkMaterial, readMaterial } from '../insights/materialsApi';
import type { Picked } from './api';
import { StudioIcon } from './StudioIcon';
import { quantity } from '../insights/model';
import { useProfile, type Scope } from './hubData';
import { HubDialog, Thumb } from './HubShared';
import s from './WritingHub.module.css';

export function HubSource({ scope, profile, text, context, close, children, item, reader }: {
  item?: Picked; reader?: boolean; scope: Scope; profile: string | null; text: string; context?: string | null; children?: ReactNode; close: () => void;
}) {
  const query = useProfile(scope, profile);
  const note = query.data;
  const quote = item?.source.kind === 'reader_quote' ? item.source : undefined;
  const client = useQueryClient();
  const original = useQuery({
    queryKey:['writing', scope.memberRef, 'hub-material', scope.domain, quote?.material_ref, quote?.revision_ref],
    enabled:!!quote, retry:false, gcTime:0,
    queryFn:({signal}) => readMaterial({ domain:scope.domain, ref:quote!.material_ref, revision:quote!.revision_ref },signal),
  });
  const save = useMutation({
    mutationFn:() => original.data ? bookmarkMaterial(original.data) : bookmark(note!.ref,!note!.bookmarked),
    onSuccess:() => quote ? original.refetch().then(() => undefined) : query.refetch().then(() => undefined),
    onSettled:() => client.invalidateQueries({queryKey:['writing',scope.memberRef,quote ? 'hub-reader' : 'hub-work',scope.domain]}),
  });
  const saved = quote ? original.data?.bookmarked : note?.bookmarked;
  return <HubDialog title="素材出处" close={close} wide>
    {note ? <div className={s.source}>
      <div><Thumb src={note.cover || note.images[0]} />
        {note.images.length > 1 && <div className={s.more}>{note.images.slice(1,5).map((url,i) => <Thumb key={i} src={url} />)}</div>}
      </div>
      <div><small className={s.badge}>{note.publishedDay || '发布时间待核对'}</small>
        <h2>{note.title || '标题待补'}</h2>
        <div className={s.stats}>赞 {quantity(note.likes)}&emsp;藏 {quantity(note.saves)}&emsp;评 {quantity(note.comments)}</div>
        <p>{note.body || '暂未收录正文'}</p>
      </div></div> : <p className={s.hint}>{!profile ? '未关联原作' : query.isPending ? '正在读取原作…' : '暂时无法读取原作。'}</p>}
    {text && text !== note?.title && <>
      <h3>{reader || quote ? '读者原话' : '表达参考'}&emsp;<small>{item?.label}</small></h3>
      <blockquote>{text}</blockquote>
    </>}
    {context && context !== text && <p>{context}</p>}
    {note && <p className={s.hint}>来源于项目内的历史快照，互动数为收录时数据。</p>}
    {save.isError && <p role="alert">收藏未更新，请重试。</p>}
    <div className={s.end}>
      {item && saved != null && <button className={s.btn} disabled={save.isPending} onClick={() => save.mutate()}>
        <StudioIcon name="book" />{saved ? '取消收藏' : quote ? '收藏素材' : '收藏原作'}
      </button>}
      {children}
      {!item && <button className={s.primary} onClick={close}>返回</button>}
    </div>
  </HubDialog>;
}
