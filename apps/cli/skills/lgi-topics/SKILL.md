---
name: lgi-topics
description: 用灵感 Intelligence 只读复盘本周或指定周的入选选题、入选依据、团队发布台账和发布表现。适合“这周做什么、为什么入选、哪些已发布”。不处理关键词采集。
---

# 选题与发布复盘

先读[账号与范围](../lgi-shared/SKILL.md)。只查现有数据，不触发采集或模型研究。

1. 用 `lgi topics week --domain "领域" --week current --json` 查看 data.picks。用户指定周时统一使用 YYYY-Www 格式的实际周次，说明所用领域与周次。
2. 用返回的 pickRef 运行 `lgi topics explain 入选编号 --domain "领域" --week current --json`，指定周要相应替换 current。分开说明 pick、rules、detail 能证实的依据和你的建议。明细缺失不等于未入选。
3. 发布记录用 `lgi ops publications --domain "领域" --page 1 --json`，按需加 --from 和 --to 并翻页。只有要求跨领域且允许时才使用 --domain all。用明确的关联编号对齐，不按相似标题推断已发布或将表现归因给选题。区分未测量、空列表、无权限与失败。

先给最值得关注的选题、依据与下一步，再列可核对的条目；用户只要清单时直接给清单。

根据多篇研究推荐新选题、发现需求或机会时，使用[跨篇洞察](../lgi-insights/SKILL.md)。区分拟议选题与已入选记录。
