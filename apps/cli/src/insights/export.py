"""Relate each recommendation to its need, sources, and limits."""


def export(sample, result, out, sheet, save):
    counts = result["counts"]
    sheet(
        "调研范围",
        ["跨篇洞察", "本次口径"],
        [24, 84],
        [
            ["研究领域", sample["domain"]],
            ["入选作品", counts["selected"]],
            ["可用作品", counts["eligible"]],
            ["有引用的作品", counts["cited"]],
            ["未引用的作品序号", result["uncited"] or "无"],
            ["跨篇需求", counts["clusters"]],
            ["单篇线索", counts["signals"]],
            ["内容机会", counts["opportunities"]],
            ["候选选题", counts["candidates"]],
            ["本次推荐", counts["recommended"]],
            [
                "如何读表",
                "从选题推荐的需求编号回查内容机会、需求聚类和引用证据。每个引用由作品序号、知识单元、证据编号组成。",
            ],
            [
                "推荐顺序",
                "先看未列反例的候选，再看有反例的候选。组内按支持作品数降序，并列沿用归纳顺序。仅代表本批的编辑建议。",
            ],
            [
                "适用边界",
                "需求是根据样本归纳的假设。同篇多条证据只计一篇。缺口只涉及本批材料，无法推断市场规模、效果或转化。图片内容引用前核对原图。",
            ],
            [
                "原批次状态",
                {"succeeded": "已完成", "partial": "部分完成", "waiting": "等待中"}[
                    sample["status"]
                ],
            ],
            ["补充说明", result.get("reason")],
            ["材料编号", sample["sampleId"]],
        ],
    )
    sheet(
        "选题推荐",
        [
            "排序",
            "候选标题",
            "需求编号",
            "支持篇数",
            "复核",
            "内容形式",
            "推荐理由",
            "内容提纲",
        ],
        [9, 40, 12, 12, 18, 21, 54, 66],
        [
            [
                t["rank"],
                t["title"],
                t["needId"],
                t["works"],
                t["review"],
                t["format"],
                t["why"],
                "\n".join(f"{i}. {v}" for i, v in enumerate(t["outline"], 1)),
            ]
            for t in result["topics"]
        ],
    )
    opportunities = []
    clusters = []
    refs = []
    for g in result["needs"]:
        clusters.append(
            [
                g["id"],
                g["kind"],
                g["need"],
                g["audience"],
                len(g["works"]),
                g["works"],
                g["boundary"],
                "、".join(g["support"]),
                "、".join(g["counter"]),
            ]
        )
        if "opportunity" in g:
            a = g["opportunity"]
            opportunities.append(
                [g["id"], g["need"], a["covered"], a["gap"], a["angle"], a["test"]]
            )
        for key, role in (("support", "支持"), ("counter", "反例或限制")):
            for ref in g[key]:
                e = sample["citations"][ref]
                refs.append(
                    [
                        g["id"],
                        role,
                        ref,
                        e["no"],
                        e["statement"],
                        e["quote"],
                        e["inputCitationId"],
                        e["modelQuote"],
                        e["observation"],
                        e["verification"],
                    ]
                )
    sheet(
        "内容机会",
        ["需求编号", "读者需求", "样本已回答", "样本仍缺", "建议切口", "验证办法"],
        [12, 38, 42, 42, 48, 44],
        opportunities,
    )
    sheet(
        "需求聚类",
        [
            "编号",
            "分组",
            "需求假设",
            "适用人群",
            "支持篇数",
            "作品序号",
            "边界和分歧",
            "支持引用",
            "反例或限制",
        ],
        [12, 14, 42, 30, 12, 16, 52, 42, 32],
        clusters,
    )
    sheet(
        "引用证据",
        [
            "需求编号",
            "作用",
            "引用",
            "序号",
            "知识单元陈述",
            "文字原句",
            "材料定位",
            "模型识读文字",
            "模型观察描述",
            "核验状态",
        ],
        [12, 15, 19, 9, 56, 54, 18, 40, 55, 17],
        refs,
    )
    sheet(
        "样本作品",
        ["序号", "标题", "原研究摘要", "作品编号", "研究编号"],
        [9, 39, 78, 39, 39],
        [
            [w["no"], w["title"], w["summary"], w["workRef"], w["requestRef"]]
            for w in sample["works"]
        ],
    )
    sheet(
        "缺口",
        ["序号", "作品编号", "原因"],
        [10, 40, 60],
        [[g.get("no"), g["workRef"], g["reason"]] for g in sample["gaps"]],
    )
    save(out)
