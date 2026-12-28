#!/usr/bin/env bash
# Usage: signing-secrets.sh <platform> <variable>...
# Writes available=true or false to GITHUB_OUTPUT. A half-configured set of
# secrets is an error, and so is a stable tag without any. Only a pre-release,
# whose tag has a suffix such as v1.2.0-rc.1, may be unsigned.
set -euo pipefail

platform=$1
shift
missing=''
present=0
for name in "$@"; do
  if [ -n "${!name:-}" ]; then
    present=$((present + 1))
  else
    missing="$missing $name"
  fi
done

if [ -z "$missing" ]; then
  echo 'available=true' >> "$GITHUB_OUTPUT"
elif [ "$present" -eq 0 ] && [[ "${GITHUB_REF_NAME:-}" != *-* ]]; then
  echo "::error title=$platform release cannot be signed::A stable release must be signed. Missing:$missing. Add them to the environment release, see docs/release.md."
  exit 1
elif [ "$present" -eq 0 ]; then
  echo 'available=false' >> "$GITHUB_OUTPUT"
  echo "::warning title=$platform build is not signed::No signing secrets are set, so signing was skipped and the files are named unsigned. Do not publish them. See docs/release.md."
else
  echo "::error title=$platform signing is half configured::Missing:$missing. Add them, or remove the others to build unsigned."
  exit 1
fi
