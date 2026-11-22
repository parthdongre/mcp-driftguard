"""Alternate benchmark order and retain every run for paired comparison."""

import argparse
import json
from pathlib import Path
from statistics import median
import subprocess
import sys


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--calls", type=int, default=10000)
    parser.add_argument("--sessions", type=int, default=4)
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--seed", type=int, default=17)
    args = parser.parse_args()
    if min(args.calls, args.sessions, args.rounds) < 1:
        parser.error("calls, sessions and rounds must be positive")
    args.output.mkdir(parents=True, exist_ok=False)
    benchmark = Path(__file__).with_name("profile_sentinel_evidence.py")
    engines = {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()}
    paired = []
    for index in range(args.rounds):
        order = list(engines) if index % 2 == 0 else list(reversed(engines))
        run = {}
        for label in order:
            result = args.output / f"{index + 1:02}-{label}.json"
            subprocess.run(
                [sys.executable, str(benchmark), "--engine", str(engines[label]),
                 "--calls", str(args.calls), "--sessions", str(args.sessions),
                 "--seed", str(args.seed + index), "--output", str(result)],
                check=True,
            )
            run[label] = json.loads(result.read_text())
        paired.append(run)

    keys = ("gateway_round_trip", "detail_with_process_startup")
    summary = {
        key: {
            label: median(run[label][key]["p95_ms"] for run in paired)
            for label in engines
        }
        for key in keys
    }
    summary["session_p95_spread_ms"] = {
        label: median(run[label]["session_p95_spread_ms"] for run in paired)
        for label in engines
    }
    summary["rounds"] = args.rounds
    summary["calls_per_run"] = args.calls
    summary["sessions"] = args.sessions
    (args.output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")


if __name__ == "__main__":
    main()
