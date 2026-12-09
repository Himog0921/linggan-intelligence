import { decode, list, num, optNum, obj, optObj, optStr, str, ShapeError } from '../../shared/decode';
export type ResearchCounts = {
  pendingStageCount: number | null;
  succeededStageCount: number | null;
  failedStageCount: number | null;
  completedReceiptCount: number | null;
};

export type Run = { executionMode: 'single_pass' | 'legacy_four_stage'; runRef: string; pending: number; failed: number; windows: number; stages: { window: string; phase: number; sourceCount: number | null; rejectedUnitCount?: number; researchFailure?: string | null; state: string; failure: string | null; wait: string | null; nextAttemptAt?: string | null }[] };
export type TopicProgress = { summary: { pendingStageCount: number; succeededStageCount: number; failedStageCount: number }; runs: Run[] };
export function parseTopicProgress(value: unknown): TopicProgress { return decode(value, root => { const summary = obj(root, 'summary'); return { summary: { pendingStageCount: num(summary, 'pendingStageCount'), succeededStageCount: num(summary, 'succeededStageCount'), failedStageCount: num(summary, 'failedStageCount') }, runs: parseTopicRuns(root) }; }); }
export function parseTopicRunPage(value: unknown) {
  return decode(value, root => {
    const points = optObj(optObj(root, 'progress') ?? {}, 'workResearchPoints');
    const workResearchPoints: ResearchCounts | null = points ? {
      pendingStageCount: optNum(points, 'pendingStageCount'),
      succeededStageCount: optNum(points, 'succeededStageCount'),
      failedStageCount: optNum(points, 'failedStageCount'),
      completedReceiptCount: optNum(points, 'completedReceiptCount'),
    } : null;
    return { runs: parseTopicRuns(root), workResearchPoints };
  });
}

export function parseTopicRuns(value: unknown): Run[] { return decode(value, root => list(root, 'runs', row => ({ executionMode: executionMode(row), runRef: str(row, 'runRef'), pending: num(row, 'pendingStageCount'), failed: num(row, 'failedStageCount'), windows: num(row, 'windowCount'), stages: list(row, 'stages', item => ({ window: str(item, 'windowRef'), phase: num(item, 'stageNumber'), sourceCount: optNum(item, 'sourceCount'), rejectedUnitCount: optNum(item,'rejectedUnitCount') ?? 0, researchFailure: optStr(item,'researchFailure'), state: str(item, 'state'), failure: optStr(item, 'failureCode'), wait: optStr(item, 'waitReason'), nextAttemptAt: optStr(item, 'nextAttemptAt') })) }))); }

function executionMode(row: Parameters<typeof str>[0]): Run['executionMode'] {
  const mode = str(row, 'executionMode');
  if (mode !== 'single_pass' && mode !== 'legacy_four_stage') throw new ShapeError('executionMode');
  return mode;
}
