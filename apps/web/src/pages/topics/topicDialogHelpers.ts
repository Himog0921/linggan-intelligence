import {
  analysisOutputs,
  list,
  markdownFence,
  researchItems,
  sourceKind,
} from "./topicModel";
import type * as T from "./types";

export function anglesFrom(ns: T.Work[]) {
  return researchItems(analysisOutputs(ns), "angles", "researchAngleIndex");
}

export function opportunitiesFrom(outputs: T.ResearchOutputs) {
  return researchItems(
    outputs,
    "productOpportunities",
    "researchOpportunityIndex",
  );
}

export function alternativeMarkdown(a: T.ReadableAlternative) {
  const d = a.originalDefinition,
    product = a.kind === "product_research";
  const lines = [
    `# ${a.title}`,
    "",
    `类型：${product ? "产品研究说明" : "内容角度"}`,
    `保存记录：${a.alternativeRef}`,
    `领域：${a.domainRef}`,
    `主题：${a.topicRef || "人工备选，待归方向"}`,
    `原定义：${a.definitionRef || "保存时未绑定定义"}`,
    `研究方法：${a.methodVersion}`,
    `来源复核：${a.sourceState === "version_changed_available" ? "原版本当前仍可读，后来版本已有变化" : "原版本当前可读"}`,
    "",
    "保存不开启监控、采集或业务实验。此说明及依据保留当时版本，不代表当前事实、市场趋势或产品价值已得到验证。",
    "",
    `## ${product ? "具体需求与支持假设" : "保存的角度"}`,
    "",
    a.angle,
    "",
    `## ${product ? "人工编辑的研究说明" : "回答任务与保留理由"}`,
    "",
    a.rationale,
    "",
    "## 保存时的主题定义",
    "",
  ];
  if (d)
    lines.push(
      `主题名称：${d.displayName} · 已保存的定义 v${d.version}`,
      d.definitionText,
      `定义引用：${d.definitionRef}`,
    );
  else
    lines.push(
      a.topicRef == null
        ? "人工备选，保存时未归方向；没有生成主题或材料归属。"
        : "原定义未取得，未以当前定义替代。",
    );
  lines.push("", "## 保存时的原文引用", "");
  list(a.fragments).forEach((f, index) => {
    lines.push(
      `### 引用 ${index + 1} · ${sourceKind(f.field)}`,
      "",
      `作品：${f.workRef}`,
      `来源：${f.sourceRef}`,
      `来源版本：${f.sourceVersion || "未知"}`,
      `片段身份：${f.fragmentId}`,
      `字符范围：${f.start}–${f.end}`,
      `高亮引用范围：${
        list(f.citedRanges)
          .map((r) => `${r.start}–${r.end}`)
          .join("、") || "无额外高亮范围"
      }`,
      "",
      markdownFence(f.text),
      "",
    );
  });
  return lines.join("\n");
}
