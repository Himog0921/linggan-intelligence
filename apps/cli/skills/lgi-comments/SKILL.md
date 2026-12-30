---
name: lgi-comments
description: 研究已入库评论的原话、读者需求、障碍、尝试与反例，按 Intelligence 评论理解或评论独立发现提示词分析并导表。
---

# 评论研究

先按 [单篇研究](../lgi-research/SKILL.md) 的账号及答卷步骤操作。只读已有评论，不补采，不提交模型任务。

- 逐条理解用 `lgi research prepare --domain "领域" --work 作品编号 --method comments --comment-limit 20 --out 评论包.json --json`。也支持关键词批次及多个作品。按赞取样，上限按每篇计算，说明样本范围、跳过项和材料缺口。
- 仅使用每个 targetKey 自己的 researchText 作唯一引文，原作或其他人不能代替发言人。上下文不足保留 needs_context。每个目标恰好一个结果。
- 从发言独立发现读者下一步时换 --method signals。只用对应 materialKey 的 originalText，缺证据时保留空观察或限制，不把单人经历当成普遍需求。
- 按包内 instructions 完成答卷，用 research status 和 research finish 校验并导表。只有检索需求时使用 comments search，不自动开展分析。
