"""Run after cargo build -p lgi. Uses only a disposable HOME and a loopback fixture."""

import json
import os
import subprocess
import sys
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit
from uuid import uuid4

from openpyxl import Workbook, load_workbook

BIN = Path(os.getenv("LGI_BIN", Path(__file__).resolve().parents[3] / "target/debug/lgi")).resolve()
D, A, B, TARGET = [str(uuid4()) for _ in range(4)]


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, body, code=200):
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(json.dumps(body).encode())

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.writes.append((self.path, body))
        if self.path == "/api/collection/commands/archive":
            return self.reply(
                {"action": "archive", "requestRef": body["requestRef"], "outcome": "applied"}
            )
        if self.path != self.server.endpoint:
            return self.reply({}, 403)
        run = str(uuid4())
        self.server.runs[run] = body
        if self.server.lost:
            self.server.lost = False
            return self.reply({"code": "unconfirmed"}, 503)
        return self.reply({"domainRef": D, "runRef": run})

    def do_GET(self):
        u = urlsplit(self.path)
        p, q = u.path, parse_qs(u.query)
        self.server.reads.append(p)
        domain = {"domainRef": D, "name": "示例", "keywordBatch": self.server.batch}
        if p in ("/api/local/auth/session", "/api/local/auth/cli"):
            return self.reply(
                {"member": {"role": self.server.role, "ref": A}, "researchDomains": [domain]}
            )
        if p == "/api/local/ops/creation/domains":
            return self.reply({"items": [domain]})
        if p == "/api/local/note-jobs":
            return self.reply({"query": q, "items": []})
        if p.endswith("/context"):
            return self.reply({"epoch": "demo"})
        if p.endswith("/target/" + TARGET):
            return self.reply(
                {"target": {"targetRef": TARGET, "kind": "keyword"}, "relationRole": "primary"}
            )
        if p.startswith(self.server.endpoint + "/") and self.server.role != "admin":
            if q.get("domainRef") != [D]:
                return self.reply({}, 403)
            p = p.replace(self.server.endpoint, "/api/collection/runs")
        if "/runs/requests/" in p:
            for key, v in self.server.runs.items():
                if p.endswith(v["idempotencyKey"]):
                    return self.reply({"runRef": key, "domainRef": D})
        if "/runs/" in p:
            r = p.split("/")[4]
            if p.endswith("/works"):
                return self.reply(
                    {"total": 1, "domainRef": D, "runRef": r, "items": [{"publicRef": A, "ordinal": 2}]}
                )
            return self.reply(
                {
                    "run_ref": r,
                    "domain_ref": D,
                    "ended": True,
                    "needs_attention": False,
                    "name": self.server.runs[r]["source"]["query"],
                    "source_kind": "temporary_keyword",
                }
            )
        if p.endswith("/work-resources"):
            if "cursor" not in q:
                return self.reply(
                    {"items": [], "cursor": "first/+", "truncated": True, "scanLimited": True}
                )
            if q["cursor"] == ["first/+"]:
                return self.reply(
                    {"items": [{"identity": {"publicRef": A}}], "cursor": None, "truncated": False}
                )
        if p.endswith("/comment-study/works"):
            first = "cursor" not in q
            return self.reply(
                {
                    "domainRef": D,
                    "items": [{"workRef": A if first else B}],
                    "page": {"hasMore": first, "nextCursor": "p/2+" if first else None},
                }
            )
        if p.endswith("/metadata"):
            return self.reply(
                {
                    "workRef": A,
                    "metadata": {
                        "interaction": {
                            "likes": {"value": 0},
                            "collects": {"value": 8},
                            "comments": {"value": 14},
                            "shares": {"value": 5},
                        }
                    },
                }
            )
        if p.endswith("/research-dossier"):
            if B in p:
                return self.reply({}, 404)
            return self.reply(
                {
                    "dossier": {
                        "workRef": A,
                        "asOf": "2026-10-10T00:00:00Z",
                        "coverage": {"imageInventory": {}},
                        "note": {
                            "displayTitle": "=1+1",
                            "sourceUrl": "https://www.xiaohongshu.com/explore/test?token=demo",
                        },
                        "materials": [{"kind": "body", "blocks": [{"text": "正文"}]}],
                    }
                }
            )
        if p.endswith("/latest"):
            return self.reply(
                {
                    "workRef": A,
                    "analysis": {
                        "state": "succeeded",
                        "result": {
                            "card": {
                                "core": {"summary": {"text": "摘要"}, "knowledgeUnits": [{}]},
                                "evidence": [{}, {}],
                            }
                        },
                    },
                }
            )
        return self.reply({}, 404)


class Flows(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        s = self.s = HTTPServer(("127.0.0.1", 0), Fixture)
        s.role, s.runs, s.reads, s.writes, s.lost = "admin", {}, [], [], False
        s.endpoint, s.batch = "/api/collection/runs", False
        threading.Thread(target=s.serve_forever, daemon=True).start()
        self.addCleanup(s.server_close)
        self.addCleanup(s.shutdown)
        self.env = dict(
            os.environ,
            HOME=str(root),
            CODEX_HOME=str(root / ".codex"),
            LGI_SESSION="synthetic",
            LGI_BIN=str(BIN),
            LGI_SERVER=f"http://127.0.0.1:{s.server_port}",
        )
        self.invoke(BIN, "setup", "--skip-login", "--json")
        skills = root / ".codex/skills"
        self.batch = skills / "lgi-keywords/scripts/batch.py"
        self.export = skills / "lgi-export/scripts/export.py"
        self.plan, self.table = root / "plan.json", root / "sheet.xlsx"

    def invoke(self, *args, rc=0):
        cmd = list(args) if args[0] == BIN else [sys.executable, "-B", *args]
        out = subprocess.run(cmd, env=self.env, check=False, capture_output=True, text=True, timeout=30)
        self.assertEqual(out.returncode, rc, out.stdout + out.stderr)
        return json.loads(out.stdout) if out.stdout else None

    def test_jobs_shortcut_sends_the_chosen_domain_and_limit(self):
        for args, limit in [
            (["--json", "jobs", "--domain=示例"], "10"),
            (["--domain", "示例", "jobs", "--limit=2", "--json"], "2"),
            (["--json", "jobs", "--limit", "7", "--domain", D], "7"),
        ]:
            receipt = self.invoke(BIN, *args)
            self.assertEqual(receipt["command"], "jobs list")
            self.assertEqual(receipt["data"]["query"], {"domainRef": [D], "limit": [limit]})
        self.assertFalse(self.s.writes)

    def test_lost_response_receipt_replay_and_exact_membership(self):
        path = self.plan.with_suffix(".xlsx")
        wb = Workbook()
        for row in [["关键词"], ["甲"], ["乙"], ["甲 "]]:
            wb.active.append(row)
        wb.save(path)
        p = self.invoke(
            self.batch,
            "plan",
            "--file",
            path,
            "--domain",
            "示例",
            "--limit",
            "20",
            "--sort",
            "most-collected",
            "--out",
            self.plan,
        )
        self.assertEqual((p["maxPositions"], p["duplicates"]), (40, 1))
        self.assertFalse(self.s.reads or self.s.writes)
        self.invoke(self.batch, "submit", "--batch", self.plan, rc=2)
        self.s.lost = True
        cmd = [self.batch, "submit", "--batch", self.plan, "--apply"]
        self.invoke(*cmd, rc=6)
        self.assertEqual(len(self.s.writes), 1)
        self.invoke(self.batch, "status", "--batch", self.plan, rc=6)
        self.assertEqual(len(self.s.writes), 1)
        self.invoke(*cmd)
        self.invoke(*cmd)
        table = self.invoke(self.export, "--batch", self.plan, "--l1", "--out", self.table)
        self.assertEqual(len(self.s.writes), 2)
        self.assertEqual([w["source"]["query"] for _, w in self.s.writes], ["甲", "乙"])
        self.assertTrue(
            all(
                w["ranking"] == "most_collected"
                and w["commentMode"] == "none"
                and w["workLimit"] == 20
                and w["domainRef"] == D
                for _, w in self.s.writes
            )
        )
        self.assertEqual((table["works"], table["relations"], table["issues"]), (1, 2, 0))
        wb = load_workbook(self.table)
        self.assertEqual(len(wb.sheetnames), 5)
        ws = wb["笔记明细"]
        self.assertEqual(ws["B2"].data_type, "s")
        self.assertEqual(ws["C2"].value, "甲、乙")
        self.assertEqual(ws["F2"].value, 0)
        self.assertNotIn("token", ws["L2"].value)
        self.assertEqual(wb["已有L1"]["E2"].value, 2)
        self.assertNotIn("/api/local/comment-study/works", self.s.reads)

    def test_researcher_receipt_export_and_withdrawal(self):
        self.s.role, self.s.batch = "operator", True
        self.s.endpoint = "/api/local/keyword-runs"
        self.invoke(self.batch, "plan", "--keyword", "甲", "--domain", "示例", "--limit", "5", "--out", self.plan)
        self.s.lost = True
        self.invoke(self.batch, "submit", "--batch", self.plan, "--apply", rc=6)
        self.invoke(self.batch, "status", "--batch", self.plan)
        out = self.invoke(self.export, "--batch", self.plan, "--out", self.table)
        self.assertEqual((out["works"], out["issues"]), (1, 0))
        self.assertEqual(load_workbook(self.table)["笔记明细"]["F2"].value, 0)
        self.assertFalse(any(p.startswith("/api/collection/runs") for p in self.s.reads))
        self.assertEqual(self.s.writes[0][0], self.s.endpoint)
        self.invoke(BIN, "keywords", "archive", TARGET, "--domain", "示例", "--apply", "--json", rc=3)
        self.invoke(BIN, "keywords", "receipt", A, "--archive", "--domain", "示例", "--json", rc=3)
        self.s.batch = False
        before = self.plan.read_bytes()
        self.invoke(self.batch, "status", "--batch", self.plan, rc=2)
        self.assertEqual(before, self.plan.read_bytes())
        self.assertEqual(len(self.s.writes), 1)

    def test_scoped_library_partial_and_missing_metadata(self):
        self.s.role = "operator"
        out = self.invoke(self.export, "--domain", "示例", "--keyword", "词", "--out", self.table, rc=6)
        self.assertEqual(out["works"], 2)
        self.assertEqual(self.s.reads.count("/api/local/comment-study/works"), 2)
        self.assertFalse(any(p.endswith("/metadata") for p in self.s.reads))
        self.assertIsNone(load_workbook(self.table)["笔记明细"]["F2"].value)
        self.invoke(
            BIN,
            "keywords",
            "collect",
            "词",
            "--limit",
            "20",
            "--domain",
            "示例",
            "--apply",
            "--json",
            rc=3,
        )
        self.assertFalse(self.s.writes)

    def test_evidence_includes_notes_without_comments_after_empty_scan_page(self):
        out = self.invoke(self.export, "--domain", "示例", "--keyword", "无评论", "--out", self.table)
        self.assertEqual(out["works"], 1)
        self.assertEqual(self.s.reads.count("/api/local/work-resources"), 2)
        self.assertNotIn("/api/local/comment-study/works", self.s.reads)
        self.assertFalse(self.s.writes)
        self.assertEqual(load_workbook(self.table)["关键词汇总"]["B2"].value, "证据库检索")

    def test_archive_separate_from_patrol(self):
        args = [BIN, "keywords", "archive", TARGET, "--domain", "示例", "--gaps", "--json"]
        self.assertEqual(self.invoke(*args)["status"], "preview")
        self.assertFalse(self.s.writes)
        self.assertEqual(self.invoke(*args, "--apply")["status"], "accepted")
        self.assertEqual(len(self.s.writes), 1)
        path, payload = self.s.writes[0]
        self.assertEqual(path, "/api/collection/commands/archive")
        self.assertEqual(payload["fields"]["archive_action"], "gaps")

    def test_invalid_limit_is_not_sent(self):
        self.invoke(
            self.batch,
            "plan",
            "--domain",
            "示例",
            "--keyword",
            "词",
            "--limit",
            "201",
            "--out",
            self.plan,
            rc=2,
        )
        self.assertFalse(self.s.writes or self.plan.exists())


if __name__ == "__main__":
    unittest.main()
