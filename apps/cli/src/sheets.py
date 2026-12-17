"""Shared Excel renderer. Cell content from notes is always literal text."""

import json

from openpyxl import Workbook, load_workbook
from openpyxl.cell.cell import ILLEGAL_CHARACTERS_RE
from openpyxl.styles import Alignment, Font, PatternFill
from openpyxl.utils import get_column_letter

wb = Workbook()
wb.remove(wb.active)
sizes = {}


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
            29
            if i == 1
            else (
                105
                if name
                in {
                    "研究卡",
                    "样本作品",
                    "内容机会",
                    "引用证据",
                    "需求聚类",
                    "选题推荐",
                }
                else 55
            )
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


def save(out):
    with out.open("xb") as stream:
        wb.save(stream)
    check = load_workbook(out, read_only=True)
    if {s.title: s.max_row for s in check} != sizes:
        raise ValueError("报告行数校验失败")
    check.close()
