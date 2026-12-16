"""Read lgi's versioned JSON envelope. The CLI owns login and credentials."""

import json
import os
import shutil
import subprocess
from pathlib import Path


class Problem(Exception):
    def __init__(self, message, status="unknown"):
        self.status = status
        super().__init__(message)


def call(*args, expect=("succeeded",)):
    exe = os.environ.get("LGI_BIN") or shutil.which("lgi") or Path.home() / ".local/bin/lgi"
    try:
        proc = subprocess.run(
            [exe, "--json", *args],
            stdin=subprocess.DEVNULL,
            check=False,
            capture_output=True,
            text=True,
            timeout=150,
        )
        envelope = json.loads(proc.stdout)
    except (OSError, subprocess.TimeoutExpired, ValueError) as error:
        raise Problem("未取得有效回执，请核对客户端与原请求") from error
    if not isinstance(envelope, dict) or envelope.get("schemaVersion") != "lgi.v1":
        raise Problem("回执版本无法核对")
    state, data = envelope.get("status"), envelope.get("data")
    if proc.returncode or state not in expect or not isinstance(data, dict):
        raise Problem(f"{args[0]} 返回 {state or '未知状态'}，请核对权限或原回执", state)
    return data


def scope(domain, required=()):
    profile = call("whoami")
    matches = [d for d in profile["researchDomains"] if domain in (d["domainRef"], d["name"])]
    if len(matches) != 1:
        raise Problem("未找到唯一的已授权研究领域，请检查 whoami 和领域编号", "forbidden")
    capabilities = {x["command"] for x in call("capabilities")["commands"]}
    if not set(required) <= capabilities:
        raise Problem("当前客户端缺少所需命令，请更新团队版 CLI 和技能")
    owner = {
        "memberRef": profile["member"]["ref"],
        "server": profile["server"],
        "domainRef": matches[0]["domainRef"],
    }
    role = profile["member"]["role"]
    can_batch = role == "admin" or matches[0].get("keywordBatch") is True
    return owner, role, capabilities, can_batch


def load_batch(path):
    v = json.loads(path.read_text(encoding="utf-8"))
    if v.get("schema") != "lgi.keyword-plan.v1" or not v.get("items"):
        raise Problem("文件不是关键词调研计划")
    return v


def run_state(row):
    intent = row.get("control_intent")
    if intent in ("paused", "stopped"):
        return {"paused": "已暂停", "stopped": "已停止"}[intent]
    if row.get("phase") == "blocked":
        return "受阻"
    if row.get("ended") is True:
        if row.get("needs_attention") is None:
            return "已结束，缺口待核对"
        return "已结束，有缺口" if row["needs_attention"] else "已结束"
    if row.get("ended") is False:
        return "领域暂停" if row.get("domain_status") == "paused" else "进行中"
    return "未知"
