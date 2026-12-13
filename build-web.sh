#!/bin/sh
# Builds the page script (web/app.js) from the TypeScript in web-src/. Needs Bun OR esbuild, only at build time.
# The result is embedded in the binary, so nothing of this exists at run time.
set -e
cd "$(dirname "$0")"
if command -v bun >/dev/null 2>&1; then
  bun build web-src/app.ts --minify --target=browser --outfile web/app.js
elif command -v esbuild >/dev/null 2>&1; then
  esbuild web-src/app.ts --bundle --minify --format=esm --outfile=web/app.js
else
  echo "Install bun or esbuild once to build the page script" >&2; exit 1
fi
