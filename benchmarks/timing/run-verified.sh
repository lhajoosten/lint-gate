#!/usr/bin/env bash
set -euo pipefail

artifact=$1
expected_revision=$2
expected_digest=$3
shift 3

binary="$artifact/lint-gate"
revision="$artifact/revision.txt"
if [[ ! "$expected_revision" =~ ^[0-9a-f]{40}$ ||
      ! "$expected_digest" =~ ^[0-9a-f]{64}$ ||
      ! -f "$binary" || -L "$binary" ||
      ! -f "$revision" || -L "$revision" ||
      "$(<"$revision")" != "$expected_revision" ]]; then
  echo "Binary revision verification failed" >&2
  exit 2
fi

actual=$(sha256sum < "$binary")
if [[ "${actual%% *}" != "$expected_digest" ]]; then
  echo "Binary digest verification failed" >&2
  exit 2
fi

chmod u+x "$binary"
exec "$binary" "$@"
