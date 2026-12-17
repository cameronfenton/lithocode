#!/usr/bin/env bash
set -euo pipefail

usage() { echo 'Usage: connect.sh [--pair|--read|--direct]' >&2; }
pair=0 read_mode=0 direct=0
while (($#)); do
  case "$1" in
    --pair) pair=1;; --read) read_mode=1;; --direct) direct=1;; *) usage; exit 2;;
  esac
  shift
done

command -v tailscale >/dev/null || { echo 'tailscale is required.' >&2; exit 1; }
host=$(tailscale status --json | python3 -c 'import json,sys; print(json.load(sys.stdin).get("Self",{}).get("DNSName","").rstrip("."))')
[[ -n "$host" ]] || { echo 'Connect to Tailscale first.' >&2; exit 1; }
if ((direct)); then printf 'https://%s:8443\n' "$host"; exit 0; fi

folder=${XDG_CONFIG_HOME:-$HOME/.config}/lithocode
umask 077
[[ "$folder" = /* && ! -L "$folder" ]] || exit 1
mkdir -p "$folder"; chmod 700 "$folder"
keyfile=$folder/bridge.token
if [[ ! -e $keyfile ]]; then
  (set -o noclobber; openssl rand -base64 32 > "$keyfile")
fi
[[ -f "$keyfile" && ! -L "$keyfile" && -O "$keyfile" ]] || exit 1
chmod 600 "$keyfile"
token=$(<"$keyfile")
[[ $token =~ ^[A-Za-z0-9+/]{43}=$ ]] || { echo "Invalid pairing token file" >&2; exit 1; }
if ((pair)); then printf 'Server address  https://%s:8446\nAccess token    %s\n' "$host" "$token"; exit 0; fi
routes=$(tailscale serve status)
if [[ $routes == *:8446* ]] && ! grep -A1 ':8446' <<<"$routes" | grep -qF '127.0.0.1:8787'; then
  echo 'Tailscale port 8446 already has a different route.' >&2
  exit 1
fi
listeners=$(ss -Hltn 'sport = :8787')
if [[ -n "$listeners" ]]; then echo 'Port 8787 is in use.' >&2; exit 1; fi
bridge=$(command -v litho-bridge || true)
[[ -n $bridge ]] || { echo 'litho-bridge is required.' >&2; exit 1; }
args=(); ((read_mode)) && args+=(--read)
LITHO_BRIDGE_TOKEN="$token" "$bridge" "${args[@]}" >/dev/null 2>&1 &
child=$!
cleanup() { kill "$child" 2>/dev/null || true; }
trap cleanup EXIT
sleep .8
kill -0 "$child"
printf 'Authorization: Bearer %s\n' "$token" | curl -q --noproxy '*' --max-time 5 --fail --silent -H @- http://127.0.0.1:8787/health | grep -q '"status":"ok"' || { echo 'Bridge health check failed.' >&2; exit 1; }
if [[ $routes != *:8446* ]]; then tailscale serve --bg --https=8446 http://127.0.0.1:8787; fi
trap - EXIT
echo 'Bridge ready. Use --pair to display private connection details.'
