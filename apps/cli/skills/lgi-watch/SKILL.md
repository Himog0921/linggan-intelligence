---
name: lgi-watch
description: 在灵感 Intelligence 中把小红书作者或关键词加入观察名单，批量登记、查是否已观察、单独开启或暂停巡检。只想搜笔记或导表时用关键词调研或数据表。
---

# 观察名单

先读[身份与范围](../lgi-shared/SKILL.md)。将「加到观察」「先记下来」理解为登记，默认不采集、不启动巡检。「按词找一批」「做历史建档」转[关键词调研](../lgi-keywords/SKILL.md)。

1. 读取 `lgi targets list --domain "领域" --json` 的 data.rows。按 kind、identity 和领域核对，名单可能有 limit，不用未命中断言不存在。主页和稳定作者 ID 可直接用，笔记链接不能冒充主页。
2. 关键词用 `lgi watch -k "词" --domain "领域" --dry-run --json`，作者用 `lgi watch "作者主页或稳定 ID" --domain "领域" --dry-run --json`。批量登记按原顺序去掉完全重复项，逐个核对。明确要求保存时用 `--apply --request-id UUID` 替代预览。回报 targetRef、targetOutcome、role、monitoring，分开记录复用、新增和待核对。
3. 只有用户明确要求定时巡检且为管理员时，先查 `lgi patrol list 目标编号 --domain "领域" --json`。关键词需满足 keywordPatrolReady，未就绪时说明缺口，不擅自发起建档。按 `lgi patrol enable --help` 查看周期与排序，已有规则使用 pause 或 resume 和原规则编号。先预览并核对周期、目标和影响范围，授权后再执行并查回规则。

「以后留意一下」未指明是否定期访问平台时，可先记录明确要求的名单，单独询问巡检意图。
