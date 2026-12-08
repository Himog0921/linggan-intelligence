const budgetTime = new Intl.DateTimeFormat('zh-CN', {
  timeZone: 'Asia/Shanghai',
  month: 'long',
  day: 'numeric',
  hour: '2-digit',
  minute: '2-digit',
  hourCycle: 'h23',
});

export function dailyBudgetWaitText(state: string, reason: string | null, nextAttemptAt?: string | null) {
  if (state !== 'pending' || reason !== 'daily_budget_exhausted') return null;
  const deadline = new Date(nextAttemptAt ?? '');
  return Number.isNaN(deadline.valueOf())
    ? '因任务日额度不足延期'
    : `因任务日额度不足延期，最早可在北京时间 ${budgetTime.format(deadline)} 重新领取`;
}
