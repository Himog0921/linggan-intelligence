/** Display labels from the existing Rust comment-study surface; no eligibility decisions. */
export const workTitleSourceLabel: Record<string, string | null> = { platform_title: '平台标题', cover_ocr: '封面 OCR', unknown: '标题未记录' };
export const cleanStateLabel: Record<string, string | null> = { direct: '可分析', context: '需上下文', dropped: '无语义已剔除', anomaly: '异常文本', low_information: '低信息' };
export const targetStateLabel: Record<string, string | null> = {
  ready: '准备就绪', needs_context: '等待语境', excluded: '来源受限，未处理', queued: '排队中',
  running: '处理中', succeeded: '已产出结果', no_signal: '已处理 · 无信号', failed: '处理失败'
};
export const signalKindLabel: Record<string, string | null> = {
  problem: '问题', need: '需求', belief: '观念', emotion: '情绪', experience: '经历',
  solution: '解决方案', quote: '引述', context: '语境', question: '疑问', promotion: '引流话术'
};
export const label = (map: Record<string, string | null>, value: string | null | undefined) => value == null ? null : (map[value] ?? "未知状态");
