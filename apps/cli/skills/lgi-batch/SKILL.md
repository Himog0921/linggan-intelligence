---
name: lgi-batch
description: 从关键词采集批次或指定作品筛选历史内容理解，查询原回执并导出研究卡和证据。
---

# 批量读取历史研究

1. 用 `lgi batch plan --batch 调研.json --sort collects --top 10 --out 研究.json --json` 生成本地计划。也可以使用采集任务编号 `--run` 或作品编号 `--work`。每份计划只用一种来源，按作品编号去重，未知排序指标单独记录。
2. 用 `lgi batch status 研究.json --json` 读取原任务回执。沿用计划创建时的账号、站点和领域。
3. 用 `lgi batch report 研究.json --out 研究.xlsx --json` 按原研究编号读取证据并导表。区分可复用、待核对、失败、材料缺失和未提交。
4. 需要新增原作或评论研究时，转到洞察的经营域审批流程。
