"""Run with python3 scripts/test-engineering-tools.py (offline Cargo cache required)."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


class EngineeringTools(unittest.TestCase):
    def test_bootstrap_checks_documents_frozen_references_and_private_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            (root / "scripts").mkdir()
            shutil.copy(ROOT / "scripts/verify-bootstrap.sh", root / "scripts")
            for name in ["README.md", "database/README.md", "docs/architecture/state-machines.md",
                         "docs/architecture/project-architecture-atlas.html",
                         "references/current-v2/plugin/source/manifest.json",
                         "references/current-v2/workbench/source/src/lib/evidence/ingress/evidence-ingress.ts"]:
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.touch()
            frozen = root / "references/frozen"
            frozen.touch()
            (root / "references/SOURCE-MANIFEST.sha256").write_text(
                hashlib.sha256(b"").hexdigest() + "  references/frozen\n")

            def check():
                return subprocess.run(["bash", "scripts/verify-bootstrap.sh"], cwd=root,
                                      capture_output=True, text=True)

            clean = check()
            self.assertEqual(clean.returncode, 0, clean.stderr)
            for name in ["database/README.md", "references/current-v2/plugin/source/manifest.json"]:
                (root / name).unlink()
                missing = check()
                self.assertNotEqual(missing.returncode, 0)
                self.assertIn(name, missing.stderr)
                (root / name).touch()
            frozen.write_text("modified")
            self.assertNotEqual(check().returncode, 0)
            frozen.write_bytes(b"")
            (root / ".env.local").touch()
            self.assertIn("forbidden private artifact", check().stderr)
            subprocess.run(["git", "add", ".env.local"], cwd=root, check=True)
            self.assertNotEqual(check().returncode, 0)

    def test_original_postgres_entry_propagates_current_suite_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            scripts = Path(tmp) / "scripts"
            scripts.mkdir()
            entry = scripts / "test-comment-research-postgres.sh"
            shutil.copy(ROOT / "scripts" / entry.name, entry)
            (scripts / "test-comment-study-productization-postgres.sh").write_text("exit 37\n")
            result = subprocess.run(["bash", entry], cwd=tmp, env={"PATH": "/usr/bin:/bin"},
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 37, result.stderr)

    def test_historical_experiment_executes_all_cases_offline(self):
        output = subprocess.check_output([sys.executable, "scripts/ai-midterm-repro/run.py"],
                                         cwd=ROOT, text=True)
        run = Path(json.loads(output.splitlines()[0])["runDirectory"])
        receipt = json.loads((run / "receipt.json").read_text())
        self.assertIn("--offline", receipt["command"])
        self.assertEqual(len(receipt["extractions"]), 5)
        for item in receipt["extractions"]:
            source = subprocess.check_output(
                ["git", "show", receipt["sourceCommit"] + ":" + item["path"]], cwd=ROOT)
            self.assertEqual(hashlib.sha256(source).hexdigest(), item["sourceSha256"])
        results = json.loads((run / "stdout.json").read_text())
        self.assertEqual([len(results["topicCases"]), len(results["commentCases"])], [5, 7])
        for case in results["topicCases"] + results["commentCases"]:
            self.assertEqual(case["actual"], case["expected"])


if __name__ == "__main__":
    unittest.main()
