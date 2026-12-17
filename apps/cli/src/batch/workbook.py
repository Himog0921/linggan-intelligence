"""Render the pinned research cards passed by lgi. This process does no I/O with the API."""

import json
import os
import sys
from collections import defaultdict
from pathlib import Path

from openpyxl import Workbook, load_workbook
from openpyxl.cell.cell import ILLEGAL_CHARACTERS_RE
from openpyxl.styles import Alignment, Font, PatternFill
from openpyxl.utils import get_column_letter

os.umask(0o077)
data = json.load(sys.stdin)
out = Path(sys.argv[1])
wb = Workbook()
wb.remove(wb.active)
sizes = {}
labels = {
    "ready": "待提交",
    "checking": "待核对回执",
    "waiting": "进行中",
    "blocked": "受阻",
    "partial": "部分完成",
    "failed": "失败",
    "reused": "复用",
    "succeeded": "新完成",
}
metrics = {"input": "输入顺序", "likes": "点赞", "collects": "收藏", "comments": "评论"}


def sheet(name, headers, widths, rows):
    ws = wb.create_sheet(name)
    sizes[name] = len(rows) + 1
    ws.freeze_panes = "B2"
    ws.sheet_view.showGridLines = False
    ws.sheet_properties.pageSetUpPr.fitToPage = True
    ws.sheet_properties.tabColor = "116D65" if name != "缺口" else "BA6A34"
    for col, width in enumerate(widths, 1):
        ws.column_dimensions[get_column_letter(col)].width = width
    for i, values in enumerate([headers, *rows], 1):
        ws.row_dimensions[i].height = (
            29 if i == 1 else (105 if name == "研究卡" else 55)
        )
        for j, value in enumerate(values, 1):
            if isinstance(value, (list, dict)):
                value = json.dumps(value, ensure_ascii=False)
            if isinstance(value, str):
                value = ILLEGAL_CHARACTERS_RE.sub("", value)
                if len(value) > 32767:
                    value = value[:32740] + "…（已截断，见原研究）"
            c = ws.cell(i, j, value)
            if isinstance(value, str):
                c.data_type = "s"
            c.font = Font(
                name="Microsoft YaHei",
                size=10,
                bold=i == 1,
                color="FFFFFF" if i == 1 else "17354C",
            )
            c.fill = PatternFill(
                "solid",
                fgColor="115B57" if i == 1 else ("ECF5F3" if i % 2 == 0 else "FFFFFF"),
            )
            c.alignment = Alignment(vertical="center", wrap_text=True)
    ws.auto_filter.ref = ws.dimensions


cards = {r["workRef"]: r for r in data["cards"]}
summary, units, quotes, issues = [], [], [], []
topics = defaultdict(dict)
for index, item in enumerate(data["items"], 1):
    work = item["workRef"]
    row = cards.get(work, {})
    core = row.get("core", {})
    evidence = row.get("evidence")
    knowledge = core.get("knowledgeUnits")
    words = "、".join(x["keyword"] for x in item["sources"] if x.get("keyword"))
    state = labels[item["state"]]
    summary.append(
        [
            index,
            item["title"],
            state,
            words,
            item["metric"],
            (core.get("summary") or {}).get("text"),
            len(knowledge) if knowledge is not None else None,
            len(evidence) if evidence is not None else None,
            work,
            item["requestRef"],
            item["jobRef"],
            item["requestId"],
        ]
    )
    if item["gaps"] or item["state"] not in ("succeeded", "reused"):
        issues.append([index, work, state, item["gaps"]])
    for origin in item["sources"]:
        if origin.get("gap"):
            issues.append([index, work, origin["keyword"], origin["gap"]])
    for u in knowledge or []:
        units.append(
            [
                index,
                u.get("id"),
                u.get("statement"),
                u.get("assertionKind"),
                u.get("evidenceRefs"),
                work,
            ]
        )
    for ev in evidence or []:
        quotes.append(
            [
                index,
                ev.get("id"),
                ev.get("quote"),
                ev.get("sourceKind"),
                work,
                item["requestRef"],
                ev.get("inputCitationId"),
                ev.get("modelQuote"),
                ev.get("observation"),
                ev.get("verification"),
            ]
        )
    for tag in core.get("candidateLabels") or []:
        if tag.get("label"):
            topics[(tag.get("dimension"), tag["label"])][index] = tag.get("unitIds")
for skip in data["excluded"]:
    issues.append([None, skip["workRef"], "未参排", "排序指标未知"])
for gap in data["issues"]:
    issues.append([None, gap["workRef"], "原研究核对", gap["issue"]])
counts = data["counts"]
metric = metrics[data["sort"]]
overview = [
    ["领域", data["domain"]],
    ["选篇依据", metric],
    ["去重作品", counts["unique"]],
    ["指标未知未参排", counts["missingMetric"]],
    ["入选", counts["selected"]],
    ["新完成", counts["succeeded"]],
    ["复用", counts["reused"]],
    ["可读取研究卡", len(cards)],
    ["统计口径", "标签按原文完全相同、同一维度计数。序号关联研究卡、知识单元和证据。"],
    [
        "图片证据",
        "原文摘录只列文本原句。图片请查看证据表的材料定位、模型识读文字和模型观察描述，引用前请核对原图。",
    ],
    ["费用", "按篇核对任务，未取得实际计费金额。"],
]
sheet("调研概览", ["批量 L1", "本次范围与结果"], [28, 76], overview)
sheet(
    "研究卡",
    [
        "序号",
        "笔记标题",
        "状态",
        "命中词",
        metric if metric != "输入顺序" else "未按指标排序",
        "L1 摘要",
        "知识单元数",
        "证据数",
        "作品编号",
        "研究编号",
        "任务编号",
        "提交请求编号",
    ],
    [9, 33, 16, 24, 18, 74, 14, 12, 39, 39, 39, 39],
    summary,
)
sheet(
    "标签分布",
    ["维度", "原始标签", "涉及篇数", "研究卡序号及单元编号"],
    [26, 40, 14, 64],
    [
        [dim, label, len(hits), hits]
        for (dim, label), hits in sorted(topics.items(), key=lambda p: -len(p[1]))
    ],
)
sheet(
    "知识单元",
    ["序号", "单元", "陈述", "陈述类型", "关联证据", "作品编号"],
    [9, 14, 75, 24, 36, 39],
    units,
)
sheet(
    "证据",
    [
        "序号",
        "证据编号",
        "原文摘录",
        "来源类型",
        "作品编号",
        "研究编号",
        "材料定位",
        "模型识读文字",
        "模型观察描述",
        "核验状态",
    ],
    [9, 15, 62, 16, 39, 39, 20, 46, 68, 18],
    quotes,
)
sheet("缺口", ["序号", "作品编号", "环节或状态", "说明"], [9, 39, 24, 70], issues)
with out.open("xb") as stream:
    wb.save(stream)
check = load_workbook(out, read_only=True)
if {s.title: s.max_row for s in check} != sizes:
    raise ValueError("报告行数校验失败")
check.close()
