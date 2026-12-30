#!/usr/bin/env bash
# License gate: every permissive workspace crate (license "MIT OR Apache-2.0")
# and its full dependency tree may contain only permissive licenses.
# Needs cargo-deny and jq. The allowed licenses are in deny.toml.
set -euo pipefail
cd "$(dirname "$0")/.."

manifests=$(cargo metadata --format-version 1 --no-deps \
    | jq -r '.packages[] | select(.license == "MIT OR Apache-2.0") | .manifest_path')

if [ -z "$manifests" ]; then
    echo "license gate: no permissive crates found" >&2
    exit 1
fi

status=0
for manifest in $manifests; do
    echo "license gate: ${manifest#"$PWD/"}"
    cargo deny --manifest-path "$manifest" --config deny.toml check licenses || status=1
done
exit $status
