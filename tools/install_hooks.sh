#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
HOOK="$ROOT/.git/hooks/pre-commit"

cat <<'EOF' > "$HOOK"
#!/usr/bin/env bash
set -euo pipefail

ROOT="$(git rev-parse --show-toplevel)"
cd "$ROOT"

./tools/ci.sh

if [[ "${GM1_SKIP_PERF_LOG:-0}" != "1" ]]; then
    PYTHON="${ROOT}/.venv/bin/python"
    [[ -x "$PYTHON" ]] || PYTHON="python3"
    "$PYTHON" tools/perf_bench.py --append-log notes/PERF_LOG.md --label "pre-commit"
    PYTHON="$PYTHON" ./tools/update_plots.sh
    git add docs/media/ci_runtime.svg notes/PERF_LOG.md notes/COVERAGE_LOG.json docs/media/perf_history.svg docs/media/ui_latency.svg docs/media/verification_coverage.svg docs/media/camera_hw_validation.svg
fi
EOF

chmod +x "$HOOK"
echo "Installed pre-commit hook at $HOOK"
