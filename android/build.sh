#!/usr/bin/env bash
set -euo pipefail
SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
UNSIGNED=0
while (($#)); do
  case "$1" in
    --sdk) SDK="${2:?--sdk requires a path}"; shift 2 ;;
    --unsigned) UNSIGNED=1; shift ;;
    -h|--help) echo 'Usage: android/build.sh [--sdk PATH] [--unsigned]'; exit 0 ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done
[[ -n "$SDK" ]] || { echo 'Set ANDROID_HOME/ANDROID_SDK_ROOT or pass --sdk.' >&2; exit 1; }
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ANDROID="$ROOT/android"
TOOLS="$SDK/build-tools/35.0.0"
PLATFORM="$SDK/platforms/android-35/android.jar"
NDK="$SDK/ndk/27.2.12479018/toolchains/llvm/prebuilt/linux-x86_64/bin"
for f in "$PLATFORM" "$TOOLS/aapt2" "$TOOLS/d8" "$TOOLS/zipalign" "$TOOLS/apksigner" "$NDK/clang"; do
  [[ -x "$f" || -f "$f" ]] || { echo "Missing Android build tool: $f" >&2; exit 1; }
done
VERSION="$(sed -nE 's/^version = "([0-9]+\.[0-9]+\.[0-9]+)"/\1/p' "$ROOT/Cargo.toml" | head -1)"
[[ -n "$VERSION" ]] || { echo 'Could not read version from Cargo.toml' >&2; exit 1; }
IFS=. read -r MAJOR MINOR PATCH <<<"$VERSION"
CODE=$((MAJOR * 10000 + MINOR * 100 + PATCH))
OUT="$ROOT/target/android"
mkdir -p "$OUT"
WORK="$(mktemp -d "$OUT/build.XXXXXXXX")"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/classes" "$WORK/dex" "$WORK/assets" "$WORK/res"
cp "$ROOT/vscode/media/panda.png" "$WORK/assets/panda.png"
cp -a "$ANDROID/res/." "$WORK/res/"
declare -A TARGETS=([arm64-v8a]=aarch64-linux-android [armeabi-v7a]=armv7-linux-androideabi [x86_64]=x86_64-linux-android [x86]=i686-linux-android)
for abi in arm64-v8a armeabi-v7a x86_64 x86; do
  target=${TARGETS[$abi]}; triple=${target/armv7-/armv7a-}; mkdir -p "$WORK/lib/$abi"
  cargo rustc --locked --release --manifest-path "$ROOT/mobile/Cargo.toml" --target-dir "$ROOT/mobile/target" --target "$target" --lib -- -C "linker=$NDK/clang" -C "link-arg=--target=${triple}26" -C 'link-arg=-Wl,-z,max-page-size=16384'
  cp "$ROOT/mobile/target/$target/release/liblitho_mobile.so" "$WORK/lib/$abi/"
done
mapfile -d '' JAVA < <(find "$ANDROID/src" -name '*.java' -print0)
javac -encoding UTF-8 --release 8 -classpath "$PLATFORM" -d "$WORK/classes" "${JAVA[@]}"
jar cf "$WORK/classes.jar" -C "$WORK/classes" .
"$TOOLS/d8" --release --min-api 26 --lib "$PLATFORM" --output "$WORK/dex" "$WORK/classes.jar"
"$TOOLS/aapt2" compile --dir "$WORK/res" -o "$WORK/resources.zip"
"$TOOLS/aapt2" link "$WORK/resources.zip" -I "$PLATFORM" --manifest "$ANDROID/AndroidManifest.xml" --min-sdk-version 26 --target-sdk-version 35 --version-code "$CODE" --version-name "$VERSION" -A "$WORK/assets" -o "$WORK/base.apk"
jar uf "$WORK/base.apk" -C "$WORK/dex" classes.dex -C "$WORK" lib
"$TOOLS/zipalign" -P 16 -f 4 "$WORK/base.apk" "$WORK/aligned.apk"
if ((UNSIGNED)); then
  "$TOOLS/zipalign" -c -P 16 4 "$WORK/aligned.apk"
  echo "Verified unsigned APK at $WORK/aligned.apk"
  trap - EXIT
  exit 0
fi
SIGN="$HOME/.lithocode-signing"; mkdir -p "$SIGN"; chmod 700 "$SIGN"
KS="$SIGN/release.jks"; PASS="$SIGN/password.txt"
if [[ ! -f "$PASS" ]]; then
  [[ ! -e "$KS" ]] || { echo 'Recover existing release password before signing.' >&2; exit 1; }
  umask 077; openssl rand -base64 48 > "$PASS"
fi
chmod 600 "$PASS"
if [[ ! -f "$KS" ]]; then keytool -genkeypair -noprompt -keystore "$KS" -storepass:file "$PASS" -alias lithocode -dname 'CN=Lithocode Release' -keyalg RSA -keysize 3072 -validity 10000; chmod 600 "$KS"; fi
SIGNED="$OUT/lithocode-$VERSION.apk"
"$TOOLS/apksigner" sign --ks "$KS" --ks-key-alias lithocode --ks-pass "file:$PASS" --out "$SIGNED" "$WORK/aligned.apk"
"$TOOLS/apksigner" verify --verbose "$SIGNED"
echo "Built and verified $SIGNED"