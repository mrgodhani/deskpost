#!/usr/bin/env bash
# Usage: signing-secrets.sh <platform> <variable>...
# Writes available=true or false to GITHUB_OUTPUT. A half-configured set of
# secrets is an error, so a release is never unsigned by accident.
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
elif [ "$present" -eq 0 ]; then
  echo 'available=false' >> "$GITHUB_OUTPUT"
  echo "::warning title=$platform build is not signed::No signing secrets are set, so signing was skipped and the files are named unsigned. Do not publish them. See docs/release.md."
else
  echo "::error title=$platform signing is half configured::Missing:$missing. Add them, or remove the others to build unsigned."
  exit 1
fi
