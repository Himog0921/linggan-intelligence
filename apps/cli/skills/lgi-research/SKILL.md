---
name: lgi-research
description: 采集一篇小红书笔记，读取作品、评论和历史内容理解。
---

# 单篇采集和研究读取

- 按 [lgi-shared](../lgi-shared/SKILL.md) 核对登录、领域和权限。
- 通过标准输入把一篇分享交给 `lgi collect --stdin --domain "领域" --dry-run --json`。用户提供剪贴板时使用 `--clipboard`。短链预览仅确认输入类型。带签名的分享文案只通过标准输入或剪贴板传入。
- 已授权采集时使用 `--apply --request-id UUID`。只在用户要求登记作者时加 `--add-author`。等待超时后按原任务编号查询，继续使用原请求号。
- 已入库作品用 `lgi works dossier 作品编号 --domain "领域" --json` 查看材料，用 `lgi l1 show 作品编号 --domain "领域" --json` 读取历史内容理解。按原研究编号核对证据及材料变化。
- 新原作和评论研究在洞察按经营域审批执行。多篇历史成果核对见 [lgi-batch](../lgi-batch/SKILL.md)。
