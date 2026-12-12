#!/usr/bin/env bash
# Runs the real scripts/install.ps1 under pwsh against a release served over local HTTP, laid out the
# way GitHub lays out downloads, its Windows archive and SHA256SUMS written by the real
# scripts/package-release.sh. LOCALAPPDATA points into a temp directory, and the script is told to
# change the PATH of its own process instead of the user's. pwsh must be installed.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
script="$here/../install.ps1"
package="$here/../package-release.sh"
# shellcheck source=harness.sh
. "$here/harness.sh"

unset YW_INSTALL_DIR DIBS_INSTALL_DIR YW_RELEASE_URL DIBS_RELEASE_URL YW_VERSION DIBS_VERSION

for tool in pwsh python3 zip; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "$tool is needed to run install.ps1 here; install it." >&2
    exit 1
  fi
done

# The release 0.2.0, whose yw.exe holds the bytes "new".
release="$scratch/release"
built="$scratch/built"
mkdir -p "$built" "$release/download"
printf 'new' >"$built/yw.exe"
"$package" 0.2.0 "$release/download/v0.2.0" x86_64-pc-windows-msvc "$built/yw.exe" >/dev/null

port="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
(cd "$release" && exec python3 -m http.server "$port" --bind 127.0.0.1 >/dev/null 2>&1) &
server=$!
trap 'kill "$server" 2>/dev/null || true; wait "$server" 2>/dev/null || true; rm -rf "$scratch"' EXIT
for _ in $(seq 1 50); do
  python3 -c "import socket; socket.create_connection(('127.0.0.1', $port), 1)" 2>/dev/null && break
  sleep 0.1
done

# install <LOCALAPPDATA> <user PATH>: runs the script with those. The script reads the variable
# Path, which names the user PATH on Windows and is a variable of its own here.
install() {
  env LOCALAPPDATA="$1" PATH="$2:$PATH" Path="$2" PROCESSOR_ARCHITECTURE=AMD64 YW_VERSION=0.2.0 \
    YW_RELEASE_URL="http://127.0.0.1:$port" YW_PATH_SCOPE=Process \
    pwsh -NoProfile -NonInteractive -File "$script"
}

# holds <description> <file> <content>: the file holds exactly the content.
holds() {
  if [ -f "$2" ] && [ "$(cat "$2")" = "$3" ]; then
    passed=$((passed + 1))
    echo "ok   - $1"
  else
    failed=$((failed + 1))
    echo "FAIL - $1 ($2 does not hold '$3')"
  fi
}

# absent <description> <path>: nothing is there.
absent() {
  if [ -e "$2" ]; then
    failed=$((failed + 1))
    echo "FAIL - $1 ($2 exists)"
  else
    passed=$((passed + 1))
    echo "ok   - $1"
  fi
}

# The scratch directory as the script will spell it, with no doubled separators.
real="$(cd "$scratch" && pwd)"

# A 0.1.x install in Programs\dibs, which is on the user's PATH, and no Programs\yw.
older="$real/older"
mkdir -p "$older/Programs/dibs"
printf 'old' >"$older/Programs/dibs/dibs.exe"
check "an install beside a 0.1.x install succeeds" 0 install "$older" "$older/Programs/dibs"
holds "it replaces dibs.exe where the 0.1.x install put it" "$older/Programs/dibs/dibs.exe" new
holds "it puts yw.exe beside it" "$older/Programs/dibs/yw.exe" new
absent "it creates no second directory" "$older/Programs/yw"
expect_output "it names the directory it installed into" "$older/Programs/dibs"
expect_no_output "it adds nothing to a PATH that already holds the directory" "to your user PATH"

# Nothing installed before.
fresh="$real/fresh"
mkdir -p "$fresh"
check "a first install succeeds" 0 install "$fresh" "$scratch"
holds "it puts yw.exe in Programs\\yw" "$fresh/Programs/yw/yw.exe" new
holds "it puts dibs.exe beside it" "$fresh/Programs/yw/dibs.exe" new
absent "it creates no Programs\\dibs" "$fresh/Programs/dibs"
expect_output "it adds Programs\\yw to the PATH" "Added $fresh/Programs/yw to your user PATH"

# An empty Programs\dibs left behind holds no 0.1.x install: the install goes to Programs\yw.
leftover="$real/leftover"
mkdir -p "$leftover/Programs/dibs"
check "an install beside an empty Programs\\dibs succeeds" 0 install "$leftover" "$scratch"
holds "it puts yw.exe in Programs\\yw" "$leftover/Programs/yw/yw.exe" new
absent "it puts nothing in the empty Programs\\dibs" "$leftover/Programs/dibs/yw.exe"

# Both directories exist: Programs\yw is the one in use.
both="$real/both"
mkdir -p "$both/Programs/yw" "$both/Programs/dibs"
printf 'old' >"$both/Programs/dibs/dibs.exe"
check "an install with both directories present succeeds" 0 install "$both" "$both/Programs/yw"
holds "it installs into Programs\\yw" "$both/Programs/yw/yw.exe" new
holds "it leaves Programs\\dibs alone" "$both/Programs/dibs/dibs.exe" old

finish
