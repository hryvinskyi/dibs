#!/bin/sh
# Packages the built yw binaries of a release, and writes the SHA256SUMS that lists the archives.
#
#   package-release.sh <version> <output dir> <target> <binary> [<target> <binary>...]
#
# For each target, it writes two archives into <output dir>, with the same binary in both:
#   yw-<version>-<target>.tar.gz     holding yw-<version>-<target>/yw, LICENSE and README.md
#   dibs-<version>-<target>.tar.gz   holding dibs-<version>-<target>/dibs, LICENSE and README.md
# For a Windows target (its triple holds `-windows-`), each is a .zip, and the binary is yw.exe or
# dibs.exe. The dibs archive is the one a `dibs self-update` of 0.1.x looks for. <binary> is the
# built file, whatever its name and mode; it is packaged executable.
#
# SHA256SUMS lists every archive written, by its bare name, as sha256sum writes it. Nothing else is
# left in <output dir>, which must not exist yet or be empty.
set -eu

die() {
  printf 'package-release: %s\n' "$*" >&2
  exit 1
}

[ "$#" -ge 4 ] && [ $(($# % 2)) -eq 0 ] ||
  die "usage: package-release.sh <version> <output dir> <target> <binary> [<target> <binary>...]"

version="$1"
out="$2"
shift 2

case "$version" in
  '' | *[!0-9A-Za-z.+-]*) die "'$version' is not a release version." ;;
esac

root="$(cd "$(dirname "$0")/.." && pwd)"
for file in LICENSE README.md; do
  [ -f "$root/$file" ] || die "$root/$file is missing."
done

mkdir -p "$out"
[ -z "$(ls -A "$out")" ] || die "$out is not empty."
out="$(cd "$out" && pwd)"

# The archives list only the files staged for them, never extended attributes of the build machine.
COPYFILE_DISABLE=1
export COPYFILE_DISABLE

stage="$(mktemp -d "${TMPDIR:-/tmp}/yw-package.XXXXXX")" || die "could not make a temporary directory."
trap 'rm -rf "$stage"' EXIT
trap 'exit 1' HUP INT TERM

# sha256_line <archive name>: the archive's line of SHA256SUMS.
sha256_line() {
  if command -v sha256sum >/dev/null 2>&1; then
    (cd "$out" && sha256sum "$1")
  elif command -v shasum >/dev/null 2>&1; then
    (cd "$out" && shasum -a 256 "$1")
  else
    die "sha256sum or shasum is needed to list the archives' checksums."
  fi
}

# pack <name> <target> <binary>: writes the archive of <binary> under <name>, and prints its file name.
pack() {
  name="$1"
  target="$2"
  case "$target" in
    *-windows-*) program="$name.exe" format=zip ;;
    *) program="$name" format=tar.gz ;;
  esac
  dir="$name-$version-$target"
  mkdir "$stage/$dir"
  cp "$3" "$stage/$dir/$program"
  chmod 755 "$stage/$dir/$program"
  cp "$root/LICENSE" "$root/README.md" "$stage/$dir/"
  archive="$dir.$format"
  case "$format" in
    zip)
      command -v zip >/dev/null 2>&1 || die "zip is needed to package $target."
      (cd "$stage" && zip -q -r -X "$out/$archive" "$dir")
      ;;
    tar.gz)
      tar -czf "$out/$archive" -C "$stage" "$dir"
      ;;
  esac
  printf '%s\n' "$archive"
}

: >"$stage/sums"
while [ "$#" -gt 0 ]; do
  target="$1"
  binary="$2"
  shift 2
  case "$target" in
    '' | *[!0-9A-Za-z_.-]*) die "'$target' is not a target triple." ;;
  esac
  [ -f "$binary" ] || die "the binary for $target, $binary, is not a file."
  for name in yw dibs; do
    archive="$(pack "$name" "$target" "$binary")"
    sha256_line "$archive" >>"$stage/sums"
  done
done
mv "$stage/sums" "$out/SHA256SUMS"
