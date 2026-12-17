---
name: lgi-research
description: 灵感 Intelligence 中的小红书单篇分享文案、xhslink 或完整链接采集，查已有笔记和评论、接续任务、按作品编号做 L1 基础研究，多篇追加研究或按互动筛选请用 lgi-batch。新搜一批关键词走 lgi-keywords。
---

# 单篇、原声与 L1

先读[身份和回执](../lgi-shared/SKILL.md)。区分「看看这篇」「收进库」「做基础研究」。有歧义时先做只读检查或预览。

- 管理员用 `lgi works find "词" --domain "领域" --json` 检索证据库，包括无评论笔记。旧版或研究员查评论研究目录用 `lgi search "词" --type works --domain "领域" --json`，只含有合格评论的作品。按此目录查不到不能推断未入库。评论用 `lgi comments search "词" --domain "领域" --sort likes --json`，指定单篇加 `--work 作品编号`。按返回游标翻页。引用评论标明来自哪篇作品及样本范围。
- 手机分享文案、短链或完整链接仅保留一篇输入，通过标准输入传给 `lgi collect --stdin --domain "领域" --dry-run --json`。若明确要求研究，换成 `lgi research`。用户明确指定剪贴板时使用 --clipboard 替代 --stdin。不要把带签名链接放在命令参数、日志或报告。短链预览不承诺可解析。只在要求登记作者时加 --add-author。
- 已知作品查 `lgi works dossier 作品编号 --domain "领域" --json` 及 `lgi l1 show 作品编号 --domain "领域" --json`。已有有效结果可满足目标就复用。用户明确要求追加 L1 时，先 `lgi l1 preview 作品编号 --domain "领域" --json`，再 `lgi l1 run 作品编号 --domain "领域" --apply --request-id UUID --wait --json`。多篇选篇、提交和接续交给[批量研究](../lgi-batch/SKILL.md)，不要循环执行单篇命令。
- 单篇提交将 --dry-run 替换成 --apply --request-id UUID。执行前核对作品、领域、材料复用和可能费用。超时用 `lgi jobs wait 任务编号 --timeout 15m --json`，丢失任务号用 `lgi jobs show --request-id UUID --domain "领域" --json`。需要新分享才能接续时用 `lgi jobs resume 任务编号 --stdin --dry-run --json`，授权后再提交。关键词批次编号不适用 jobs。
- 查回原次研究使用 `lgi l1 show 作品编号 --request 研究编号 --domain "领域" --json`。核对 data.analysis.state、sourceChanged、result.card.core 和 evidence。区分原文、原声、模型结论和材料缺口。可选交付[笔记表](../lgi-export/SKILL.md)，不要为填表补跑研究。
