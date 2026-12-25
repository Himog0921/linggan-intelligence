import { label, researchBlockTitles as blockTitles } from './model';
import { Moment } from './Notes';
import type { ResearchProgress as Progress } from './researchApi';
import s from './Research.module.css';

const executionLabels = {
  idle: '待核对已有研究', waiting: '等待研究条件', queued: '已排队', running: '正在研究',
  failed: '这次研究未完成', settled: '本次处理已结束', unknown: '暂时无法核对执行进度，可刷新查看',
};
const reasonLabels = {
  missing_image: '封面或原图待补', missing_material: '研究所需材料待补', insufficient_evidence: '还缺充分依据',
  readers_pending: '读者发言尚未研究', dispatch_closed: '尚未开放新研究',
  dispatch_unresolved: '是否已送出待核', awaiting_validation: '结果待核验', execution_stopped: '本次执行已停止',
  materials_updated: '原件已有变化，等待核对新版本', dependency_unverified: '原依据已变化，相关判断待复核', source_unavailable: '当前研究范围已变化',
};

export function ResearchProgress({ progress, expressionOnly }: { progress: Progress; expressionOnly: boolean }) {
  const { myRequest, components, remaining } = progress;
  const allowed = (slot: keyof typeof blockTitles) => !expressionOnly || slot === 'expression';
  const visibleComponents = components?.filter(item => allowed(item.slot));
  const visibleRemaining = remaining?.filter(item => allowed(item.slot));
  const requestMessage = myRequest && {
    pending: myRequest.reason === 'historical_preview' ? '已登记。这条历史登记仅保留待核。'
      : myRequest.reason === 'dispatch_closed' ? '已登记，尚未开放新研究。'
        : visibleComponents?.length ? '已登记。' : '已登记。系统会先查找已有研究。',
    fulfilled: '本次登记已完成。', cancelled: '已撤回你的登记。', blocked: '本次登记已停止。',
  }[myRequest.status];
  if (!myRequest && !visibleComponents?.length && !visibleRemaining?.length) return null;
  return <section className={s.progress} aria-label="研究进度">
    <h4>研究进度</h4>
    {requestMessage && <p role="status">{requestMessage}</p>}
    {myRequest?.status === 'blocked' && myRequest.reason === 'source_unavailable' &&
      <p className={s.secondary}>{reasonLabels.source_unavailable}。</p>}
    {myRequest && (myRequest.endedAt || myRequest.createdAt) && <p className={s.secondary}>
      {myRequest.endedAt ? '结束于 ' : '登记于 '}<Moment at={myRequest.endedAt || myRequest.createdAt}/>
    </p>}
    {!!visibleComponents?.length && <ul className={s.list}>{visibleComponents.map(item => {
      const reason = label(reasonLabels, item.reason, '');
      return <li key={item.slot} className={item.execution === 'unknown' ? s.secondary : undefined}>
        {blockTitles[item.slot]} · {executionLabels[item.execution]}{reason && <> · {reason}</>}
      </li>;
    })}</ul>}
    {!!visibleRemaining?.length && <p className={s.secondary}>
      登记还待补齐 · {visibleRemaining.map(item => blockTitles[item.slot]).join('、')}
    </p>}
  </section>;
}
