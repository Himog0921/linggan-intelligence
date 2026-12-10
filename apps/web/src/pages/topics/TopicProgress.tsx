import type { TopicProgress as Progress } from './types';
import { number } from './topicModel';
import s from './Overview.module.css';
import type { ResearchCounts } from './topicResearchModel';
export function TopicProgress({ progress, workResearchPoints }: {
  progress?: Progress;
  workResearchPoints?: ResearchCounts | null;
}) {
  const includesPoints = workResearchPoints !== undefined;
  const count = (value: number | null | undefined) => value == null ? '—' : number(value);
  const groups = [
    { name: '材料准备', values: [['就绪', progress?.material.ready], ['准备中', progress?.material.preparing], ['受阻', progress?.material.blocked], ['未知', progress?.material.unknown]] },
    { name: '内容理解', values: [['可用', progress?.understanding.available], ['未理解', progress?.understanding.missing], ['待更新', progress?.understanding.stale], ['未知', progress?.understanding.unknown]] },
    ...(includesPoints ? [{
      name: '作品研究要点',
      values: [
        ['完成', workResearchPoints?.succeededStageCount],
        ['处理中', workResearchPoints?.pendingStageCount],
        ['失败', workResearchPoints?.failedStageCount],
      ] as const,
    }] : []),
    { name: '主题归属', values: [['已归主题', progress?.graph.assigned], ['待归主题', progress?.graph.unassigned]] },
  ] as const;
  return <section className={includesPoints ? `${s.progress} ${s.splitProgress}` : s.progress}
    aria-label={includesPoints ? '作品处理进度' : '当前范围处理进度'}>{groups.map(group => <div key={group.name}>
    <div className={s.label}>{group.name}{group.name === '作品研究要点' && <small> · 本领域</small>}</div>
    <div className={s.detail}>{group.values.map(([label, value]) => <span key={label}>{label} <b>{count(value)}</b></span>)}</div>
  </div>)}</section>;
}
