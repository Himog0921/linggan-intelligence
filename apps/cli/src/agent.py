"""Offline projection and evidence checks for assistant-written research."""

import hashlib
import json
import re
import sys

SCHEMA = "lgi.agent.v1"


def require(ok, why):
    if not ok:
        raise ValueError(why)


def digest(value):
    return hashlib.sha256(
        json.dumps(value, ensure_ascii=False, sort_keys=True).encode()
    ).hexdigest()


def text(value):
    return isinstance(value, str) and value.strip()


def unique(rows, key):
    require(isinstance(rows, list), "需要数组")
    result = {}
    for row in rows:
        k = row.get(key)
        require(text(k) and k not in result, f"{key} 缺失或重复")
        result[k] = row
    return result


def allowed(s):
    return text(s) and not re.search(
        r"https?://|[\w.-]+@[\w.-]+\.\w+|\d{8,}|(?:微信|加微|VX)\s*[:：]?\s*[a-z0-9_-]{5,}",
        s,
        re.I,
    )


def inputs(source, method, work, gaps):
    rows = []
    if source.get("missing"):
        gaps.append(source["missing"])
        return rows
    if method in ("comments", "signals"):
        for c in source["items"]:
            require(c["commentKey"]["workRef"] == work, "评论与作品不符")
            raw, cleaned = c.get("commentText"), c.get("researchText")
            if (
                c["studyEligibility"]["eligible"] is not True
                or not allowed(raw)
                or not allowed(cleaned)
            ):
                gaps.append("评论不可研究或需要核对")
                continue
            k = "s" + str(len(rows) + 1)
            rows.append(
                dict(
                    citationId=k,
                    targetKey=k,
                    materialKey=k,
                    sourceRef=c["sourceRef"],
                    kind="comment",
                    researchText=cleaned,
                    originalText=raw,
                    text=raw if method == "signals" else cleaned,
                )
            )
        if source.get("page", {}).get("nextCursor"):
            gaps.append("仅研究所选评论样本")
        return rows
    d = source["dossier"]
    view = d["readingView"]
    refs = view["mainBlockRefs"] + view["supplementBlockRefs"]
    title = d["note"].get("platformTitle")
    if allowed(title):
        rows.append(dict(citationId="title", kind="title", text=title))
    blocks = {}
    for m in d["materials"]:
        if m["kind"] == "image" and not m.get("blocks"):
            gaps.append("图片未提供可读文字")
        if m.get("sourceState") == "restricted" or m["kind"] == "tags":
            continue
        for b in m["blocks"]:
            if b["kind"] != "gap" and b.get("sourceRole") != "ui":
                blocks[b["ref"]] = (m, b)
    for ref in refs:
        if ref not in blocks:
            continue
        m, b = blocks[ref]
        if method == "tasks" and m["kind"] != "body":
            continue
        parts = [b.get("text")]
        if b["kind"] == "list":
            parts = b["items"]
        if b["kind"] == "dialogue":
            parts = [r["text"] for r in b["turns"]]
        if b["kind"] == "table":
            parts = [v for row in [b.get("columns", []), *b["rows"]] for v in row]
        for part in parts:
            if not allowed(part):
                gaps.append("材料需核对，已略过")
                continue
            rows.append(
                dict(
                    citationId="s" + str(len(rows) + 1),
                    sourceRef=ref,
                    kind=m["kind"],
                    speaker=b.get("speaker"),
                    contentType=b.get("contentType"),
                    text=part,
                )
            )
    if method == "tasks":
        body = [r for r in rows if r["kind"] == "body"]
        rows = [r for r in rows if r["kind"] == "title"]
        if body:
            rows.append(
                dict(
                    citationId="body",
                    kind="body",
                    text="\n".join(r["text"] for r in body),
                    sourceRefs=[r["sourceRef"] for r in body],
                )
            )
    if not any(r["kind"] != "title" for r in rows):
        gaps.append("缺少可核对的正文、图片文字或转录")
        return []
    return rows


def prepare(request):
    data = request["selection"]
    data["schema"] = SCHEMA
    data["instructions"] = request["instructions"]
    method = data["method"] = data["instructions"]["method"]
    old = request.get("reuse")
    cached = {}
    if old is not None:
        require(
            old["command"] == "research finish"
            and old["data"]["owner"] == data["owner"]
            and old["data"]["method"] == method,
            "原报告账号、领域、站点或方法不匹配",
        )
        cached = unique(old["data"]["cards"], "workRef")
    for item, source in zip(data["items"], data.pop("inputs"), strict=True):
        work = item["workRef"]
        title = item["title"] or source.get("dossier", {}).get("note", {}).get(
            "displayTitle"
        )
        if not title and source.get("items"):
            title = source["items"][0].get("workTitle")
        item["title"] = title if allowed(title) else None
        item.update(gaps=[], requestRef=None)
        if "reuse" in source:
            item.update(
                state="reused",
                card=source["reuse"],
                requestRef=source["reuse"]["requestRef"],
            )
            continue
        material = inputs(source, method, work, item["gaps"])
        revision = source.get("dossier", {}).get("materialRevision")
        item["materialRevision"] = revision
        item["fingerprint"] = digest([work, revision, material, data["instructions"]])
        card = cached.get(work)
        if not material:
            item["state"] = "blocked"
            item["gaps"].append("没有合格的可读材料")
        elif card and card.get("fingerprint") == item["fingerprint"]:
            verified = validate(item, material, method, card["answer"])
            verified["requestRef"] = card["requestRef"]
            item.update(
                state="reused", card=verified, requestRef=verified["requestRef"]
            )
        else:
            item.update(state="ready", materials=material)
    data["counts"] = counts(data)
    data["packetId"] = digest(data)
    return data


def counts(data):
    states = [r["state"] for r in data["items"]]
    return dict(
        unique=data["unique"],
        missingMetric=len(data["excluded"]),
        selected=len(states),
        **{
            s: states.count(s)
            for s in ("ready", "blocked", "reused", "succeeded", "failed")
        },
    )


def validate(item, material, method, answer):
    sources = unique(material, "citationId")
    evidence, units = [], []

    def cite(key, quote, eid):
        require(key in sources and text(quote), "缺少材料编号或引文")
        s = sources[key]
        require(
            s["text"].find(quote) >= 0
            and s["text"].find(quote) == s["text"].rfind(quote),
            f"{key} 的引用不是唯一连续原文",
        )
        evidence.append(
            dict(
                id=eid,
                quote=quote,
                sourceKind=s["kind"],
                inputCitationId=key,
                sourceRef=s.get("sourceRef", s.get("sourceRefs")),
                verification="exact_text",
            )
        )
        return eid

    def unit(statement, kind, refs):
        require(text(statement) and text(kind) and refs, "缺少陈述、类型或证据")
        units.append(
            dict(
                id=f"u{len(units) + 1}",
                statement=statement,
                assertionKind=kind,
                evidenceRefs=refs,
            )
        )

    if method == "l1":
        for eid, e in unique(answer["evidenceCandidates"], "id").items():
            cite(e["citationId"], e["quote"], eid)
        ids = {e["id"] for e in evidence}
        index = unique(answer["knowledgeUnits"], "id")
        require(
            index.get(answer["mainTopicUnitId"], {}).get("unitType") == "discussion",
            "缺少主要讨论单元",
        )
        for u in index.values():
            require(
                text(u["statement"])
                and text(u["assertionKind"])
                and text(u["unitType"])
                and u["unitType"] != "interpretation",
                "单元缺少陈述或类型",
            )
            units.append(u)
        summary = answer["summary"]
        require(text(summary["text"]), "缺少摘要")
        for u in [*units, summary]:
            refs = u["evidenceRefs"]
            require(
                isinstance(refs, list) and refs and set(refs) <= ids,
                "单元或摘要引用了未知证据",
            )
        require(
            set(summary["evidenceRefs"])
            <= {r for u in units for r in u["evidenceRefs"]},
            "摘要引用了未使用的证据",
        )
    elif method == "tasks":
        require(
            answer["outcome"] in ("tasks", "hold", "no_new")
            and text(answer["reason"])
            and (answer["outcome"] == "tasks") == bool(answer["tasks"]),
            "任务状态不匹配",
        )
        for t in answer["tasks"]:
            require(
                t["disposition"] in ("propose", "hold")
                and t["match_id"] is None
                and (t["disposition"] != "hold" or text(t["next_check"]))
                and t["limits"]
                and all(text(t[k]) for k in ("reason", "next_action", "editorial_use"))
                and all(
                    text(t["frame"][k])
                    for k in ("reader", "scene", "decision", "answer_scope")
                )
                and any(c["id"] == "body" for c in t["citations"]),
                "缺少正文、任务边界或待核对事项",
            )
            unit(
                t["frame"]["decision"],
                t["disposition"],
                [
                    cite(c["id"], c["quote"], f"e{len(evidence) + 1}")
                    for c in t["citations"]
                ],
            )
    elif method == "comments":
        targets = unique(answer["targets"], "targetKey")
        require(targets.keys() == sources.keys(), "评论答卷与样本不匹配")
        for k, t in targets.items():
            require(
                t["outcome"] in ("no_signal", "needs_context", "signals")
                and len(t["signals"]) <= 12
                and (t["outcome"] == "signals") == bool(t["signals"])
                and (t["signals"] or text(t["reason"])),
                "评论状态或原因不完整",
            )
            for s in t["signals"]:
                require(
                    s["kind"]
                    in "problem need question solution experience belief emotion context quote".split(),
                    "未知信号",
                )
                unit(
                    s["statement"],
                    s["kind"],
                    [cite(k, s["evidence"], f"e{len(evidence) + 1}")],
                )
    else:
        for o in answer["observations"]:
            task = o["task"]
            require(
                o["limits"]
                and (
                    task is None
                    or (
                        text(o["editorialUse"])
                        and all(
                            text(task[k])
                            for k in (
                                "actor",
                                "situation",
                                "decision",
                                "nextAction",
                                "answerBoundary",
                            )
                        )
                    )
                ),
                "缺少读者任务边界",
            )
            unit(
                task["decision"] if task else o["quote"],
                "读者问题" if task else "原话",
                [cite(o["materialKey"], o["quote"], f"e{len(evidence) + 1}")],
            )
    if method != "l1":
        summary = dict(
            text="；".join(u["statement"] for u in units)
            or answer.get("reason", "本次未形成可引用的单元")
        )
    return dict(
        workRef=item["workRef"],
        requestRef=item["requestId"],
        origin="user_agent",
        fingerprint=item["fingerprint"],
        answer=answer,
        sourceChanged=False,
        core=dict(summary=summary, knowledgeUnits=units),
        evidence=evidence,
    )


def finish(request):
    p = request["packet"]
    pid = p.pop("packetId")
    require(p["schema"] == SCHEMA and digest(p) == pid, "材料包已改变，请重新准备")
    response = request["answers"]
    answers = {}
    if response is not None:
        require(response["packetId"] == pid, "答卷对应另一份材料包")
        answers = unique(response["answers"], "workRef")
    require(
        answers.keys() <= {r["workRef"] for r in p["items"] if r["state"] == "ready"},
        "答卷超出本次待研究范围",
    )
    cards, issues = [], []
    for item in p["items"]:
        work = item["workRef"]
        material = item.pop("materials", None)
        if item["state"] == "reused":
            cards.append(item.pop("card"))
        elif work in answers:
            try:
                card = validate(item, material, p["method"], answers[work]["result"])
                cards.append(card)
                item.update(state="succeeded", requestRef=card["requestRef"])
            except (KeyError, TypeError, AttributeError, ValueError) as e:
                reason = str(e) if isinstance(e, ValueError) else "请按提示词补齐字段"
                issues.append(dict(workRef=work, issue=reason))
                item["state"] = "failed"
                item["gaps"].append(reason)
    p.pop("instructions")
    remaining = [r["workRef"] for r in p["items"] if r["state"] in ("ready", "failed")]
    p.update(
        packetId=pid,
        counts=counts(p),
        cards=cards,
        issues=issues,
        remaining=remaining,
        scope="本机研究快照，按制包时的材料核对，不代表站内新研究或当前最新版本",
    )
    p["counts"]["readableCards"] = len(cards)
    status = "succeeded" if cards and len(cards) == len(p["items"]) else "partial"
    return dict(
        schemaVersion="lgi.v1", command="research finish", data=p, status=status
    )


try:
    payload = json.load(sys.stdin)
    print(
        json.dumps(
            prepare(payload) if "selection" in payload else finish(payload),
            ensure_ascii=False,
        )
    )
except (ValueError, TypeError, AttributeError, KeyError) as exc:
    print(
        json.dumps(
            {
                "error": str(exc)
                if isinstance(exc, ValueError)
                else "研究文件字段不完整，请核对版本和格式"
            }
        )
    )
