#!/usr/bin/env python3
"""One local, line-delimited executor for LOCAL-EMBEDDING-001.

It deliberately exposes no HTTP port and knows no research state.  The Rust research worker
owns lifecycle, receipt and retry semantics; this process only keeps the fixed WeMM model resident
and accepts bounded document-encoding requests on stdin.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import resource
import subprocess
import sys
import threading
import time
from typing import Any

os.environ.setdefault("TOKENIZERS_PARALLELISM", "false")
os.environ.setdefault("HF_HUB_DISABLE_PROGRESS_BARS", "1")
os.environ.setdefault("TRANSFORMERS_VERBOSITY", "error")

PROTOCOL = "linggan.wemm.v1"
MODEL_ID = "Tencent/WeMM-Embedding-2B"
DIMENSION = 512
MAX_TEXTS_PER_REQUEST = 32
MAX_TEXT_CHARS = 16_000


def emit(value: dict[str, Any]) -> None:
    sys.stdout.write(json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n")
    sys.stdout.flush()


def resources(torch_module: Any, backend: str) -> dict[str, Any]:
    """What this process is actually costing, for the qualification record.

    Peak RSS is the resident set of *this* process and says nothing about GPU-side memory, so the
    MPS figures are reported separately and only when the backend can produce them. System memory
    pressure and swap activity are deliberately absent rather than guessed: reading them needs a
    dependency this verified venv does not carry.
    """
    usage: dict[str, Any] = {
        "peakRssBytes": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
    }
    if backend == "mps":
        try:
            usage["mpsAllocatedBytes"] = torch_module.mps.current_allocated_memory()
            usage["mpsDriverBytes"] = torch_module.mps.driver_allocated_memory()
        except Exception:
            pass
    return usage


def fail(request_id: str | None, code: str, started: float) -> None:
    emit(
        {
            "version": PROTOCOL,
            "id": request_id,
            "ok": False,
            "failureCode": code,
            "elapsedMs": int((time.monotonic() - started) * 1000),
        }
    )


# Optional G4 shares a 16 GiB host with Postgres. This caps the allocator during
# startup as well as inference. Host swap and pressure cover memory outside MPS.
G4_MPS_LIMIT_BYTES = 6 * 1024**3
G4_SWAP_GROWTH_LIMIT_MIB = 512
G4_MAX_START_SWAP_MIB = 2048


def mac_memory_state() -> tuple[int, float]:
    output = subprocess.check_output(
        ["/usr/sbin/sysctl", "-n", "kern.memorystatus_vm_pressure_level", "vm.swapusage"],
        text=True,
        timeout=2,
    )
    pressure, swap = output.splitlines()
    used = re.search(r"\bused\s*=\s*([0-9.]+)([KMG])", swap)
    if used is None:
        raise ValueError("unknown swap usage")
    scale = {"K": 1 / 1024, "M": 1, "G": 1024}[used[2]]
    return int(pressure), float(used[1]) * scale


def g4_start_swap() -> float | None:
    pressure, swap = mac_memory_state()
    free = subprocess.check_output(["/usr/bin/memory_pressure", "-Q"], text=True, timeout=2)
    headroom = re.search(r"System-wide memory free percentage:\s*(\d+)%", free)
    if pressure != 1 or swap > G4_MAX_START_SWAP_MIB or headroom is None or int(headroom[1]) < 55:
        return None
    return swap


def g4_watch_memory(start_swap: float) -> None:
    warnings = 0
    while True:
        time.sleep(1)
        try:
            pressure, swap = mac_memory_state()
            warnings = warnings + 1 if pressure != 1 else 0
            if pressure >= 4 or warnings >= 3 or swap - start_swap >= G4_SWAP_GROWTH_LIMIT_MIB:
                os._exit(75)
        except (OSError, ValueError, subprocess.SubprocessError):
            os._exit(75)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--model-path", required=True)
    parser.add_argument("--model-revision", required=True)
    parser.add_argument("--g4-bounded-mps", action="store_true")
    args = parser.parse_args()

    if args.g4_bounded_mps:
        try:
            start_swap = g4_start_swap()
        except (OSError, ValueError, subprocess.SubprocessError):
            start_swap = None
        if start_swap is None:
            emit({"version": PROTOCOL, "type": "ready", "ok": False, "failureCode": "host_memory_budget"})
            return 75
        threading.Thread(target=g4_watch_memory, args=(start_swap,), daemon=True).start()

    load_started = time.monotonic()
    try:
        import numpy as np
        import torch
        from sentence_transformers import SentenceTransformer
        from sentence_transformers import __version__ as sentence_transformers_version

        backend = "mps" if torch.backends.mps.is_available() else "cpu"
        model_kwargs = {"dtype": torch.bfloat16}
        if args.g4_bounded_mps:
            if backend != "mps":
                raise RuntimeError("G4 memory budget requires the MPS allocator")
            fraction = min(1.0, G4_MPS_LIMIT_BYTES / torch.mps.recommended_max_memory())
            torch.mps.set_per_process_memory_fraction(fraction)
            # Dispatch weights to MPS during checkpoint loading so SentenceTransformer
            # does not build a CPU copy and then transfer the entire model with .to().
            model_kwargs["device_map"] = {"": "mps"}
        model = SentenceTransformer(
            args.model_path,
            trust_remote_code=True,
            local_files_only=args.g4_bounded_mps,
            device=None if args.g4_bounded_mps else backend,
            model_kwargs=model_kwargs,
        )
    except Exception:
        # Do not print exception text: paths and third-party messages are not a research receipt.
        emit({"version": PROTOCOL, "type": "ready", "ok": False, "failureCode": "model_load_failed"})
        return 1

    emit(
        {
            "version": PROTOCOL,
            "type": "ready",
            "ok": True,
            "modelId": MODEL_ID,
            "modelRevision": args.model_revision,
            "encodingMode": "document",
            "dimension": DIMENSION,
            "backend": backend,
            "dtype": str(torch.bfloat16),
            "torchVersion": torch.__version__,
            "sentenceTransformersVersion": sentence_transformers_version,
            "coldStartMs": int((time.monotonic() - load_started) * 1000),
            **resources(torch, backend),
        }
    )

    for line in sys.stdin:
        started = time.monotonic()
        request_id: str | None = None
        try:
            request = json.loads(line)
            request_id = request.get("id")
            texts = request.get("texts")
            if (
                request.get("encodingMode") != "document"
                or not isinstance(request_id, str)
                or not isinstance(texts, list)
                or not 1 <= len(texts) <= MAX_TEXTS_PER_REQUEST
                or any(not isinstance(text, str) or not text or len(text) > MAX_TEXT_CHARS for text in texts)
            ):
                fail(request_id, "invalid_request", started)
                continue
            vectors = model.encode_document(
                texts,
                batch_size=min(32, len(texts)),
                normalize_embeddings=True,
                truncate_dim=DIMENSION,
                convert_to_numpy=True,
                show_progress_bar=False,
            )
            norms = np.linalg.norm(vectors, axis=1, keepdims=True)
            if vectors.shape != (len(texts), DIMENSION) or not np.isfinite(vectors).all() or (norms <= 0).any():
                fail(request_id, "invalid_embedding_output", started)
                continue
            # The explicit second normalization is part of the local profile contract, even though
            # SentenceTransformer already normalizes.  It makes the persisted pgvector invariant
            # exact enough for cosine distance and rejects accidental model behaviour drift.
            vectors = vectors / norms
            emit(
                {
                    "version": PROTOCOL,
                    "id": request_id,
                    "ok": True,
                    "backend": backend,
                    "dimension": DIMENSION,
                    "values": vectors.astype("float32").tolist(),
                    "elapsedMs": int((time.monotonic() - started) * 1000),
                    **resources(torch, backend),
                }
            )
        except Exception:
            fail(request_id, "runtime_failed", started)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
