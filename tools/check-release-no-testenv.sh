#!/bin/sh
# CI guard: the RELEASE binary must not contain any test-only override
# strings. testenv::var compiles out unless debug_assertions/testing, so a
# release build carrying these strings means the gating broke.
set -e
cd "$(dirname "$0")/.."
BIN=target/x86_64-pc-windows-gnu/release/silvernia.exe
if [ ! -f "$BIN" ]; then
  echo "building release binary first..."
  cargo build --release --target x86_64-pc-windows-gnu -p silvernia
fi
fail=0
for needle in SILVERNIA_SP_UPDATE_PUBKEY SILVERNIA_SP_UPDATE_BASE SILVERNIA_DL_EXTRA_HOSTS SILVERNIA_GB_API_BASE SILVERNIA_NEXUS_GRAPHQL SILVERNIA_NEXUS_API_BASE SILVERNIA_TRANSLATE_BASE SILVERNIA_RESOURCES AZUR_USERDATA; do
  if grep -q -a "$needle" "$BIN"; then
    echo "FAIL: release binary contains test override string: $needle"
    fail=1
  fi
done
if [ "$fail" = 0 ]; then
  echo "OK: release binary contains no test-only override strings"
fi
exit $fail
