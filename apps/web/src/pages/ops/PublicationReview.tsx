import { ActionButton } from '../../shared/ActionButton';
import { humanMoment } from '../../shared/formatting';
import { WorkActions } from '../insights/WorkActions';
import type { Publication } from './api';
import type { Review } from './usePublicationReviews';

export function PublicationReview({ review, member, item, edit }: {
  review?: Review; member: string; item: Publication; edit: () => void;
}) {
  if (!review) return null;
  const { previous, summary, domain, failed, fetching, retry } = review;
  return <section aria-label="发布复盘">
    {item.account && <ActionButton size="compact" onClick={edit}>补填数据</ActionButton>}
    {summary?.evaluation ? <WorkActions key={item.ref} summary={summary} domain={domain} member={member} title={item.title || '发布记录 ' + item.ref.slice(-6)}/>
      : <>
        <span role="status">{previous ? '更新中 · 上次判定 ' + humanMoment(previous) : failed ? '判定暂不可读' : fetching ? '正在读取判定…' : '待判定'}</span>
        <ActionButton size="compact" onClick={retry}>刷新判定</ActionButton>
      </>}
  </section>;
}
