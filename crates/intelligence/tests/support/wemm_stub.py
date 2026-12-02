#!/usr/bin/env python3
"""Deterministic stand-in for apps/pi-adapter/src/wemm_runtime.py in isolated proofs.

It speaks the same line protocol and echoes the pinned --model-revision through the handshake,
so the Rust adapter boundary is exercised end to end, but it loads no model and reaches no
network. A vector is a signed hash of the text's characters and character bigrams, normalized:
texts that share wording are similar, which is all a transport proof needs. It is not a
semantic model and says nothing about recall quality.

`--model-path fail` makes the handshake report a load failure, as a missing model would. A
request with a text containing "REJECTME" is refused as a whole, as an invalid input would be.
"""
import hashlib
import json
import math
import sys

PROTOCOL = "linggan.wemm.v1"
DIMENSION = 512


def vector(text: str) -> list[float]:
    values = [0.0] * DIMENSION
    features = list(text) + [text[i : i + 2] for i in range(len(text) - 1)]
    for feature in features:
        digest = hashlib.sha256(feature.encode("utf-8")).digest()
        index = int.from_bytes(digest[:2], "big") % DIMENSION
        values[index] += 1.0 if digest[2] & 1 else -1.0
    norm = math.sqrt(sum(v * v for v in values)) or 1.0
    return [v / norm for v in values]


def main() -> int:
    args = sys.argv[1:]
    path = args[args.index("--model-path") + 1]
    revision = args[args.index("--model-revision") + 1]
    if path == "fail":
        print(json.dumps({"version": PROTOCOL, "type": "ready", "ok": False, "failureCode": "model_load_failed"}), flush=True)
        return 1
    print(
        json.dumps(
            {
                "version": PROTOCOL, "type": "ready", "ok": True,
                "modelId": "Tencent/WeMM-Embedding-2B", "modelRevision": revision,
                "encodingMode": "document", "dimension": DIMENSION, "backend": "cpu",
            }
        ),
        flush=True,
    )
    for line in sys.stdin:
        request = json.loads(line)
        texts = request["texts"]
        # Like the real runtime refusing an input: the whole request fails, the process lives.
        if any("REJECTME" in text for text in texts):
            print(json.dumps({"version": PROTOCOL, "id": request["id"], "ok": False, "failureCode": "invalid_request"}), flush=True)
            continue
        print(
            json.dumps(
                {
                    "version": PROTOCOL, "id": request["id"], "ok": True, "backend": "cpu",
                    "dimension": DIMENSION, "values": [vector(text) for text in texts],
                }
            ),
            flush=True,
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
