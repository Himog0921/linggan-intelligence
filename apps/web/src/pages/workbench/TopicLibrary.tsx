import { formatCountBoundary, humanMoment } from '../../shared/formatting';
import { ActionButton } from "../../shared/ActionButton";
import { FindField } from '../../shared/FindField';
import { useState, type ReactNode } from "react";
import { useQueries } from "@tanstack/react-query";
import * as api from "./workbenchApi";
import type { IdeaBoxSummary, WorkListSummary, WorkSummary } from "./workbenchModel";
import { topicRows } from "./topicRows";
import styles from "./WorkbenchPage.module.css";
import topics from "./TopicLibrary.module.css";

interface ResolvedSummary {
  angle: string;
  outlinePreview: string[];
  materialCount: number;
  materialPreparationState: string | null;
  hasMaterialPreparation: boolean;
  hasBody: boolean;
  firstParagraphPreview: string | null;
  wordCount: number;
  innerPageCount: number;
}

function summaryFromWork(work: WorkSummary, envelope?: Awaited<ReturnType<typeof api.readWork>>): ResolvedSummary | undefined {
  const s: WorkListSummary | undefined = work.listSummary;
  if (s) {
    if (s.state !== 'available') return undefined;
    return {
      angle: s.angle,
      outlinePreview: s.outlinePreview,
      materialCount: s.materialCount,
      materialPreparationState: s.materialPreparationState,
      hasMaterialPreparation: s.hasMaterialPreparation,
      hasBody: s.hasBody,
      firstParagraphPreview: s.firstParagraphPreview,
      wordCount: s.wordCount,
      innerPageCount: s.innerPageCount,
    };
  }
  const d = envelope?.revision.document;
  if (!d) return undefined;
  const firstParagraph = d.paragraphs.find((p) => p.text.trim())?.text ?? null;
  return {
    angle: d.angle,
    outlinePreview: d.outline.filter(Boolean).slice(0, 2),
    materialCount: d.materials.length,
    materialPreparationState: d.materialPreparation?.state ?? null,
    hasMaterialPreparation: !!d.materialPreparation,
    hasBody: firstParagraph !== null,
    firstParagraphPreview: firstParagraph,
    wordCount: Array.from(d.paragraphs.map((p) => p.text).join("")).length,
    innerPageCount: d.pages.filter((p) => p.kind !== "cover").length,
  };
}

export function TopicLibrary({
  section,
  works, ideas = [], ideasStatus = 'success', onRetryIdeas,
  onOpen, action, loading = false, failed = false,
}: {
  section: "today" | "works";
  works: WorkSummary[];
  ideas?: IdeaBoxSummary[];
  ideasStatus?: 'pending' | 'error' | 'success'; onRetryIdeas?: () => void;
  onOpen: (id: string) => void;
  action?: ReactNode; loading?: boolean; failed?: boolean;
}) {
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState("all");
  const rowsToRead = section === 'today' ? topicRows(works, ideas) : works;
  // Admin list reads supply `listSummary` directly from `/works` to avoid N+1 per-work GETs.
  // Only fall back to per-work `readWork` when `listSummary` is absent.
  const detail = useQueries({
    queries: rowsToRead.map((work) => ({
      queryKey: ["creation-proposal", work.workId, work.revisionId],
      enabled:
        !work.listSummary &&
        (section !== 'today' || !work.ideaRef || ideas.some(idea => idea.ideaRef === work.ideaRef)),
      queryFn: ({ signal }: { signal: AbortSignal }) =>
        api.readWork(work.workId, signal),
      gcTime: 0,
    })),
  });
  const entries = rowsToRead.map((work, index) => {
    const unavailable = section === 'today' && !!work.ideaRef && !ideas.some(idea => idea.ideaRef === work.ideaRef);
    const hasSummary = !!work.listSummary;
    const summaryLegacy = work.listSummary?.state === 'legacy_reference_unavailable';
    const summary = unavailable ? undefined : summaryFromWork(work, hasSummary ? undefined : detail[index]?.data);
    return {
      work,
      summary,
      loading: !unavailable && !hasSummary && detail[index]?.isPending && detail[index]?.isFetching,
      failed: !unavailable && (summaryLegacy || (!hasSummary && detail[index]?.isError)),
      legacy: !unavailable && (summaryLegacy || (!hasSummary && api.isLegacyReferenceUnavailable(detail[index]?.error))),
      retry: () => detail[index]?.refetch(),
    };
  });
  const unresolved = entries.filter((entry) => !entry.summary);
  const rows = entries.filter(({ work, summary }) => {
    return (
      `${work.title} ${summary?.angle ?? ""}`.includes(query) &&
      (filter === "all" ||
        (filter === "prepared"
          ? !!summary?.materialCount
          : !!summary && !summary.hasBody))
    );
  });
  return (
    <>
      {section === 'today' && <p className={topics.intro}>
        <strong>运营选题</strong> 这里按选题归集运营稿。打开方案可继续编辑与交付，想从读者原话起稿可去
        <a href={'/insights/discovery?' + new URLSearchParams({ ...(works[0] ? { domain_ref: works[0].domainRef } : {}), topics: 'true' })}>发现选题 ↗</a>。
      </p>}
      <div className={styles.libraryToolbar}>
        <FindField value={query} onCommit={setQuery} label="搜索选题或角度" placeholder="选题名称、切入角度" trigger="debounce_250" trim={false} shortcut />
        {action}
      </div>
      <div className={styles.libraryFilters}>
        <div className={styles.steps} role="group" aria-label="选题筛选">
          {[
            { id: "all", label: "全部" },
            { id: "prepared", label: "已有材料" },
            { id: "unwritten", label: "待创作" },
          ].map((item) => (
            <button
              key={item.id}
              aria-pressed={filter === item.id}
              onClick={() => setFilter(item.id)}
            >
              {item.label}
            </button>
          ))}
        </div>
      </div>
      {section === 'today' && works.some(work => work.ideaRef) && ideasStatus !== 'success' ? <div className={styles.libraryReadStatus} role="status">
        {ideasStatus === 'pending' ? '正在读取选题框…' : <>选题框读取失败，关联选题暂不可打开。 <ActionButton variant="outline" onClick={onRetryIdeas}>重新读取选题框</ActionButton></>}
      </div> : null}
      {unresolved.length ? (
        <div className={styles.libraryReadStatus} role="status">
          {unresolved.some((entry) => entry.loading) ? (
            <p>正在读取方案详情，筛选结果尚不完整。</p>
          ) : null}
          {unresolved
            .filter((entry) => entry.failed)
            .map((entry) => (
              <p key={entry.work.workId}>
                {entry.work.title}：{entry.legacy
                  ? "历史引用缺少当前所需的来源定位，原稿已保留，暂不能安全打开。"
                  : <>
                    详情读取失败{" "}
                    <ActionButton
                      variant="outline"
                      onClick={() => void entry.retry()}
                    >
                      重试读取方案
                    </ActionButton>
                  </>}
              </p>
            ))}
        </div>
      ) : null}
      {section === "today" ? (
        <div className={topics.wall}>
          {rows.map(({ work, summary, loading, failed, legacy }, index) => {
            const linkedIdea = ideas.find(idea => idea.ideaRef === work.ideaRef);
            const ideaUnavailable = !!work.ideaRef && !linkedIdea;
            return (
              <button
                className={topics.card}
                key={work.workId}
                disabled={ideaUnavailable}
                onClick={() => onOpen(work.workId)}
              >
                <span className={topics.number}>{String(index + 1).padStart(2, '0')}</span>
                <span className={topics.content}>
                  <strong>{work.title || '未命名选题'}</strong>
                  {linkedIdea?.sourceWithdrawn && <span>已撤回</span>}
                  {summary?.angle && <span>{summary.angle}</span>}
                  {summary && (summary.outlinePreview.length > 0 || summary.firstParagraphPreview || linkedIdea?.intent) &&
                    <span className={topics.excerpt}>{summary.outlinePreview.join(' / ') || summary.firstParagraphPreview || linkedIdea?.intent}</span>}
                  {!summary && <span>{ideaUnavailable ? '关联选题尚未读取' : loading ? '读取方案中…' :
                    legacy ? '历史引用无法安全读取，原稿已保留' : failed ? '方案读取失败，打开后重试' : '材料状态待读取'}</span>}
                </span>
                <span className={topics.facts}>
                  {summary && <>
                    <span>{summary.hasBody ? formatCountBoundary(summary.wordCount).exact + ' 字' : '待创作'}</span>
                    <span>{formatCountBoundary(summary.materialCount).exact} 份本篇材料 · {summary.materialPreparationState === 'insufficient' ? '待补' : summary.hasMaterialPreparation ? '已准备' : '待核对'}</span>
                  </>}
                  <span>{humanMoment(work.savedAt)}</span>
                </span>
                <span className={topics.open}>查看方案 ↗</span>
              </button>
            );
          })}
        </div>
      ) : (
        <div className={styles.draftList}>
          {rows.map(({ work, summary, loading, failed, legacy }) => {
            return (
              <button key={work.workId} onClick={() => onOpen(work.workId)}>
                <div>
                  <strong>{work.title || "未命名选题"}</strong>
                  {ideas.some(idea => idea.ideaRef === work.ideaRef && idea.sourceWithdrawn) ? <span className="aux">已撤回</span> : null}
                  <p>
                    {summary
                      ? summary.firstParagraphPreview || "尚未开始正文"
                      : legacy
                        ? "历史引用无法安全读取，原稿已保留"
                        : failed
                        ? "稿件详情读取失败"
                        : "正在读取稿件详情…"}
                  </p>
                </div>
                <small>
                  {summary
                    ? `${summary.wordCount} 字 · ${summary.innerPageCount} 张内页`
                    : failed
                      ? legacy
                        ? "历史引用缺少来源定位"
                        : "读取失败，进度未知"
                      : loading
                        ? "正在读取进度…"
                        : "进度未知"}
                  <br />
                  {humanMoment(work.savedAt)}
                </small>
                <span>继续创作 →</span>
              </button>
            );
          })}
        </div>
      )}
      {loading ? <p role="status">正在读取已保存作品…</p> : null}
      {!loading && !failed && !rows.length && !unresolved.length ? (
        <div className={styles.empty}>
          {works.length
            ? "没有匹配的方案，试试其他词或清除筛选。"
            : section === "today"
              ? "还没有已保存的真实方案。可从上方手动建立一篇。"
              : "还没有稿件。建立选题后，这里保留你的正文和图页进度。"}
        </div>
      ) : null}
    </>
  );
}
