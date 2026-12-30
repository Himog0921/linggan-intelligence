---
name: lgi-discovery
description: 浏览 Intelligence 每日发现，按领域、时间、互动和研究状态筛选外部作品，查看站内洞察研究进展、证据及缺口。
---

# 每日发现与研究详情

先按 [共享说明](../lgi-shared/SKILL.md) 核对身份。只读取站内资料。

- 用 `lgi discovery list --domain "领域" --limit 20 --json`。按需加 --query、--sort collect_count、--state available 或 --from 和 --to，时间用带时区的起止时间。翻页沿用同一组过滤条件和 next_cursor。列表重建或分页过期时说明时点。
- 用 `lgi discovery brief 发现编号 --json` 查询 profile_ref 对应的研究进度，已有 evaluation_ref 时加 --evaluation 固定版本。依卡片回执运行 `lgi discovery evidence 发现编号 证据编号 --revision 卡片版本 --json`。证据不可见或版本变化时先核对卡片。
- 只使用已确认的原作作品编号作为 research prepare 的 --work，不能把 profile_ref 当作品编号。需要新增研究走 [单篇](../lgi-research/SKILL.md) 或 [批量](../lgi-batch/SKILL.md)。
