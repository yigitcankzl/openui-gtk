#!/bin/sh
# Writes gate.env (mode 600) for the live-model gate from an env file holding
# OPENUI_LLM_API_BASE, OPENUI_LLM_API_KEY and OPENUI_LLM_MODEL. Prints nothing secret.
#
#   sh make-gate-env.sh /path/to/application/.env gate.env
set -eu
src="${1:?usage: make-gate-env.sh SOURCE_ENV OUT}"
out="${2:?usage: make-gate-env.sh SOURCE_ENV OUT}"
umask 077
(
  set -a
  # shellcheck source=/dev/null
  . "$src"
  set +a
  : "${OPENUI_LLM_API_BASE:?missing in $src}" "${OPENUI_LLM_API_KEY:?missing in $src}" "${OPENUI_LLM_MODEL:?missing in $src}"
  printf 'GATE_UPSTREAM_BASE=%s\nGATE_UPSTREAM_KEY=%s\nGATE_MODEL=%s\n' \
    "$OPENUI_LLM_API_BASE" "$OPENUI_LLM_API_KEY" "$OPENUI_LLM_MODEL" > "$out"
  echo "wrote $out (model $OPENUI_LLM_MODEL; key not shown)"
)
chmod 600 "$out"
