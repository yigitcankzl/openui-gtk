#!/usr/bin/env bash
# Scans tracked files (and, with --history, every commit) for credentials.
#
#   ./scripts/secret-scan.sh            # working tree (tracked files)
#   ./scripts/secret-scan.sh --history  # also the full git history
#
# Patterns: provider API keys (OpenAI/Anthropic `sk-`, AWS, GitHub, Slack, Google, Hugging
# Face), private key blocks, JWTs, bearer tokens and `api_key=`-style assignments, plus
# tracked `.env` files. The redaction, Workbench and live-transport tests contain deliberately
# fake keys; those files are listed in ALLOW and skipped. Exit 1 on any finding.
set -euo pipefail
cd "$(dirname "$0")/.."
ALLOW=(
  crates/openui-gtk/src/redact.rs
  crates/openui-gtk-tests/tests/gtk_security.rs
  crates/openui-gtk-demo/tests/workbench_gtk.rs
  crates/openui-gtk/tests/transport_live.rs
  scripts/secret-scan.sh
)
PATTERN='(sk-[A-Za-z0-9_-]{20,}|(AKIA|ASIA)[0-9A-Z]{16}|gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}|xox[abprs]-[A-Za-z0-9-]{10,}|AIza[0-9A-Za-z_-]{35}|hf_[A-Za-z0-9]{30,}|-----BEGIN [A-Z ]*PRIVATE KEY-----|eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}|[Bb]earer [A-Za-z0-9._~+/=-]{24,}|(api[_-]?key|secret|password|token)["'\'']?[[:space:]]*[:=][[:space:]]*["'\''][A-Za-z0-9_./+=-]{16,})'
found=0
args=()
for a in "${ALLOW[@]}"; do args+=(":(exclude)$a"); done
if git grep -nIE "$PATTERN" -- . "${args[@]}"; then found=1; fi
envs=$(git ls-files | grep -E '(^|/)\.env($|\.)' || true)
if [ -n "$envs" ]; then echo "tracked env files: $envs"; found=1; fi
if [ "${1:-}" = "--history" ]; then
  # Every commit of the current branch: added lines, excluding the allowlisted files.
  if git log -p --no-color HEAD -- . "${args[@]}" | grep -nE "^\+.*$PATTERN" | head -20 | grep -q .; then
    echo "history: credential-like additions found:"
    git log -p --no-color HEAD -- . "${args[@]}" | grep -nE "^\+.*$PATTERN" | head -20
    found=1
  fi
fi
if [ "$found" = 0 ]; then echo "secret scan: no findings ($(git ls-files | wc -l) tracked files${1:+, full history})"; fi
exit "$found"
