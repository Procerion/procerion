#!/usr/bin/env bash
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$root"
. /etc/os-release
if [[ "$ID" != debian || "$VERSION_ID" != 13 || "$(dpkg --print-architecture)" != amd64 ]]; then
  echo 'This build requires Debian 13 amd64.' >&2
  exit 1
fi
version=$(python3 -c 'import tomllib; print(tomllib.load(open("crates/studio/Cargo.toml", "rb"))["package"]["version"])')
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 1
output="$root/target/debian13"
mkdir -p "$output"
# Keep the first build within small runner disk budgets.
export CARGO_PROFILE_DEV_DEBUG=0
export CARGO_PROFILE_TEST_DEBUG=0
export CARGO_INCREMENTAL=0
cargo test --locked --manifest-path crates/studio/Cargo.toml plcopen
cargo test --locked --manifest-path crates/studio/Cargo.toml library_repository
cargo clean --manifest-path crates/studio/Cargo.toml --profile dev
cargo build --locked --release --manifest-path crates/studio/Cargo.toml

# Each build gets a fresh staging directory; do not package host/user data.
stage=$(mktemp -d "$output/stage.XXXXXXXX")
name="procerion-logic-studio-${version}-debian13-amd64"
package="$stage/$name"
mkdir -p "$package/bin"
git archive HEAD -- packages libraries templates themes scripts LICENSE-MIT LICENSE-APACHE NOTICE | tar -x -C "$package"
install -m 755 crates/studio/target/release/plc-studio "$package/bin/plc-studio"
cat > "$package/procerion-logic-studio" <<'LAUNCHER'
#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
cd "$root"
exec "$root/bin/plc-studio" "$@"
LAUNCHER
chmod 755 "$package/procerion-logic-studio"
{
  printf 'Procerion Logic Studio %s\nSource commit: ' "$version"
  git rev-parse HEAD
  rustc --version
  cargo --version
  cat /etc/os-release
  printf '\nDynamic dependencies:\n'
  ldd "$package/bin/plc-studio"
} > "$package/BUILD-INFO.txt"
if grep -q 'not found' "$package/BUILD-INFO.txt"; then
  echo 'Missing dynamic dependencies; refusing to package.' >&2
  exit 1
fi
cat > "$package/README-DEBIAN.txt" <<'README'
Extract this archive to a writable directory and run ./procerion-logic-studio.
Use --nosplash to skip the startup splash. Run inside a graphical desktop.
The launcher keeps bundled packages, libraries, templates and themes available.
Git features require git. A Secret Service/keyring provider is needed for stored credentials.
GUI source-to-runtime builds currently use the Windows PowerShell bridge and are
not supported on Linux yet; project editing and XML interchange are separate.
This archive does not install a compiler toolchain or connect/deploy to a PLC.
See BUILD-INFO.txt for the exact build and dynamic library dependencies.
README
tar -czf "$output/$name.tar.gz" -C "$stage" "$name"
(cd "$output" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
printf 'Built %s/%s.tar.gz\n' "$output" "$name"
