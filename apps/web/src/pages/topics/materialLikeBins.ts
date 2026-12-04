import { known } from "./topicModel";
import type { PerformanceSample } from "./types";

const ranges = [
  [0, 20, "0–20"], [21, 99, "21–99"], [100, 199, "100–199"], [200, 499, "200–499"],
  [500, 999, "500–999"], [1000, 4999, "1千–<5千"], [5000, Infinity, "≥5千"],
] as const;
const overviewRanges = [
  ranges[0], ranges[1], [100, 499, "100–499"], ranges[4], [1000, 4999, "1千–5千"], ranges[6],
] as const;

/** Group the supplied performance sample without changing its observation scope. */
export function materialLikeBins(works: readonly Pick<PerformanceSample, "workRef" | "likes">[], threshold: number | null, compact = false) {
  const bins = (compact ? overviewRanges : ranges).map(([min, max, label]) => ({
    min, max, label, refs: [] as string[],
    high: threshold !== null && min >= threshold,
  }));
  const unknown: string[] = [];
  for (const work of works) {
    const likes = work.likes;
    if (!known(likes)) unknown.push(work.workRef);
    else bins.find((bin) => likes >= bin.min && likes <= bin.max)?.refs.push(work.workRef);
  }
  return { bins, unknown };
}
