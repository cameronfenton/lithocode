#!/usr/bin/env bash
set -euo pipefail
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
export XDG_CONFIG_HOME="$root/config"
export PATH="$root:$PATH"
cat > "$root/tailscale" <<'MOCK'
#!/usr/bin/env bash
case "$*" in
  "status --json") echo '{"Self":{"DNSName":"fixture.invalid."}}';;
  "serve status") printf 'https://fixture.invalid:8446\n|-- / proxy http://127.0.0.1:9999\n';;
  *) exit 2;;
esac
MOCK
chmod +x "$root/tailscale"
[[ $(bash android/connect.sh --direct) == https://fixture.invalid:8443 ]]
[[ ! -e "$XDG_CONFIG_HOME" ]]
first=$(bash android/connect.sh --pair)
[[ $first == *https://fixture.invalid:8446* && $first == "$(bash android/connect.sh --pair)" ]]
[[ $(stat -c %a "$XDG_CONFIG_HOME/lithocode/bridge.token") == 600 ]]
if bash android/connect.sh 2>"$root/error"; then exit 1; fi
grep -q 'different route' "$root/error"
