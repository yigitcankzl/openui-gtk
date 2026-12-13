#!/usr/bin/env bash
# Records live model answers into recordings/live/ (see crates/openui-gtk-demo/examples/record_live.rs).
#
#   scripts/record-live.sh <env-file> <intelligent-ui|openui-default> <id> <prompt>
#
# The env file holds OPENUI_LLM_API_BASE, OPENUI_LLM_API_KEY and OPENUI_LLM_MODEL. It is
# sourced here only, mapped to the names the Live tab reads, and never printed or copied; the
# recording stores the model id and the prompt, never the key or the endpoint.
set -euo pipefail
cd "$(dirname "$0")/.."
env_file=$1
shift
set -a
# shellcheck disable=SC1090
. "$env_file"
set +a
export OPENAI_BASE_URL="$OPENUI_LLM_API_BASE" OPENAI_API_KEY="$OPENUI_LLM_API_KEY" OPENUI_MODEL="$OPENUI_LLM_MODEL"
export OPENUI_TIMEOUT_SECS="${OPENUI_TIMEOUT_SECS:-300}"
unset OPENUI_LLM_API_KEY
exec xvfb-run -a cargo run -q -p openui-gtk-demo --example record_live --locked -- "$@"
