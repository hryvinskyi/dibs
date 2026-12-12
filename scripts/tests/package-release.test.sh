#!/usr/bin/env bash
# Runs the real scripts/package-release.sh on stand-in binaries for a Unix and a Windows target, and
# reads the archives back with tar and unzip: their names, the paths of their members, the bytes of
# the binaries, and the SHA256SUMS written beside them.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
script="$here/../package-release.sh"
# shellcheck source=harness.sh
. "$here/harness.sh"

for tool in tar unzip; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "$tool is needed to read the archives back." >&2
    exit 1
  fi
done

# verify_sums <dir>: checks every archive <dir>/SHA256SUMS lists, by the name it lists.
verify_sums() {
  if command -v sha256sum >/dev/null 2>&1; then
    (cd "$1" && sha256sum -c SHA256SUMS)
  else
    (cd "$1" && shasum -a 256 -c SHA256SUMS)
  fi
}

version=1.2.3
unix=x86_64-unknown-linux-gnu
windows=x86_64-pc-windows-msvc

# Stand-in binaries, as a build artifact arrives: not executable, named as the build names them.
built="$scratch/built"
mkdir -p "$built/$unix" "$built/$windows"
printf 'the unix binary\n' >"$built/$unix/yw"
printf 'the windows binary\n' >"$built/$windows/yw.exe"
chmod 644 "$built/$unix/yw" "$built/$windows/yw.exe"

out="$scratch/release"
check "both targets are packaged" 0 "$script" "$version" "$out" \
  "$unix" "$built/$unix/yw" "$windows" "$built/$windows/yw.exe"

# A Unix target: a tarball under each name, each holding one regular, executable file.
for name in yw dibs; do
  archive="$out/$name-$version-$unix.tar.gz"
  check "the $name archive for $unix is a tarball" 0 test -f "$archive"
  check "it holds $name-$version-$unix/$name as a regular file, the only kind a 0.1.x self-update reads" 0 \
    sh -c "tar -tzvf '$archive' | grep -E '^-[^ ]* .* $name-$version-$unix/$name\$'"
  unpacked="$scratch/unpacked-$name-$unix"
  mkdir -p "$unpacked"
  tar -xzf "$archive" -C "$unpacked" 2>/dev/null || true
  check "the $name binary is the built one, byte for byte" 0 cmp "$built/$unix/yw" "$unpacked/$name-$version-$unix/$name"
  check "and is executable, though the built file was not" 0 test -x "$unpacked/$name-$version-$unix/$name"
done
check "the yw archive carries the licence" 0 test -f "$scratch/unpacked-yw-$unix/yw-$version-$unix/LICENSE"

# A Windows target: a zip under each name, each holding the .exe.
for name in yw dibs; do
  archive="$out/$name-$version-$windows.zip"
  check "the $name archive for $windows is a zip" 0 unzip -Z1 "$archive"
  expect_output "it holds $name-$version-$windows/$name.exe" "$name-$version-$windows/$name.exe"
  unzip -p "$archive" "$name-$version-$windows/$name.exe" >"$scratch/$name.exe" 2>/dev/null || true
  check "the $name.exe is the built one, byte for byte" 0 cmp "$built/$windows/yw.exe" "$scratch/$name.exe"
done

# The checksums: every archive by its bare name, and nothing else in the output directory.
check "SHA256SUMS verifies every archive it lists" 0 verify_sums "$out"
for archive in "yw-$version-$unix.tar.gz" "dibs-$version-$unix.tar.gz" "yw-$version-$windows.zip" "dibs-$version-$windows.zip"; do
  expect_output "it lists $archive" "$archive: OK"
done
expected="$(printf '%s\n' SHA256SUMS "yw-$version-$unix.tar.gz" "dibs-$version-$unix.tar.gz" \
  "yw-$version-$windows.zip" "dibs-$version-$windows.zip" | sort | tr '\n' ' ')"
check "the output directory holds the four archives and SHA256SUMS, and nothing else" 0 \
  test "$(cd "$out" && ls -A | sort | tr '\n' ' ')" = "$expected"
check "SHA256SUMS has one line for each archive" 0 test "$(wc -l <"$out/SHA256SUMS" | tr -d ' ')" = 4

finish
