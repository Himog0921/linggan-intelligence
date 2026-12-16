"""Produce a read-only workbook from exact runs, explicit works, or library queries."""

import argparse
import json
import os
import sys
from collections import defaultdict
from datetime import datetime
from pathlib import Path
from urllib.parse import urlsplit

try:
    from openpyxl import Workbook, load_workbook
    from openpyxl.cell.cell import ILLEGAL_CHARACTERS_RE
    from openpyxl.styles import Alignment, Font, PatternFill
    from openpyxl.utils import get_column_letter
except ImportError:
    sys.exit("需要 openpyxl 3.1，请使用带此依赖的 Python。")

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "lgi-shared/scripts"))
from lgi_client import Problem, call, load_batch, run_state, scope


def evidence(domain, term, limit):
    cursor, count = None, 0
    while True:
        args = ["works", "find", "--domain", domain]
        if cursor:
            args.extend(["--cursor", cursor])
        data = call(*args, "--", term)
        for item in data["items"]:
            display = item.get("display") or {}
            yield (
                item["identity"]["publicRef"],
                display.get("title"),
                None,
                display.get("creatorDisplayName"),
                None,
            )
            count += 1
            if limit and count >= limit:
                return
        # A scan-limited page can be empty even when later pages contain matches.
        nxt = data.get("cursor")
        if not nxt:
            if data.get("truncated") or data.get("scanLimited"):
                raise Problem("证据库扫描受限，未取得下一页游标")
            return
        if cursor == nxt:
            raise Problem("证据库游标未前进")
        cursor = nxt


def library(domain, term, limit):
    cursor, count = None, 0
    while True:
        size = min(20, limit - count) if limit else 20
        args = ["search", "--domain", domain, "--type", "works", "--limit", str(size)]
        if cursor:
            args.extend(["--cursor", cursor])
        data = call(*args, "--", term)["works"]
        if data.get("domainRef") != domain:
            raise Problem("库内作品领域不符")
        for row in data["items"]:
            yield row["workRef"], row.get("displayTitle"), None, None, None
            count += 1
            if limit and count >= limit:
                return
        info = data["page"]
        if info.get("hasMore") is False:
            return
        if not data["items"] or not info.get("nextCursor") or info["nextCursor"] == cursor:
            raise Problem("检索分页不完整")
        cursor = info["nextCursor"]


def run_members(domain, ref):
    page, count = 1, 0
    while True:
        data = call("keywords", "works", ref, "--domain", domain, "--page", str(page))
        for row in data["items"]:
            yield (
                row["publicRef"],
                row.get("title"),
                row.get("ordinal"),
                row.get("creator"),
                row.get("gapReason"),
            )
            count += 1
        if count >= data["total"]:
            return
        if not data["items"]:
            raise Problem("任务分页不完整")
        page += 1


def text_blocks(dossier):
    parts = []
    for unit in dossier["materials"]:
        if unit["kind"] == "body":
            parts.extend(block["text"] for block in unit["blocks"] if block.get("text"))
    return "\n".join(parts) or None


def note_link(raw):
    if not raw:
        return None
    url = urlsplit(raw)
    if url.scheme == "https" and url.hostname and url.hostname.endswith(".xiaohongshu.com"):
        return "https://" + url.hostname + url.path
    return None


def study(ref, opts):
    data = call("l1", "show", ref, *opts)
    if data["workRef"] != ref:
        raise Problem("研究与作品不匹配")
    a = data.get("analysis")
    if not a:
        return [ref, "未返回研究卡"]
    card = (a.get("result") or {}).get("card") or {}
    core = card.get("core") or {}
    units, evidence = core.get("knowledgeUnits"), card.get("evidence")
    return [
        ref,
        a.get("state"),
        (core.get("summary") or {}).get("text"),
        len(units) if isinstance(units, list) else None,
        len(evidence) if isinstance(evidence, list) else None,
        a.get("sourceChanged"),
        a.get("requestRef"),
    ]


def detail(ref, title, author, terms, opts, metadata, gaps):
    try:
        dossier = call("works", "dossier", ref, *opts)["dossier"]
        if dossier["workRef"] != ref:
            raise Problem("底稿编号不符")
    except Problem as error:
        gaps.append([None, ref, "作品底稿", str(error)])
        return [ref, title, "、".join(terms), author]
    note = dossier["note"]
    inv = dossier["coverage"]["imageInventory"]
    meta = {}
    if metadata:
        try:
            read = call("works", "metadata", ref, *opts, "--as-of", dossier["asOf"])
            if read["workRef"] != ref:
                raise Problem("元数据编号不符")
            meta = read["metadata"]
        except Problem as error:
            gaps.append([None, ref, "作者与互动", str(error)])
    pub = meta.get("publication") or {}
    interaction = meta.get("interaction") or {}
    counts = [
        (interaction.get(k) or {}).get("value") for k in ("likes", "collects", "comments", "shares")
    ]
    if meta and None in counts:
        gaps.append([None, ref, "互动数据", "部分指标未知，保留空白"])
    body = text_blocks(dossier)
    if body and len(body) > 32767:
        gaps.append([None, ref, "正文", "超过单元格上限，正文截断，请查原底稿"])
    if inv.get("missingPages"):
        gaps.append([None, ref, "图片", "有缺失图片，请核对研究底稿"])
    return [
        ref,
        note.get("displayTitle") or title,
        "、".join(terms),
        (meta.get("author") or {}).get("displayName") or author,
        pub.get("publishedAt") or pub.get("localDate") or pub.get("sourceText"),
        *counts,
        inv.get("expectedPages"),
        inv.get("processedPages"),
        note_link(note.get("sourceUrl")),
        note.get("externalId"),
        dossier.get("asOf"),
        body,
    ]


def sheet(wb, name, columns, widths, rows):
    ws = wb.create_sheet(name)
    ws.freeze_panes = "B2"
    ws.sheet_view.showGridLines = False
    for col, width in enumerate(widths, 1):
        ws.column_dimensions[get_column_letter(col)].width = width
    for i, row in enumerate([columns, *rows], 1):
        ws.row_dimensions[i].height = 30 if i == 1 else 43
        for j, v in enumerate(row, 1):
            if isinstance(v, str):
                v = ILLEGAL_CHARACTERS_RE.sub("", v)
            cell = ws.cell(i, j, v)
            if isinstance(v, str):
                cell.data_type = "s"
            cell.alignment = Alignment(vertical="center", wrap_text=True)
            cell.font = Font(
                name="Microsoft YaHei", size=10, bold=i == 1, color="FFFFFF" if i == 1 else "203248"
            )
            cell.fill = PatternFill(
                "solid", fgColor="163B51" if i == 1 else ("ECF4F5" if i % 2 == 0 else "FFFFFF")
            )
    ws.auto_filter.ref = ws.dimensions


def export(args):
    if args.out.exists() or args.out.suffix.lower() != ".xlsx":
        raise Problem("请指定一个尚不存在的 .xlsx 文件")
    batch = load_batch(args.batch) if args.batch else None
    if batch and args.domain and args.domain != batch["domain"]:
        raise Problem("请核对批次领域")
    domain = batch["domain"] if batch else args.domain
    if not domain:
        raise Problem("请指定领域")
    via_run = bool(batch or args.run)
    owner, role, caps, can_batch = scope(domain, ["keywords status", "keywords works"] if via_run else [])
    if via_run and (not can_batch or (batch and batch.get("owner", owner) != owner)):
        raise Problem("请核对原批次账号、站点、领域与关键词采集权限")
    d = owner["domainRef"]
    opts = ["--domain", d]
    gaps, summary, relations, details, studies = [], [], [], [], []
    ids = {}
    terms = defaultdict(list)
    if batch:
        sources = [(i["keyword"], i.get("runRef")) for i in batch["items"]]
    elif args.run:
        sources = [(None, r) for r in dict.fromkeys(args.run)]
    elif args.keyword:
        sources = [(t, None) for t in dict.fromkeys(args.keyword)]
    else:
        sources = [("指定作品", None)]
    for term, run in sources:
        seen = set()
        state, kind = "读取完成", "库内检索"
        limit = args.limit
        ranking = None
        try:
            if via_run:
                kind = "采集任务"
                if not run:
                    raise Problem("没有任务编号，未提交或回执待核对")
                progress = call("keywords", "status", run, *opts)
                if batch and (
                    progress["source_kind"] != "temporary_keyword" or progress["name"] != term
                ):
                    raise Problem("任务和计划中的关键词不符")
                term = term or progress["name"]
                limit = progress.get("work_limit")
                ranking = progress.get("ranking")
                state = run_state(progress)
                if state != "已结束":
                    gaps.append([term, run, "任务进度", state])
                rows = run_members(d, run)
            elif args.work:
                kind = "指定作品"
                rows = [(ref, None, None, None, None) for ref in args.work]
            else:
                if role == "admin" and "works find" in caps:
                    kind = "证据库检索"
                    rows = evidence(d, term, args.limit)
                else:
                    kind = "评论研究目录"
                    gaps.append(
                        [
                            term,
                            None,
                            "检索范围",
                            "当前权限或版本仅能检索有合格评论的作品标题，可能遗漏无评论笔记",
                        ]
                    )
                    rows = library(d, term, args.limit)
            for ref, title, ordinal, creator, gap in rows:
                if ref in seen:
                    continue
                seen.add(ref)
                ids.setdefault(ref, (title, creator))
                if term not in terms[ref]:
                    terms[ref].append(term)
                relations.append([term, ref, kind, run, ordinal, gap])
                if gap:
                    gaps.append([term, ref, "任务作品", gap])
            count = len(seen)
        except Problem as error:
            if error.status == "forbidden":
                raise
            gaps.append([term, run, kind, str(error)])
            state, count = "未完整读取", len(seen) or None
        summary.append(
            [
                term,
                kind,
                count,
                state,
                run,
                domain,
                limit,
                ranking,
                datetime.now().astimezone().isoformat(timespec="seconds"),
            ]
        )
    metadata = (role == "admin" or (via_run and can_batch)) and "works metadata" in caps
    if not metadata and ids:
        gaps.append([None, None, "元数据", "当前账号或客户端不支持补读作者、发布日期和互动数"])
    for ref, (title, creator) in ids.items():
        details.append(detail(ref, title, creator, terms[ref], opts, metadata, gaps))
        if args.l1:
            try:
                row = study(ref, opts)
                studies.append(row)
                if row[1] != "succeeded" or len(row) < 3 or not row[2]:
                    gaps.append([None, ref, "已有 L1", row[1] or "状态未返回"])
            except Problem as error:
                gaps.append([None, ref, "已有 L1", str(error)])
    wb = Workbook()
    wb.remove(wb.active)
    sheet(
        wb,
        "关键词汇总",
        [
            "关键词或任务",
            "来源",
            "已读唯一作品",
            "状态",
            "任务编号",
            "领域",
            "本次上限",
            "任务排序",
            "导出时间",
        ],
        [26, 16, 18, 22, 40, 22, 16, 22, 32],
        summary,
    )
    sheet(
        wb,
        "笔记明细",
        [
            "作品编号",
            "标题",
            "来源词或任务",
            "作者",
            "发布时间",
            "点赞",
            "收藏",
            "评论",
            "分享",
            "图片数",
            "已处理图",
            "笔记链接（去签名）",
            "平台笔记编号",
            "底稿时点",
            "正文",
        ],
        [40, 40, 26, 22, 26, 12, 12, 12, 12, 12, 14, 46, 29, 30, 66],
        details,
    )
    sheet(
        wb,
        "命中关系",
        ["关键词或任务", "作品编号", "来源", "采集任务编号", "任务内序号", "作品缺口"],
        [26, 40, 16, 40, 16, 34],
        relations,
    )
    sheet(
        wb,
        "已有L1",
        [
            "作品编号",
            "状态" if args.l1 else "本次未请求读取",
            "摘要",
            "知识单元数",
            "证据数",
            "来源已变化",
            "研究请求编号",
        ],
        [40, 24, 68, 16, 12, 16, 40],
        studies,
    )
    sheet(wb, "缺口", ["关键词", "作品或任务编号", "环节", "说明"], [25, 40, 19, 56], gaps)
    with args.out.open("xb") as stream:
        wb.save(stream)
    check = load_workbook(args.out, read_only=True)
    try:
        if [s.max_row - 1 for s in check] != list(
            map(len, [summary, details, relations, studies, gaps])
        ):
            raise Problem("导出行数校验失败")
    finally:
        check.close()
    return {
        "status": "partial" if gaps else "succeeded",
        "file": str(args.out.resolve()),
        "works": len(details),
        "relations": len(relations),
        "studyRows": len(studies),
        "issues": len(gaps),
    }


def main():
    os.umask(0o077)
    p = argparse.ArgumentParser(description="只读导出，不触发新采集、L1 或登记")
    p.add_argument("--domain")
    g = p.add_mutually_exclusive_group(required=True)
    g.add_argument("--batch", type=Path)
    for arg in ("--keyword", "--run", "--work"):
        g.add_argument(arg, action="append")
    p.add_argument("--out", required=True, type=Path)
    p.add_argument("--limit", type=int, help="仅用于库内检索，每词最多读取多少篇")
    p.add_argument("--l1", action="store_true", help="只读已有研究")
    args = p.parse_args()
    if args.keyword and any(not t.strip() for t in args.keyword):
        p.error("请输入非空关键词")
    if args.limit is not None and (not args.keyword or args.limit < 1):
        p.error("仅库内检索可以指定正整数上限")
    try:
        receipt = export(args)
    except (Problem, KeyError, ValueError, TypeError, OSError) as exc:
        p.error(str(exc))
    print(json.dumps(receipt, ensure_ascii=False))
    return 6 if receipt["issues"] else 0


if __name__ == "__main__":
    sys.exit(main())
