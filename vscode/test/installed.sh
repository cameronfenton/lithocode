#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 ]]; then echo "Usage: $0 path/to/extension.vsix" >&2; exit 2; fi
package=$(realpath "$1")
root=$(mktemp -d "${TMPDIR:-/tmp}/litho-vsix.XXXXXX")
trap 'rm -rf "$root"' EXIT
ext="$root/extensions"; profile="$root/profile"; driver="$root/driver"
mkdir -p "$ext" "$profile" "$driver"
printf '%s\n' '{"name":"litho-test-driver","publisher":"local","version":"0.0.1","engines":{"vscode":"^1.95.0"}}' > "$driver/package.json"
code_bin=$(command -v code)
"$code_bin" --user-data-dir "$profile" --extensions-dir "$ext" --install-extension "$package"
export LITHO_TEST_REPORT="$root/report.json" LITHO_TEST_EXTENSIONS="$ext"
timeout 90 "$code_bin" --wait --user-data-dir="$profile" --extensions-dir="$ext" --extensionDevelopmentPath="$driver" \
  --extensionTestsPath="$(realpath "$(dirname "$0")/installed.cjs")" --disable-workspace-trust --skip-welcome --disable-updates
node -e 'const r=require(process.argv[1]); if(r.error||!r.activated||!r.selection||!r.commands||r.cloudDefault!==false) { console.error(r); process.exit(1) }' "$LITHO_TEST_REPORT"
