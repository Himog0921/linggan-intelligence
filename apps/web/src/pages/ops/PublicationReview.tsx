import { ActionButton } from '../../shared/ActionButton';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { humanMoment } from '../../shared/formatting';
import { WorkActions } from '../insights/WorkActions';
import { WorkMark } from '../insights/WorkSemantics';
import { c } from './styles';
import type { Publication } from './api';
import type { Review } from './usePublicationReviews';

export function PublicationReview({ review, member, item, showBasis }: {
  review?: Review; member: string; item: Publication; showBasis: boolean;
}) {
  if (!review) return null;
  const { previous, summary, domain, failed, fetching, retry } = review;
  return <section className={c('ops-review')} aria-label="发布复盘">
    {summary?.evaluation ? <details className={c('ops-review-disclosure')} open={showBasis}>
      <summary>
        <span className={c('ops-review-marks')}>
          <WorkMark summary={summary}/><WorkMark summary={summary} dimension="cover"/><WorkMark summary={summary} dimension="diagnosis"/>
        </span>
        <span className={c('ops-review-trigger')}><IntelligenceIcon name="next" size={14}/>判定与取材</span>
      </summary>
      <WorkActions key={item.ref} summary={summary} domain={domain} member={member}
        title={item.title || '发布记录 ' + item.ref.slice(-6)} showBasisMarks={false}/>
    </details>
      : <div className={c('ops-review-marks')}>
        <span role="status">{previous ? '更新中 · 上次判定 ' + humanMoment(previous) : failed ? '判定暂不可读' : fetching ? '正在读取判定…' : '待判定'}</span>
        <ActionButton size="compact" onClick={retry}>刷新判定</ActionButton>
      </div>}
  </section>;
}
