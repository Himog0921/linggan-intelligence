---
name: lgi-keywords
description: 灵感 Intelligence 的小红书关键词批量调研、按词搜新笔记、每词取 N 篇、Excel 词表建档、历史建档补缺、查看批次进度并衔接导表。仅查已入库资料或只重导表用 lgi-export，仅加观察用 lgi-watch。
---

# 从自然语言到一批笔记

先读[身份与回执](../lgi-shared/SKILL.md)。从上下文提取领域、词或文件、目的、每词上限或总量、排序、评论、是否追加 L1 和交付格式。用户通常只要结果，不需要看参数清单。

| 用户说法 | 执行 |
|---|---|
| 只用库里已有的，或把上次那批整理成表 | 直接用[笔记数据表](../lgi-export/SKILL.md)，不发起采集 |
| 先把词记下来，以后再看 | [观察名单](../lgi-watch/SKILL.md)，不发起采集 |
| 按这些词各取 50 篇，按收藏排序，做张表 | 单次调研，按词采集，按作品去重，保留多词关系 |
| 给已观察的词完成历史建档或只补缺口 | 使用下文长期建档分支，不能将一次性采样当作历史建档 |
| 继续上次的、还差多少 | 找原批次文件或任务编号，只读核对；不生成新计划 |

「批量建档」未说明是固定篇数还是完整历史时，先问这一项。缺少领域且没有唯一上下文、总量分摊不明、或评论范围影响执行时，集中问必要问题。不要自行把总上限变成每词上限。排序默认综合；未要求评论时默认 none，不承诺媒体齐全。用户明确不调模型时，核实领域既有自动化是否会处理新入库作品，无法保证时先停在计划。

## 单次调研

切换到本技能所在目录前先解析用户文件和交付目录的绝对路径。若默认 Python 缺 openpyxl，优先用安装器准备的 `~/.local/share/lgi/venv/bin/python3`（若存在），也可用本机已存在的 `~/.cache/codex-runtimes/codex-primary-runtime/dependencies/python/bin/python3`。在本技能目录运行。脚本使用 Python 3.10+，读取 Excel 需 openpyxl。先看 `python3 scripts/batch.py --help`。已有代码能力以 capabilities 为准。管理员和领域研究员可单次采集。研究员使用 0.4.1 或以上版本，核对 whoami 中该领域的 keywordBatch 为 true，仅接续本人批次。撤权后停止提交与读取，不能改用其他账号重发。

1. 先在本地做计划，绝对路径示例中的文件名换成本次实际路径。词可多次传 --keyword，或用 --file 读取 TXT、CSV、XLSX 第一张表的「关键词」列。精确去重并保留输入顺序。
   `python3 scripts/batch.py plan --domain 考研自习 --keyword 自习室 --keyword 冲刺计划 --limit 20 --sort most-collected --out /工作区/本次调研.json`
2. 核对唯一词数、每词上限、总位置上限、排序、评论、是否需要费用。支持 comprehensive、latest、most-liked、most-collected、most-commented，评论可选 none、sample-30、all-public。每词 1 至 200，复用也占位置，实际可能更少。计划不会登记作者、开启巡检或主动提交 L1。
3. 确认范围并已获授权后执行 `python3 scripts/batch.py submit --batch /工作区/本次调研.json --apply`。保留此文件，退出码 7 表示等待，6 表示部分或待核对，先读 JSON。每词独立请求编号。中断后先跑 status，未确认的请求只查回执，不换编号重发。未提交的剩余项需仍在原授权内才能接续。
4. 用 `python3 scripts/batch.py status --batch /工作区/本次调研.json` 查进度。根据需要间隔复查，受阻、暂停或超时交付现有进度、原文件路径和缺口。单次任务有 runRef；历史建档有 targetRef；单篇研究有 jobRef。不要混用。
5. 需要表格时用[数据表](../lgi-export/SKILL.md)按同一批次导出。对整批或前 N 篇追加 L1，交给[批量研究](../lgi-batch/SKILL.md)，把本次调研 JSON 作为 research prepare --batch 的输入，由当前助手完成并保存到本机。仅一篇走[单篇研究](../lgi-research/SKILL.md)。

## 长期关键词历史建档

核对 `lgi targets list --domain "领域" --json` 的 kind、targetRef、archiveLabel 和领域。若尚未登记且用户未授权长期观察，先确认是否登记。管理员可用 `lgi keywords archive 目标编号 --domain "领域" --dry-run --json`，仅补缺口加 --gaps。此操作可能访问平台，无法指定固定篇数。授权后用 --apply --request-id UUID 替代 --dry-run。按 `lgi keywords receipt UUID --archive --domain "领域" --json` 查回执，再用 targets show 查建档结果。仅入队不能报完成。没有真实成员清单时不能用标题检索代替历史建档全集。
