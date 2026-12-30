import { ActionButton } from '../../shared/ActionButton';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { label } from './model';
import { Frame, Moment } from './Notes';
import { researchImageUrl } from './researchApi';
import type { TopicEvidence } from './topicsApi';
import s from './TopicBrowser.module.css';

const roles = { support: '支持', counter: '反例', limit: '限制', context: '语境', expression: '表达参考' };
const relations = {
  root: '独立评论', direct: '已核对直接回复', thread_only: '同一讨论串，回复关系待核',
  waiting: '上文待补，回复关系待核', unknown: '回复关系待核',
};
export function EvidenceCard({ evidence, openSource }: { evidence: TopicEvidence; openSource?: (ref: string) => void }) {
  const { context, image, profile, quote, text, sourceVersion, observedAt, occurredAt } = evidence;
  return <div className={s.evidence}>
    <span className={s.badge}>{roles[evidence.role]}</span>
    {text ? <blockquote>{text.before}<mark>{text.quote}</mark>{text.after}</blockquote>
      : quote && <blockquote>{quote}</blockquote>}
    {image && profile && <div className={s.image}>
      <Frame url={researchImageUrl(profile, image.ref)} alt={image.position == null ? '来源原图' : '来源原图第 ' + image.position + ' 张'}
        failure="来源原图暂不可用"/>
    </div>}
    {context && <p className={s.muted}>{label(relations, context.state, '回复关系待核')}
      {context.speaker === 'different' && ' · 不同说话人'}
      {context.speaker === 'same' && ' · 同一说话人'}
      {context.event === 'distinct' && ' · 分属不同事件'}
      {context.event === 'same' && ' · 同一事件'}
    </p>}
    {context?.state === 'direct' && context.parentQuote && <>
      <p className={s.muted}>回应的原话</p>
      <blockquote>{context.parentQuote}</blockquote>
    </>}
    {(sourceVersion || observedAt || occurredAt) && <details className={s.muted}>
      <summary>核对出处</summary>
      <p>
        {sourceVersion && <>来源版本 <span className={s.version}>{sourceVersion}</span></>}
        {observedAt && <> 记录 <Moment at={observedAt}/></>}
        {occurredAt && <> 发生 <Moment at={occurredAt}/></>}
      </p>
    </details>}
    {profile && openSource && <ActionButton size="compact" variant="quiet" onClick={() => openSource(profile)}>
      查看来源原作 <IntelligenceIcon name="next" size={16}/>
    </ActionButton>}
  </div>;
}
