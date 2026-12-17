"""Build a deterministic evidence index and aggregate assistant-coded reader needs."""

import hashlib
import json
import os
import sys
from pathlib import Path

SCHEMA = "lgi.insights.v1"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def text(value):
    return isinstance(value, str) and value.strip()


def digest(sample):
    payload = json.dumps(sample, ensure_ascii=False, sort_keys=True).encode()
    return hashlib.sha256(payload).hexdigest()


def indexed(rows, key):
    result = {}
    for row in rows:
        k = row.get(key)
        require(text(k) and k not in result, f"材料中的 {key} 缺失或重复")
        result[k] = row
    return result


def prepare(report):
    data = report["data"]
    require(
        report["status"] in ("succeeded", "partial", "waiting")
        and text(data["domain"]),
        "需要有效的批量研究回执",
    )
    items = indexed(data["items"], "workRef")
    cards = indexed(data["cards"], "workRef")
    require(
        cards.keys() <= items.keys() and len(items) == data["counts"]["selected"],
        "研究卡与选篇范围不符",
    )
    gaps = []
    works = []
    citations = {}
    for skip in data["excluded"]:
        gaps.append({"workRef": skip["workRef"], "reason": "排序指标未知，未参排"})
    for no, (work, item) in enumerate(items.items(), 1):
        card = cards.get(work)

        def gap(reason, no=no, work=work):
            gaps.append({"no": no, "workRef": work, "reason": reason})

        if item["state"] not in ("succeeded", "reused"):
            gap("研究未完整完成，状态 " + item["state"])
            continue
        if not card:
            gap("本次研究卡不可读")
            continue
        require(
            text(item["requestRef"]) and card["requestRef"] == item["requestRef"],
            "研究编号与原计划不符",
        )
        if card.get("sourceChanged") is not False:
            gap("材料已变化或无法确认")
            continue
        core = card["core"]
        ev = indexed(card.get("evidence") or [], "id")
        units = indexed(core.get("knowledgeUnits") or [], "id")
        start = len(citations)
        for uid, unit in units.items():
            refs = unit.get("evidenceRefs")
            if (
                not text(unit.get("statement"))
                or not isinstance(refs, list)
                or not refs
            ):
                gap(f"{uid} 缺少陈述或证据引用")
                continue
            for eid in refs:
                e = ev.get(eid)
                if not e or not any(
                    text(e.get(k)) for k in ("quote", "observation", "modelQuote")
                ):
                    gap(f"{uid} 的 {eid} 没有可核对内容")
                    continue
                key = f"{no}/{uid}/{eid}"
                citations[key] = {
                    "no": no,
                    "unit": uid,
                    "statement": unit["statement"],
                    "assertion": unit.get("assertionKind"),
                    "evidence": eid,
                    **{
                        k: e.get(k)
                        for k in (
                            "quote",
                            "observation",
                            "modelQuote",
                            "inputCitationId",
                            "verification",
                        )
                    },
                }
        if len(citations) == start:
            gap("无可用证据")
            continue
        works.append(
            {
                "no": no,
                "workRef": work,
                "requestRef": item["requestRef"],
                "title": item.get("title"),
                "summary": (core.get("summary") or {}).get("text"),
            }
        )
    sample = {
        "schema": SCHEMA,
        "domain": data["domain"],
        "selected": len(items),
        "status": report["status"],
        "works": works,
        "citations": citations,
        "gaps": gaps,
    }
    return {"sampleId": digest(sample), **sample}


def strings(row, *keys):
    for key in keys:
        require(text(row.get(key)), f"请填写 {key}")
    return {k: row[k].strip() for k in keys}


def build(sample, analysis, top):
    sample_id = sample["sampleId"]
    require(
        sample["schema"] == SCHEMA
        and sample_id == digest({k: v for k, v in sample.items() if k != "sampleId"}),
        "材料已改动，请重新准备",
    )
    require(sample_id == analysis.get("sampleId"), "归纳稿属于另一份材料")
    notes = sample["citations"]
    groups = []
    titles = set()
    labels = set()
    rows = analysis["needs"]
    require(isinstance(rows, list), "needs 必须为数组")
    if not rows:
        require(text(analysis.get("reason")), "无需求时请在 reason 说明原因")
    for n, row in enumerate(rows, 1):
        group = strings(row, "need", "audience", "boundary")
        require(group["need"] not in labels, "相同需求请合并")
        labels.add(group["need"])
        for key in ("support", "counter"):
            refs = row.get(key)
            require(
                isinstance(refs, list) and all(text(ref) for ref in refs),
                f"第 {n} 组的 {key} 应为引用列表",
            )
            for ref in refs:
                require(ref in notes, f"第 {n} 组未找到匹配的作品、单元和证据 {ref}")
            group[key] = list(dict.fromkeys(refs))
        require(group["support"], "每组至少需要一个支持引用")
        support_ids = {(notes[k]["no"], notes[k]["evidence"]) for k in group["support"]}
        counter_ids = {(notes[k]["no"], notes[k]["evidence"]) for k in group["counter"]}
        require(support_ids.isdisjoint(counter_ids), "同一原始证据不能同时支持和反驳")
        works = sorted({notes[k]["no"] for k in group["support"]})
        multi = len(works) >= 2
        group.update(id=f"N{n}", works=works, kind="跨篇需求" if multi else "单篇线索")
        idea = row.get("opportunity")
        if idea is not None:
            require(multi, "单篇线索须留待补证，不能推荐选题")
            group["opportunity"] = strings(idea, "covered", "gap", "angle", "test")
            topic = idea.get("topic")
            if topic is not None:
                candidate = strings(topic, "title", "format", "why")
                outline = topic["outline"]
                require(
                    isinstance(outline, list)
                    and len(outline) >= 2
                    and all(text(x) for x in outline),
                    "选题提纲至少需要两项",
                )
                require(candidate["title"] not in titles, "请合并同名选题")
                titles.add(candidate["title"])
                group["opportunity"]["topic"] = {**candidate, "outline": outline}
        groups.append(group)
    # Prioritise independent coverage within each review tier. Ties keep editorial order.
    ideas = [g for g in groups if "opportunity" in g]
    ranked = sorted(
        (g for g in ideas if "topic" in g["opportunity"]),
        key=lambda g: (bool(g["counter"]), -len(g["works"])),
    )
    topics = [
        {
            "rank": i,
            "needId": g["id"],
            "works": len(g["works"]),
            "review": "先核对反例" if g["counter"] else "待验证",
            **g["opportunity"]["topic"],
        }
        for i, g in enumerate(ranked[:top], 1)
    ]
    cited = {
        notes[ref]["no"]
        for group in groups
        for key in ("support", "counter")
        for ref in group[key]
    }
    clusters = sum(len(g["works"]) >= 2 for g in groups)
    return {
        "needs": groups,
        "uncited": [w["no"] for w in sample["works"] if w["no"] not in cited],
        "topics": topics,
        "reason": analysis.get("reason") if not rows else None,
        "counts": {
            "clusters": clusters,
            "signals": len(groups) - clusters,
            "cited": len(cited),
            "opportunities": len(ideas),
            "candidates": len(ranked),
            "recommended": len(topics),
        },
    }


def run(render):
    os.umask(0o077)
    args = json.load(sys.stdin)
    out = Path(sys.argv[1]) if sys.argv[1] else None
    preparing = args["mode"] == "prepare"
    sample = prepare(args["report"]) if preparing else args["sample"]
    require(
        not args["domain"] or sample["domain"] == args["domain"],
        "本地材料与指定的领域名称不符",
    )
    result = (
        {"counts": {}} if preparing else build(sample, args["analysis"], args["top"])
    )
    n = len(sample["works"])
    result["counts"].update(
        eligible=n,
        selected=sample["selected"],
        gaps=len(sample["gaps"]),
        links=len(sample["citations"]),
    )
    result.update(
        domain=sample["domain"],
        sampleId=sample["sampleId"],
        gaps=sample["gaps"],
        sourceStatus=sample["status"],
    )
    if n < 2 and not result.get("reason"):
        result["reason"] = "可用作品少于两篇，只保留单篇线索或缺口"
    status = (
        "partial"
        if n < 2
        or sample["status"] != "succeeded"
        or any("no" in g for g in sample["gaps"])
        else "succeeded"
    )
    if out:
        if preparing:
            with out.open("x", encoding="utf-8") as stream:
                json.dump(sample, stream, ensure_ascii=False, indent=2)
        else:
            render(sample, result, out)
        result["out"] = str(out)
    return {"status": status, "data": result}


def main(render):
    try:
        value = run(render)
    except (OSError, ValueError, KeyError, AttributeError, TypeError) as error:
        message = (
            str(error)
            if type(error) is ValueError
            else "请核对输入结构、文件格式与输出路径"
        )
        value = {"status": "invalid", "data": {"message": message}}
    print(json.dumps(value, ensure_ascii=False))
