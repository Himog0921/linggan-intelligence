---
name: lgi-export
description: 把灵感 Intelligence 库内小红书笔记、指定作品或已有采集批次按词去重，整理关键词汇总、明细、命中关系、已有 L1 与缺口，输出 Excel 数据表。适合“只用已有数据”“导出上次那批”“给我一张表”。
---

# 只读整理与交付

要重导某次批量 L1 研究的原始结果时，用[批量研究](../lgi-batch/SKILL.md)的 batch report，保留原研究编号。此处 --l1 只取最新已存研究。

先读[账号与范围](../lgi-shared/SKILL.md)。区分下列来源，不用标题检索推断某批次成员。若需新采，先走[关键词调研](../lgi-keywords/SKILL.md)。

切换到本技能所在目录前先解析用户文件和交付目录的绝对路径。若默认 Python 缺 openpyxl，优先用安装器准备的 `~/.local/share/lgi/venv/bin/python3`（若存在），也可用本机已存在的 `~/.cache/codex-runtimes/codex-primary-runtime/dependencies/python/bin/python3`。在本技能目录运行 `scripts/export.py`。使用有 openpyxl 的 Python 3.10+，可选 Codex 随附 Python。缺少依赖可在独立虚拟环境安装 openpyxl 3.1。用户没有指定输出目录时放在当前任务工作区，给出文件链接。以下三种输入互斥。

- 库内作品检索可多次传词，默认翻至末页。示例 `python3 scripts/export.py --domain 考研自习 --keyword 自习室 --keyword 冲刺 --limit 10 --out 调研.xlsx`。limit 是每个词的读取上限，库内顺序不代表小红书排名。管理员优先使用支持 works find 的 0.4 客户端。0.3 或领域研究员只能检索有合格评论的作品标题，不能声称覆盖全库，若用户要求全库，应说明所需权限。
- 研究员可导出本人在已授权领域提交的单次批次，含可用互动数据。精确采集范围用 `python3 scripts/export.py --batch 本次调研.json --out 本次作品.xlsx`。只有任务编号时用 `--domain 领域 --run 任务编号`，可重复。保留批次的每一条关键词关系，报告未结束或未提交项；历史建档回执不能当作单次任务。
- 指定已入库作品用 `--domain 领域 --work 作品编号`，可重复。加 `--l1` 只读最新已存研究，不会提交模型请求。若用户明确要求某次研究而非最新，另按原研究编号核对。

交付前核对工作簿行数、唯一作品数、关系数、缺口与原始回执。能力或权限不足时保留能读到的字段，不能把未知互动写成零。退出码 6 时文件已生成，核对「缺口」表。管理员或按本人批次导出的研究员可用 works metadata 补读作者和互动元数据。仅在用户指定时再对外分享。不要公开带签名的链接。为排序筛选标明已知值样本量；点赞、收藏和平台评论数来自元数据，不等于已采评论量。

基于多篇 L1 归纳需求、寻找内容机会、生成选题建议时，改用[跨篇洞察](../lgi-insights/SKILL.md)的证据表。
