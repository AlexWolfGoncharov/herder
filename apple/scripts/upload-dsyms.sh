#!/usr/bin/env bash
# Uploads the dSYMs of an archive to the app's Sentry project, so its crashes, hangs and
# profiles show herder's functions and lines. Skips, saying why, without SENTRY_AUTH_TOKEN,
# SENTRY_ORG or a DSN, as from a fork; warns rather than failing the release when the upload
# fails.
#
#   apple/scripts/upload-dsyms.sh <dsn> <archive.xcarchive> <project>
#
# <project> is the Sentry project's slug, named rather than looked up: an organization token,
# the kind meant for CI, may upload but not list the organization's projects. The upload goes
# to the Sentry region the DSN's host is in (de.sentry.io for the EU).
set -euo pipefail

dsn=${1:-}
archive=${2:?usage: upload-dsyms.sh <dsn> <archive.xcarchive> <project>}
slug=${3:?usage: upload-dsyms.sh <dsn> <archive.xcarchive> <project>}
if [ -z "${SENTRY_AUTH_TOKEN:-}" ] || [ -z "${SENTRY_ORG:-}" ] || [ -z "$dsn" ]; then
  echo "no Sentry token, organization or DSN: the dSYMs are not uploaded"
  exit 0
fi

host=${dsn#*@}
host=${host%%/*}
case $host in
  *.de.sentry.io) url=https://de.sentry.io ;;
  *) url=https://sentry.io ;;
esac

warn() {
  echo "::warning::dSYMs not uploaded to Sentry: $*"
  exit 0
}

command -v sentry-cli >/dev/null || brew install getsentry/tools/sentry-cli >/dev/null ||
  warn "cannot install sentry-cli"
SENTRY_URL=$url sentry-cli debug-files upload --org "$SENTRY_ORG" --project "$slug" \
  "$archive/dSYMs" || warn "sentry-cli failed"
echo "uploaded the dSYMs to Sentry's $SENTRY_ORG/$slug"
