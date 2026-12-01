#!/usr/bin/env bash
set -euo pipefail

# Hosted runners can prefer an unreachable regional mirror for every index and
# package request. Use the official HTTPS archive before apt resolves mirror URLs.
mirror_list="${APT_MIRROR_LIST:-/etc/apt/apt-mirrors.txt}"
if [ -f "$mirror_list" ]; then
  printf 'https://archive.ubuntu.com/ubuntu/\n' | sudo tee "$mirror_list" > /dev/null
fi

apt_options=(
  -o Acquire::Retries=3
  -o Acquire::http::Timeout=30
  -o Acquire::https::Timeout=30
  -o APT::Update::Error-Mode=any
)
# Per-request APT timeouts do not bound the whole refresh across repositories
# and retries. Restart a stalled refresh once, leaving time for installation in
# the workflow's ten-minute step. Only interrupt index downloads, never dpkg.
for attempt in 1 2; do
  if sudo timeout --kill-after=5s 90s apt-get "${apt_options[@]}" update; then
    break
  else
    status=$?
  fi
  if [ "$attempt" -eq 2 ]; then
    printf 'APT index refresh failed twice (last exit %s).\n' "$status" >&2
    exit "$status"
  fi
  printf 'APT index refresh failed (exit %s), retrying in 5 seconds.\n' "$status" >&2
  sleep 5
done
sudo apt-get "${apt_options[@]}" install -y --no-install-recommends "$@"
