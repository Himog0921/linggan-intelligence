"""One temporary search per keyword. Persist identities before the first submission."""

import argparse
import csv
import json
import os
import sys
import uuid
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "lgi-shared/scripts"))
from lgi_client import Problem, call, load_batch, run_state, scope

SORT = ("comprehensive", "latest", "most-liked", "most-collected", "most-commented")
COMMENTS = ("none", "sample-30", "all-public")


def read_terms(path):
    suffix = path.suffix.lower()
    if suffix == ".txt":
        return path.read_text(encoding="utf-8-sig").splitlines()
    if suffix == ".csv":
        with path.open(encoding="utf-8-sig", newline="") as f:
            rows = list(csv.reader(f))
    elif suffix == ".xlsx":
        try:
            from openpyxl import load_workbook
        except ImportError:
            raise Problem("读取 Excel 需要 openpyxl，亦可使用 CSV 或 TXT") from None
        wb = load_workbook(path, read_only=True, data_only=False)
        try:
            rows = list(wb.worksheets[0].values)
        finally:
            wb.close()
    else:
        raise Problem("支持 TXT、CSV 或 XLSX")
    headers = [str(c).strip().lower() for c in rows[0]] if rows else []
    cols = [i for i, c in enumerate(headers) if c in ("关键词", "keyword")]
    if len(cols) != 1:
        raise Problem("需要唯一的「关键词」或 keyword 列")
    col = cols[0]
    values = [r[col] for r in rows[1:] if len(r) > col and r[col] is not None]
    if suffix == ".xlsx" and any(str(x).startswith("=") for x in values):
        raise Problem("关键词列含公式，请先粘贴为文本")
    return values


def validate(batch):
    if not isinstance(batch["domain"], str) or not batch["domain"].strip():
        raise Problem("需要明确领域")
    if batch["sort"] not in SORT or batch["comments"] not in COMMENTS or not 1 <= batch["limit"] <= 200:
        raise Problem("检查排序、评论模式和每词上限（1–200）")
    items = batch["items"]
    if not items or any(not i["keyword"].strip() or len(i["keyword"]) > 80 for i in items):
        raise Problem("需要非空词表，每词不超过 80 个字符")
    if len({uuid.UUID(i["requestId"]) for i in items}) != len(items):
        raise Problem("重复的采集请求编号")


def save(path, batch, new=False):
    if new:
        with path.open("x", encoding="utf-8") as out:
            json.dump(batch, out, ensure_ascii=False, indent=2)
    else:
        temp = path.with_suffix(path.suffix + ".tmp")
        temp.write_text(json.dumps(batch, ensure_ascii=False, indent=2), encoding="utf-8")
        temp.replace(path)


def plan(args):
    raw = list(args.keyword)
    if args.file:
        raw.extend(read_terms(args.file))
    words = [str(x).strip() for x in raw if str(x).strip()]
    batch = {
        "schema": "lgi.keyword-plan.v1",
        "domain": args.domain.strip(),
        "sort": args.sort,
        "comments": args.comments,
        "limit": args.limit,
        "items": [
            {"keyword": k, "requestId": str(uuid.uuid4()), "state": "待提交"}
            for k in dict.fromkeys(words)
        ],
    }
    validate(batch)
    save(args.out, batch, new=True)
    return {
        "status": "preview",
        "file": str(args.out.resolve()),
        "domain": batch["domain"],
        "keywords": list(dict.fromkeys(words)),
        "duplicates": len(words) - len(batch["items"]),
        "perKeyword": args.limit,
        "maxPositions": args.limit * len(batch["items"]),
        "sort": args.sort,
        "comments": args.comments,
        "submitted": False,
    }


def update(path, submit):
    b = load_batch(path)
    validate(b)
    owner, _, _, can_batch = scope(b["domain"], ["keywords collect", "keywords receipt", "keywords status"])
    if not can_batch or b.get("owner", owner) != owner:
        raise Problem("请核对原批次账号、站点、领域与关键词采集权限", "forbidden")
    if submit:
        b["owner"] = owner
        save(path, b)
    opts = ["--domain", owner["domainRef"]]
    for item in b["items"]:
        key = item["requestId"]
        try:
            if not item.get("runRef"):
                if item["state"] == "待提交":
                    if not submit:
                        continue
                    cmd = [
                        "keywords",
                        "collect",
                        "--limit",
                        str(b["limit"]),
                        "--sort",
                        b["sort"],
                        "--comments",
                        b["comments"],
                        "--request-id",
                        key,
                        *opts,
                    ]
                    # A value starting with a dash belongs to the keyword, not to the CLI.
                    call(*cmd, "--dry-run", "--", item["keyword"], expect=("preview",))
                    item["state"] = "待核对回执"
                    save(path, b)
                    result = call(*cmd, "--apply", "--", item["keyword"], expect=("accepted",))
                else:
                    result = call("keywords", "receipt", key, *opts, expect=("accepted",))
                item["runRef"] = result["runRef"]
                item["state"] = "已受理"
                save(path, b)
            row = call("keywords", "status", item["runRef"], *opts)
            item["state"] = run_state(row)
            item["progress"] = {
                k: row.get(k)
                for k in ("selected_works", "available_details", "reused_details", "gap_works")
            }
            item.pop("issue", None)
        except Problem as problem:
            item["issue"] = str(problem)
            save(path, b)
            if submit or problem.status == "forbidden":
                break
        save(path, b)
    items = b["items"]
    if any(i.get("issue") or i["state"] not in ("进行中", "已受理", "已结束") for i in items):
        state = "partial"
    elif all(i["state"] == "已结束" for i in items):
        state = "succeeded"
    else:
        state = "waiting"
    return {"status": state, "file": str(path.resolve()), "items": items}


def main():
    os.umask(0o077)
    parser = argparse.ArgumentParser(description="关键词调研计划、提交与接续。只用 plan 不访问服务。")
    sub = parser.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("plan", help="仅生成本地计划")
    p.add_argument("--domain", required=True)
    p.add_argument("--keyword", action="append", default=[])
    p.add_argument("--file", type=Path)
    p.add_argument("--out", required=True, type=Path)
    p.add_argument("--limit", required=True, type=int)
    p.add_argument("--sort", choices=SORT, default=SORT[0])
    p.add_argument("--comments", choices=COMMENTS, default="none")
    for name in ("status", "submit"):
        s = sub.add_parser(name, help="仅查询原回执" if name == "status" else "按计划提交未发送的词")
        s.add_argument("--batch", type=Path, required=True)
        if name == "submit":
            s.add_argument("--apply", action="store_true", required=True)
    args = parser.parse_args()
    try:
        receipt = plan(args) if args.cmd == "plan" else update(args.batch, args.cmd == "submit")
    except (Problem, OSError, KeyError, TypeError, ValueError) as exc:
        parser.error(str(exc))
    print(json.dumps(receipt, ensure_ascii=False))
    return {"partial": 6, "waiting": 7}.get(receipt["status"], 0)


if __name__ == "__main__":
    sys.exit(main())
