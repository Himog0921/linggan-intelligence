---
name: lgi-batch
description: 用当前助手按 Intelligence 提示词批量研究已有作品、关键词批次或指定清单，按互动选篇，复用旧卡，分段接续，核验并导出证据与研究表。
---

# 批量研究

1. 先读 [账号与权限](../lgi-shared/SKILL.md) 和 [助手答卷流程](../lgi-research/SKILL.md)。若只要旧研究清单或重导原研究，使用历史命令 batch plan、batch status、batch report，不能新增研究。未要求采集时不要访问外部平台。
2. 已完成关键词计划用 `lgi research prepare --batch 调研.json --sort collects --top 10 --out 研究包.json --json`。按实际要求调整排序和数量。可换成 --domain 领域 和重复 --work 作品编号 或 --run 采集编号。每次只选一种来源。按篇去重，未知指标单列。已有助手报告可加 --reuse 上次报告.json，只有同账号、领域、方法与材料匹配才复用。--fresh 会跳过复用，仅在要求重做时使用。
3. 预览先报去重、入选、可复用、待研究、受阻和指标缺失。已要求研究时直接按单篇流程读取 instructions，逐篇完成 ready 项。多篇时分段处理，逐步合并到同一答卷，不跨作品挪用引文。材料不完整时缩小结论。不要发起站内模型任务。
4. `lgi research status 研究包.json --answers 答卷.json --json` 找出 remaining 和 issues，接续仅补剩余项。用单篇流程的 research finish 保存完整 JSON 和表格。需要跨篇归纳时走 [跨篇洞察](../lgi-insights/SKILL.md)。
