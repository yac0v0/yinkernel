#!/bin/sh
# Regenerate bundles/*.js from pinned npm packages (build-time only, needs network).
set -e
cd "$(dirname "$0")"
[ -d node_modules ] || npm install --no-audit --no-fund
for p in crypto-js dayjs qs he big-integer cheerio; do
  echo "module.exports = require('$p');" > .entry.js
  npx esbuild .entry.js --bundle --platform=browser --format=iife \
    --global-name=__mf_bundle --outfile="bundles/$p.js" --log-level=error \
    --banner:js="/* Bundled from npm package $p (see SHIMS-LICENSES.md). Do not edit. */"
  echo "$p $(wc -c < bundles/$p.js) bytes"
done
rm -f .entry.js
