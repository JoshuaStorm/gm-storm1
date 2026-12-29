#!/usr/bin/env bash
# Offline in pre-commit. The main workflow passes --refresh for GitHub run history.
set -euo pipefail
cd "$(dirname "$0")/.."
PYTHON="${PYTHON:-python3}"
"$PYTHON" tools/plot_perf_log.py
"$PYTHON" tools/plot_ui_latency.py
"$PYTHON" tools/plot_verification_coverage.py
"$PYTHON" tools/plot_ci_runtime.py "$@"
