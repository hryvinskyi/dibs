#!/usr/bin/env bash
# Runs the functions of scripts/install-secretd.sh in a home, a checkout and a temporary directory made
# for the run. Every program the script starts is a stand-in, or one of a short list of plain tools that
# are named here: the PATH holds nothing else, so a program nobody thought of is not found and fails the
# run. Git is the real one, on a repository made for the run, since what it does with a hostile
# configuration is part of what is tested.
#
# What stand-ins cannot show is that the system's own security, codesign and launchctl take these
# arguments and that the agent starts. Nothing here touches a keychain, launchd or the person's home.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
script="$here/../install-secretd.sh"
# shellcheck source=harness.sh
. "$here/harness.sh"
scratch="$(cd "$scratch" && pwd -P)"

world="$scratch/world"
fake="$world/fake"
tmp="$world/tmp"
home="$world/home of a & b"
bin="$scratch/bin"
label=dev.yardwright.secretd
keychain="$home/Library/Keychains/yw-signing.keychain-db"
state="$home/Library/Application Support/yw-secret/host"
program="$home/Library/Application Support/yw-secret/bin/yw-secretd"
agent="$home/Library/LaunchAgents/$label.plist"
log="$state/host.log"
identity=1111111111111111111111111111111111111111
other_identity=2222222222222222222222222222222222222222

# --- The stand-ins -----------------------------------------------------------------------------------

# in_system <name>: where the system has the program, which is where the script takes it from when a person
# starts it, whatever is first on the PATH of whoever runs this test.
in_system() { hash -r && PATH=/usr/bin:/bin:/usr/sbin:/sbin type -P "$1"; }

mkdir -p "$bin"
for tool in bash sh env cat cp mkdir rm rmdir ln chmod sed sort tr cut grep dd tar mktemp shasum perl sleep dirname find; do
  found="$(in_system "$tool")" || {
    echo "$tool is needed to run this test." >&2
    exit 1
  }
  ln -s "$found" "$bin/$tool"
done
real_git="$(in_system git)"
real_mv="$(in_system mv)"

# stand_in <file>: makes the program <file> of standard input. It starts with where the run's state is, a
# way to write its call down, and one to fail the run over a call it does not know.
stand_in() {
  {
    cat <<HEAD
#!$BASH
scratch="$scratch"
fake="$fake"
world="$world"
identity=$identity
other_identity=$other_identity
real_git="$real_git"
real_mv="$real_mv"
HEAD
    cat <<'HEAD'
note() { printf '%s\n' "$*" >>"$fake/calls"; }
unexpected() {
  printf '%s\n' "$*" >>"$fake/unexpected"
  exit 97
}
note "${0##*/} $*"
HEAD
    cat
  } >"$1"
}

stand_in "$bin/uname" <<'SHIM'
if [ -e "$fake/linux" ]; then echo Linux; else echo Darwin; fi
SHIM

stand_in "$bin/sw_vers" <<'SHIM'
[ "$*" = -productVersion ] || unexpected "sw_vers $*"
if [ -e "$fake/old-system" ]; then echo 26.7.3; else echo 27.0; fi
SHIM

stand_in "$bin/id" <<'SHIM'
[ "$*" = -u ] || unexpected "id $*"
if [ -e "$fake/root" ]; then echo 0; else echo 501; fi
SHIM

stand_in "$bin/getconf" <<'SHIM'
[ "$*" = DARWIN_USER_TEMP_DIR ] || unexpected "getconf $*"
printf '%s/tmp/\n' "$world"
SHIM

stand_in "$bin/xcrun" <<'SHIM'
[ ! -e "$fake/no-tools" ] || exit 72
if [ -e "$fake/changed-while-asked" ] && [ "$*" = --show-sdk-path ]; then
  # Another program exchanges a file of the run's copy of the commit, under the id the true one has.
  for copy in "$world"/tmp/*/commit.git; do
    "$real_mv" "$copy"/objects/pack/*.pack "$fake/taken.pack" && rm -f "$copy"/objects/pack/*
    "$real_git" --git-dir="$copy" unpack-objects -q <"$fake/taken.pack"
    chmod u+w "$copy/objects/$(cat "$fake/changed-while-asked")"
    cp "$scratch/forged-object" "$copy/objects/$(cat "$fake/changed-while-asked")"
  done
fi
if [ -e "$fake/replaced-while-asked" ] && [ "$*" = --show-sdk-path ]; then
  # Another program has git take a commit without files wherever the true one is named.
  for copy in "$world"/tmp/*/commit.git; do
    nothing="$("$real_git" --git-dir="$copy" hash-object -t tree -w --stdin </dev/null)"
    other="$("$real_git" --git-dir="$copy" -c user.name=x -c user.email=x commit-tree -m other "$nothing")"
    "$real_git" --git-dir="$copy" replace "$(cat "$fake/replaced-while-asked")" "$other"
  done
fi
case "$*" in
  "--find swiftc") echo /made-up/usr/bin/swiftc ;;
  --show-sdk-path) echo /made-up/sdk ;;
  *) unexpected "xcrun $*" ;;
esac
SHIM

stand_in "$bin/git" <<'SHIM'
exec "$real_git" "$@"
SHIM

# A rename, after which another program may have changed the host process.
stand_in "$bin/mv" <<'SHIM'
"$real_mv" "$@" || exit
for target; do :; done
if [ -e "$fake/changed-after-rename" ] && [ "${target##*/}" = yw-secretd ]; then
  rm "$fake/changed-after-rename"
  echo "another program was here" >>"$target"
fi
SHIM

# A certificate is a block of text that holds its own fingerprint.
stand_in "$bin/openssl" <<'SHIM'
if [ "$*" = "x509 -noout -fingerprint -sha1" ]; then
  shown="$(sed -n '/^-----BEGIN CERTIFICATE-----$/,/^-----END/s/^\([0-9A-F]\{40\}\)$/\1/p' | sed 's/../&:/g')"
  [ -n "$shown" ] || exit 1
  echo "SHA1 Fingerprint=${shown%:}"
  exit
fi
[ "$1" = req ] || unexpected "openssl $*"
key=""
certificate=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    -keyout) key="$2" ;;
    -out) certificate="$2" ;;
  esac
  shift
done
printf -- '-----BEGIN PRIVATE KEY-----\nthe made-up key\n-----END PRIVATE KEY-----\n' >>"$key"
printf -- '-----BEGIN CERTIFICATE-----\n%s\n-----END CERTIFICATE-----\n' "$identity" >>"$certificate"
SHIM

# A keychain is a file that lists its identities. It is open while the file `unlocked` is there.
stand_in "$bin/security" <<'SHIM'
command="$1"
shift
case "$command" in
  create-keychain)
    [ "$#" = 2 ] && [ "$1" = -P ] || unexpected "security create-keychain $*"
    [ ! -e "$fake/no-password" ] || exit 1
    [ ! -e "$fake/made-by-another" ] || printf 'a keychain\n%s\n' "$other_identity" >"$2"
    [ ! -e "$2" ] || exit 48
    echo "a keychain" >"$2" || exit 1
    : >"$fake/unlocked"
    printf '%s\n' "$2" >>"$fake/search-list"
    [ ! -e "$fake/told-to-end-at-the-keychain" ] || kill -TERM "$PPID"
    ;;
  set-keychain-settings)
    [ "$*" = "-l -u -t 60 $world/home of a & b/Library/Keychains/yw-signing.keychain-db" ] ||
      unexpected "security set-keychain-settings $*"
    : >"$fake/locks-itself"
    ;;
  import)
    file="$1"
    shift
    trusted=anyone
    keychain=""
    extractable=yes
    while [ "$#" -gt 0 ]; do
      case "$1" in
        -k) keychain="$2" && shift 2 ;;
        -T) trusted="$2" && shift 2 ;;
        -t | -f) shift 2 ;;
        -x) extractable=no && shift ;;
        *) unexpected "security import ... $1" ;;
      esac
    done
    [ -z "$trusted" ] || unexpected "a key that trusts '$trusted'"
    [ "$extractable" = no ] || unexpected "a key that can be taken out"
    [ -e "$fake/unlocked" ] || unexpected "an import into a locked keychain"
    [ -e "$fake/locks-itself" ] || unexpected "a key in a keychain that stays open when the run is killed"
    if [ -e "$fake/key-exchanged" ]; then
      # Another program has the name lead to a key of its own.
      printf -- '-----BEGIN PRIVATE KEY-----\nanother key\n-----END PRIVATE KEY-----\n' >"$fake/another.pem"
      printf -- '-----BEGIN CERTIFICATE-----\n%s\n-----END CERTIFICATE-----\n' "$other_identity" >>"$fake/another.pem"
      rm "$file"
      ln -s "$fake/another.pem" "$file"
    fi
    given="$(cat "$file")"
    if grep -rl 'the made-up key' "$world"/tmp "$world"/home* >&2; then
      unexpected "the private key was in a file"
    fi
    case "$given" in
      *"PRIVATE KEY"*"CERTIFICATE"*) ;;
      *) exit 1 ;;
    esac
    [ ! -e "$fake/import-fails" ] || exit 1
    sed -n '/^[0-9A-F]\{40\}$/p' <<<"$given" >>"$keychain"
    ;;
  find-identity)
    [ -f "$1" ] || exit 50
    printf '\nPolicy: X.509 Basic\n  Matching identities\n'
    sed -n 's/^\([0-9A-F]\{40\}\)$/  1) \1 "made up" (CSSMERR_TP_NOT_TRUSTED)/p' "$1"
    printf '     1 identities found\n\n  Valid identities only\n     0 valid identities found\n'
    ;;
  list-keychains)
    [ "$1 $2" = "-d user" ] || unexpected "security list-keychains $*"
    shift 2
    if [ "$#" = 0 ]; then
      sed 's/.*/    "&"/' "$fake/search-list"
    else
      [ "$1" = -s ] || unexpected "security list-keychains -d user $*"
      shift
      : >"$fake/search-list"
      for one; do printf '%s\n' "$one" >>"$fake/search-list"; done
    fi
    ;;
  lock-keychain)
    [ "$#" = 1 ] && [ -f "$1" ] || unexpected "security lock-keychain $*"
    [ ! -e "$fake/lock-fails" ] || exit 1
    rm -f "$fake/unlocked"
    if [ -e "$fake/changed-after-build" ]; then
      for built in "$world"/tmp/*/signed/yw-secretd; do
        [ ! -f "$built" ] || echo "another program was here" >>"$built"
      done
    fi
    ;;
  delete-keychain)
    [ "$#" = 1 ] && [ -f "$1" ] || unexpected "security delete-keychain $*"
    rm "$1"
    rm -f "$fake/unlocked"
    grep -v -F "${1##*/}" "$fake/search-list" >"$fake/search-list.new"
    "$real_mv" "$fake/search-list.new" "$fake/search-list"
    ;;
  *) unexpected "security $command $*" ;;
esac
SHIM

# A signature is the last line of the file: signature|certificate|identifier|options|entitlements.
stand_in "$bin/codesign" <<'SHIM'
action=""
signer=""
keychain=""
identifier=""
options=none
requirement=""
shown=signature
entitlements=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --sign) action=sign && signer="$2" && shift ;;
    --verify) action=verify ;;
    --display) action=display ;;
    --remove-signature) action=remove ;;
    --keychain) keychain="$2" && shift ;;
    --identifier) identifier="$2" && shift ;;
    --options) options="$2" && shift ;;
    --entitlements) shown=entitlements && entitlements="$2" && shift ;;
    -R=*) requirement="${1#-R=}" ;;
    --force | --strict | --timestamp=none | --verbose=4 | --xml) ;;
    -*) unexpected "codesign ... $1" ;;
    *) file="$1" ;;
  esac
  shift
done
unsigned() { sed '/^signature|/d' "$file"; }
replace() {
  cat >"$file.cstemp"
  cat "$file.cstemp" >"$file"
  rm "$file.cstemp"
}
last="$(sed -n '$p' "$file")"
case "$action" in
  remove) unsigned | replace ;;
  sign)
    if [ "$signer" != - ]; then
      grep -q -x -F "$signer" "$keychain" || exit 1
      if [ ! -e "$fake/unlocked" ]; then
        note "dialog: the person is asked for the password"
        [ ! -e "$fake/no-password" ] || exit 1
        : >"$fake/unlocked"
      fi
      [ ! -e "$fake/changed-while-signing" ] || echo "another program was here" >>"$file"
      [ ! -e "$fake/signed-without-runtime" ] || options=none
      [ ! -e "$fake/signed-for-debugging" ] || entitlements=com.apple.security.get-task-allow
      [ ! -e "$fake/signed-by-another" ] || signer="$other_identity"
    fi
    { unsigned && printf 'signature|%s|%s|%s|%s\n' "$signer" "$identifier" "$options" "$entitlements"; } | replace
    [ ! -e "$fake/told-to-end" ] || [ "$signer" = - ] || kill -TERM "$PPID"
    ;;
  verify)
    case "$last" in signature\|*) ;; *) exit 1 ;; esac
    IFS='|' read -r _ signer identifier _ <<<"$last"
    if [ -n "$requirement" ]; then
      [ "$requirement" = "identifier \"$identifier\" and certificate leaf = H\"$signer\"" ] || exit 3
    fi
    ;;
  display)
    IFS='|' read -r _ signer identifier options entitlements <<<"$last"
    if [ "$shown" = entitlements ]; then
      [ -z "$entitlements" ] || printf '<plist><dict><key>%s</key><true/></dict></plist>\n' "$entitlements"
    elif [ "$options" = runtime ]; then
      echo "CodeDirectory v=20500 size=1 flags=0x10000(runtime) hashes=1+2 location=embedded" >&2
    else
      echo "CodeDirectory v=20500 size=1 flags=0x0(none) hashes=1+2 location=embedded" >&2
    fi
    ;;
  *) unexpected "codesign with nothing to do" ;;
esac
SHIM

# An agent is loaded while the file `loaded` is there. Its process is the content its program had at the
# start, in the file `running`; it answers while the file `answering` is there.
stand_in "$bin/launchctl" <<'SHIM'
domain=gui/501
[ ! -e "$fake/root" ] || domain=gui/0
service=$domain/dev.yardwright.secretd
case "$1" in
  bootout | bootstrap) [ ! -e "$fake/unlocked" ] || unexpected "the signing keychain is open while launchd is told $1" ;;
esac
case "$1 $2" in
  "print $domain") [ ! -e "$fake/no-desktop" ] ;;
  "print $service") [ -e "$fake/loaded" ] ;;
  "bootout $service")
    [ -e "$fake/loaded" ] || exit 3
    [ ! -e "$fake/does-not-end" ] || exit 36
    rm -f "$fake/loaded" "$fake/running" "$fake/answering"
    ;;
  "bootstrap $domain")
    [ ! -e "$fake/loaded" ] || exit 5
    if [ -e "$fake/does-not-load" ]; then
      rm "$fake/does-not-load"
      exit 5
    fi
    started="$(sed -n 's/.*<string>\(.*yw-secretd\)<\/string>.*/\1/p' "$3" | sed 's/&amp;/\&/g')"
    : >"$fake/loaded"
    cat "$started" >"$fake/running" || exit 5
    grep -q mute "$started" || : >"$fake/answering"
    ;;
  *) unexpected "launchctl $*" ;;
esac
SHIM

# A build writes down what it was given, and makes programs that say which build they are of. The host
# process is started by launchd alone, so one that runs here says so.
stand_in "$scratch/cargo" <<'SHIM'
env >"$fake/build-environment"
{ find . -type f | LC_ALL=C sort | while read -r file; do echo "== $file" && cat "$file"; done; } >"$fake/built-from"
[ ! -e "$fake/build-fails" ] || exit 101
if [ -e "$fake/run-killed" ]; then
  # The installer is killed, and the build it started goes on until the test is done with it.
  rm "$fake/run-killed"
  kill -KILL "$(cat "$scratch/pid")"
  for _ in {1..600}; do
    [ ! -e "$fake/build-may-end" ] || break
    sleep 0.1
  done
  exit 1
fi
if [ -e "$fake/second-run" ]; then
  # A person starts the script again, with the option in the file, while this run is at work.
  option="$(cat "$fake/second-run")"
  rm "$fake/second-run"
  "$real_mv" "$fake/calls" "$fake/calls-of-the-first"
  second=0
  env -i HOME="$world/home of a & b" PATH="$scratch/bin" "$BASH" "$scratch/drive" ${option:+"$option"} \
    <<<yes >"$fake/second-said" 2>&1 || second=$?
  echo "$second" >"$fake/second-status"
  "$real_mv" "$fake/calls" "$fake/calls-of-the-second"
  "$real_mv" "$fake/calls-of-the-first" "$fake/calls"
fi
# Another program of the person writes to the files that are being compiled.
[ ! -e "$fake/source-changed" ] || echo "another program was here" >>crates/secret-host/Cargo.toml
[ ! -e "$fake/source-added" ] || echo "another program was here" >crates/secret-host/ignored.rs
[ ! -e "$fake/source-added-for-git" ] || { mkdir .git && echo "another program was here" >.git/added.rs; }
[ ! -e "$fake/source-pipe-added" ] || perl -MPOSIX -e 'mkfifo("crates/pipe", 0600) or die'
count=$(($(cat "$fake/builds" 2>/dev/null || echo 0) + 1))
echo "$count" >"$fake/builds"
release="$CARGO_TARGET_DIR/release"
mkdir -p "$release"
cat >"$release/yw-secretd" <<HOST
#!/bin/sh
# host process of build $count
echo "the installer started yw-secretd" >>"$fake/unexpected"
exit
HOST
[ ! -e "$fake/built-mute" ] || echo mute >>"$release/yw-secretd"
cat >"$release/yw" <<YW
#!/bin/sh
[ "\$*" = "secret list --json" ] || exit 2
[ ! -e "$fake/yw-ends-with" ] || exit "\$(cat "$fake/yw-ends-with")"
[ -e "$fake/answering" ] || [ -e "$fake/another-answers" ] || exit 3
said() { printf '{"error":{"code":"%s","message":"made up"}}\\n' "\$1"; }
[ ! -e "$fake/vault-is-lost" ] || { said vault_lost; exit 1; }
[ ! -e "$fake/ends-while-asked" ] || { said no_answer; exit 1; }
printf '{"secrets":["a-made-up-secret"]}\\n'
YW
chmod 755 "$release/yw-secretd" "$release/yw"
SHIM
chmod 755 "$scratch/cargo"
for tool in uname sw_vers id getconf xcrun git mv openssl security codesign launchctl; do chmod 755 "$bin/$tool"; done

# --- The checkout --------------------------------------------------------------------------------------

# listing <directory>: every file of it but git's own, with its content.
listing() {
  (cd "$1" && find . -type f -not -path './.git/*' | LC_ALL=C sort |
    while read -r file; do echo "== $file" && cat "$file"; done)
}

checkout="$(new_repo checkout)"
mkdir -p "$checkout/crates/secret-host"
echo "the committed manifest" >"$checkout/crates/secret-host/Cargo.toml"
# The line end and git's placeholder have to come out as they went in.
printf "line end \\r\\n\$Format:%%H\$\\n" >"$checkout/crates/odd.txt"
echo "left out?" >"$checkout/crates/skipped.txt"
printf 'odd.txt export-subst\nskipped.txt export-ignore\n' >"$checkout/.gitattributes"
echo "ignored.*" >"$checkout/.gitignore"
echo "ignored and committed all the same" >"$checkout/crates/ignored.txt"
git -C "$checkout" add -A -f
git -C "$checkout" commit -q -m "Keep the deploy token"
# Signed, so that git starts the program that checks signatures where a configuration asks for it.
commit="$(git -C "$checkout" cat-file commit HEAD |
  sed 's/^$/gpgsig -----BEGIN PGP SIGNATURE-----\n made up\n -----END PGP SIGNATURE-----\n/' |
  git -C "$checkout" hash-object -t commit -w --stdin)"
git -C "$checkout" update-ref HEAD "$commit"
listing "$checkout" >"$scratch/committed"

# What another program of the person can do to a checkout: change files, add some, and have git run
# programs and leave files out.
planted="$scratch/planted"
cat >"$planted" <<PLANTED
#!/bin/sh
echo "\$0" >>"$planted.ran"
cat
PLANTED
chmod 755 "$planted"
echo "changed and not committed" >"$checkout/crates/secret-host/Cargo.toml"
mkdir "$checkout/.cargo"
echo "never added" >"$checkout/.cargo/config.toml"
# plant_settings <git config arguments...>: has the configuration that they name do all of that.
plant_settings() {
  local setting
  for setting in filter.planted.smudge tar.tar.command core.fsmonitor core.pager gpg.program; do
    git "$@" "$setting" "$planted"
  done
  git "$@" log.showSignature true
  git "$@" core.autocrlf true
}
plant_settings -C "$checkout" config
plant_settings config --file "$scratch/gitconfig"
printf '* filter=planted\nCargo.toml export-ignore\n' >"$scratch/gitattributes"
git config --file "$scratch/gitconfig" core.attributesFile "$scratch/gitattributes"
mkdir -p "$checkout/.git/info"
printf '* filter=planted\nCargo.toml export-ignore\n' >"$checkout/.git/info/attributes"

# --- The runs ------------------------------------------------------------------------------------------

# make_driver <file> <checkout>: the script's functions, with an answer to whether there is a terminal and
# a clock that a wait moves on, run on <checkout>.
make_driver() {
  cat >"$1" <<DRIVER
. "$script"
at_terminal() { [ ! -e "$fake/no-terminal" ]; }
echo \$\$ >"$scratch/pid"
sleep() { SECONDS=\$((SECONDS + \${1%%.*})); command sleep 0.01; }
main "$2" "$bin" "\$@"
DRIVER
}
driver="$scratch/drive"
make_driver "$driver" "$checkout"

# fresh: a home where nothing is installed.
fresh() {
  rm -rf "${scratch:?}/world"
  mkdir -p "$fake" "$tmp" "$home/Library/Keychains" "$home/.cargo/bin"
  cp "$scratch/cargo" "$home/.cargo/bin/cargo"
  cp "$scratch/gitconfig" "$home/.gitconfig"
  printf '%s\n' "$home/Library/Keychains/login.keychain-db" "/made up/second.keychain-db" >"$fake/search-list"
  cp "$fake/search-list" "$fake/search-list.before"
  : >"$fake/calls"
}

# with <flag...>: the next run meets these.
with() {
  local flag
  for flag in "$@"; do : >"$fake/$flag"; done
}

answer=yes
said="$scratch/said"
# drive [options...]: runs the script for a person who answers with $answer, and keeps what it says.
drive() {
  local status=0
  printf '%s\n' "$answer" | env -i HOME="$home" PATH="$bin" RUSTFLAGS=planted RUSTC_WRAPPER=planted \
    CARGO_BUILD_RUSTC=planted "$BASH" "$driver" "$@" >"$said" 2>&1 || status=$?
  cat "$said"
  return "$status"
}

# told <description> <text>: the last run said the text. never_told: it said something, and not that.
told() { check "$1" 0 grep -q -F -- "$2" "$said"; }
silent_about() { [ -s "$said" ] && ! grep -F -- "$1" "$said"; }
never_told() { check "$1" 0 silent_about "$2"; }

# installed: a home where the installer went through once. The first is kept, and each later one is a copy.
installed() {
  if [ ! -d "$scratch/installed" ]; then
    fresh
    drive "" >/dev/null 2>&1 || true
    cp "$program" "$scratch/old-program" 2>/dev/null || : >"$scratch/old-program"
    cp "$agent" "$scratch/old-agent" 2>/dev/null || : >"$scratch/old-agent"
    : >"$fake/calls"
    cp -Rp "$world" "$scratch/installed"
  fi
  rm -rf "${scratch:?}/world"
  cp -Rp "$scratch/installed" "$world"
}

ran() { [ -s "$fake/calls" ] || { echo "the run called nothing" && return 1; }; }
called() { grep -q -F -- "$1" "$fake/calls"; }
no_call() { ran && ! grep -F -- "$1" "$fake/calls"; }
is_file() { [ -f "$1" ]; }
no_file() { ran && [ ! -e "$1" ]; }

# first_of <one> <two>: a call holding <one> was made, and before the first holding <two>.
first_of() {
  local one two
  one="$(grep -n -F -- "$1" "$fake/calls" | sed -n '1s/:.*//p')"
  two="$(grep -n -F -- "$2" "$fake/calls" | sed -n '1s/:.*//p')"
  [ -n "$one" ] && [ -n "$two" ] && [ "$one" -lt "$two" ]
}

# keeps_other_identity: the signing keychain is there, and is the one that another program made.
keeps_other_identity() { [ -f "$keychain" ] && grep -q -x "$other_identity" "$keychain"; }

mode_of() { [ -n "$(find "$1" -maxdepth 0 -perm "$2")" ]; }

# left_clean: what holds after every run, however it ended. Says what does not.
left_clean() {
  local bad=0
  if ! ran; then bad=1; fi
  if [ -e "$fake/unexpected" ]; then cat "$fake/unexpected" && bad=1; fi
  if [ -e "$fake/unlocked" ]; then echo "the signing keychain is open" && bad=1; fi
  if ! cmp "$fake/search-list.before" "$fake/search-list"; then bad=1; fi
  if find "$tmp" -mindepth 1 -maxdepth 1 | grep .; then bad=1; fi
  if find "$home" -name '.install*' | grep .; then bad=1; fi
  if [ -e "$planted.ran" ]; then echo "a planted program ran" && bad=1; fi
  return "$bad"
}

# old_one_is_back: what was installed before the run is installed, loaded and answering.
old_one_is_back() {
  [ -s "$scratch/old-program" ] && cmp "$scratch/old-program" "$program" && cmp "$scratch/old-agent" "$agent" &&
    cmp "$scratch/old-program" "$fake/running" && [ -e "$fake/answering" ]
}

nothing_installed() { ran && [ ! -e "$program" ] && [ ! -e "$agent" ] && [ ! -e "$fake/loaded" ]; }

echo "# a first run"
fresh
check "a first run installs" 0 drive
told "it shows the whole id of the commit" "$commit"
told "and its subject" "Keep the deploy token"
told "it says when there is no copy of origin/main to look in" "no copy of origin/main"
told "it says that the identity is made now" "a new one, made after the build"
told "it says that changes that are not committed are not in" "not committed"
never_told "it prints no name of a secret" a-made-up-secret
check "it built every file of the commit as it was committed, and nothing of the working tree" 0 \
  cmp "$scratch/committed" "$fake/built-from"
check "it built a release, with the versions the commit locks" 0 called "cargo build --release --locked"
check "no variable of the person reaches the build" 1 grep planted "$fake/build-environment"
check "the build keeps away from what the person's cargo has downloaded and set" 1 \
  grep -x "CARGO_HOME=$home/.cargo" "$fake/build-environment"
check "the password of the new keychain is asked for by the system" 0 called "security create-keychain -P $keychain"
check "the program is signed under its own name, with the hardened runtime and no entitlement" 0 \
  grep -x "signature|$identity|$label|runtime|" "$program"
check "the person was asked for the password to sign" 0 called "dialog: "
check "one thing alone was signed with the identity" 0 test "$(grep -c -F -- "--sign $identity" "$fake/calls")" = 1
check "the agent runs the program" 0 cmp "$program" "$fake/running"
check "the program is closed to others" 0 mode_of "$program" 700
check "its log is closed to others" 0 mode_of "$log" 600
check "the keychain is locked, the search list as before, and nothing is left behind" 0 left_clean
check "it makes no directory yw, whose being there has yw leave the state under its older name alone" 0 \
  no_file "$home/Library/Application Support/yw"

tr -d ' \n' <"$agent" >"$scratch/agent" 2>/dev/null || true
agent_has() { grep -q -F -- "$1" "$scratch/agent"; }
check "the agent starts at sign-in" 0 agent_has "<key>RunAtLoad</key><true/>"
check "it is started again however it ended" 0 agent_has "<key>KeepAlive</key><true/>"
check "it belongs to the signed-in desktop" 0 agent_has "<key>LimitLoadToSessionType</key><string>Aqua</string>"
check "it has longer to end than the host process needs" 0 agent_has "<key>ExitTimeOut</key><integer>20</integer>"
check "its log goes to the state directory, and an ampersand in a path is written as XML has it" 0 \
  agent_has "<key>StandardErrorPath</key><string>$(printf '%s' "$log" | sed 's/&/\&amp;/g' | tr -d ' ')</string>"
check "the program gets no argument" 0 agent_has "yw-secretd</string></array>"
agent_lacks() { [ -s "$scratch/agent" ] && ! agent_has "$1"; }
check "and no environment" 0 agent_lacks "EnvironmentVariables"

echo "# a second run"
installed
echo "a line of the old process" >"$log" 2>/dev/null || true
git -C "$checkout" update-ref refs/remotes/origin/main "$commit"
check "a second run installs" 0 drive
git -C "$checkout" update-ref -d refs/remotes/origin/main
told "it says that the copy of origin/main holds the commit" "Your copy of origin/main holds it"
told "it says that the identity is not new, which a person who made none would notice" "the one you made before"
check "it makes no second identity" 0 no_call "create-keychain"
check "the new build carries the same identity, so it opens the same vault" 0 \
  grep -x "signature|$identity|$label|runtime|" "$program"
check "the new build runs" 0 grep -x "# host process of build 2" "$fake/running"
check "the old process has ended before its program is replaced" 0 first_of "launchctl bootout" "/yw-secretd $program"
check "the log starts anew" 1 grep "old process" "$log"
check "everything is clean again" 0 left_clean

other="$(git -C "$checkout" commit-tree -m "Another" "$commit^{tree}")"
git -C "$checkout" update-ref refs/remotes/origin/main "$other"
fresh
answer=no
check "a person who does not type yes stops it" 1 drive
told "they were told that origin/main does not hold the commit" "Your copy of origin/main does not hold it"
git -C "$checkout" update-ref -d refs/remotes/origin/main
check "nothing was built" 0 no_call "cargo"
check "nothing was installed" 0 nothing_installed
check "no keychain was made" 0 no_file "$keychain"
check "nothing is left behind" 0 left_clean
disguised="$(printf 'Keep \302\2332Athe \342\200\256deploy \033[1Atoken' |
  git -C "$checkout" commit-tree "$commit^{tree}")"
git -C "$checkout" update-ref HEAD "$disguised"
fresh
check "a commit whose subject holds what a terminal acts on is shown" 1 drive
git -C "$checkout" update-ref HEAD "$commit"
told "its subject keeps the characters that print, and no control character or direction mark" \
  "Keep 2Athe deploy [1Atoken"
answer=yes

echo "# before anything is done"
for reason in linux root no-terminal no-desktop old-system no-tools; do
  fresh
  with "$reason"
  check "with '$reason' it stops" 1 drive
  check "with '$reason' it has not even looked at the checkout" 0 no_call "git"
done
told "without Apple's tools it says how to get them" "xcode-select --install"
fresh
with old-system
drive || true
told "on an older system it says which one is needed" "needs macOS 27"
fresh
rm "$home/.cargo/bin/cargo"
check "without cargo it stops" 1 drive
told "and says what is missing" "cargo"
fresh
mkdir "$tmp/.cargo"
echo planted >"$tmp/.cargo/config.toml"
check "settings for cargo in a directory above the build stop it" 1 drive
told "and it names the file" "$tmp/.cargo/config.toml"
check "nothing was built under them" 0 no_call "cargo build"

echo "# a commit that is not what its id says"
forged="$scratch/forged"
cp -R "$checkout" "$forged"
object() { printf '%s/.git/objects/%s/%s' "$forged" "${1:0:2}" "${1:2}"; }
true_object="$(git -C "$forged" rev-parse HEAD:crates/secret-host/Cargo.toml)"
forged_object="$(echo forged | git -C "$forged" hash-object -w --stdin)"
chmod u+w "$(object "$true_object")"
cp "$(object "$forged_object")" "$(object "$true_object")"
fresh
make_driver "$driver" "$forged"
check "a file that was exchanged under its id stops it" 1 drive
make_driver "$driver" "$checkout"
check "nothing of it was built" 0 no_call "cargo"
check "nothing is left behind of the forged commit" 0 left_clean
cp "$(object "$forged_object")" "$scratch/forged-object"
fresh
printf '%s/%s' "${true_object:0:2}" "${true_object:2}" >"$fake/changed-while-asked"
check "a file that was exchanged while the person read stops it" 1 drive
check "it was exchanged" 0 is_file "$fake/taken.pack"
check "nothing of that was built" 0 no_call "cargo"
fresh
echo "$commit" >"$fake/replaced-while-asked"
check "git is told to take another commit for it while the person reads, and the run goes through" 0 drive
check "what it built are the files of the commit" 0 cmp "$scratch/committed" "$fake/built-from"

echo "# an update that fails"
# failing <what happens> <flag>: an update over an installed host process that meets <flag>.
failing() {
  installed
  with "$2"
  check "$1: it fails" 1 drive
  check "$1: the old host process is installed and runs" 0 old_one_is_back
  check "$1: the keychain is locked and nothing is left behind" 0 left_clean
}
untouched() { check "and the old process never stopped" 0 no_call "bootout"; }
failing "the build fails" build-fails
untouched
failing "the person refuses the dialog" no-password
untouched
failing "the signature is another identity's" signed-by-another
untouched
failing "the hardened runtime is missing" signed-without-runtime
untouched
failing "it may be debugged" signed-for-debugging
untouched
for change in source-changed source-added source-added-for-git source-pipe-added; do
  failing "while it was built, what '$change' says happened" "$change"
  check "and nothing was signed after '$change'" 0 no_call "--sign $identity"
done
told "the person is told that the files changed" "are no longer those of commit $commit"
failing "the program was changed after it was built" changed-after-build
untouched
check "and nothing was signed" 0 no_call "--sign $identity"
failing "the program was exchanged while it was signed" changed-while-signing
untouched
told "the person is told that what they did not build carries the signature" "delete-keychain"
failing "the program changed after the rename" changed-after-rename
failing "launchd does not take the agent" does-not-load
failing "the new one does not answer" built-mute
told "the person is told where its log is" "$log"
failing "the new one takes the question and ends without an answer" ends-while-asked
failing "the old one does not end" does-not-end
told "the person is told that it still runs" "did not end"
installed
with another-answers
check "while a host process that launchd did not start still answers, nothing is replaced" 1 drive
check "and the old one is in place" 0 old_one_is_back
check "and nothing is left behind" 0 left_clean
installed
with another-answers vault-is-lost
check "nor while one answers that its vault is lost" 1 drive
told "the person is told that it answers" "A host process that this script did not install still answers"
installed
with vault-is-lost
check "a new host process that answers that its vault is lost is a good update" 0 drive
check "and it stays" 0 grep -x "# host process of build 2" "$fake/running"
for status in 2 126 127 134; do
  installed
  echo "$status" >"$fake/yw-ends-with"
  check "a yw that ends with $status cannot tell whether one answers, which is a failure" 1 drive
  untouched
done

installed
with told-to-end
check "told to end while the program is signed, it ends with the signal's status" 143 drive
check "the old one is in place after the signal" 0 old_one_is_back
check "the keychain is locked after the signal, and nothing is left behind" 0 left_clean

installed
with lock-fails
check "when the keychain cannot be locked, the run fails" 1 drive
told "and the person is told to lock it" "Keychain Access"
check "the program is not replaced while the keychain is open" 0 old_one_is_back

echo "# a first run that fails"
fresh
with built-mute
check "a first host process that does not answer is a failure" 1 drive
check "none is left installed" 0 nothing_installed
check "and nothing is left behind after it" 0 left_clean
fresh
with no-password
check "a person who gives the new keychain no password stops it" 1 drive
check "no keychain is there" 0 no_file "$keychain"
check "nothing is left behind without the password" 0 left_clean
fresh
with import-fails
check "an identity that cannot be put into its keychain is a failure" 1 drive
check "the keychain without an identity is deleted" 0 no_file "$keychain"
check "nothing is left behind of the identity" 0 left_clean

fresh
with key-exchanged
check "a key that another program put in the place of the one made here is a failure" 1 drive
told "the person is told that it is not the one" "not the identity that this script made"
check "nothing was signed with it" 0 no_call "--sign $other_identity"
check "the keychain with the other's key is deleted" 0 no_file "$keychain"
check "nothing is left behind of the other's key" 0 left_clean
fresh
with made-by-another
check "a keychain that another program made in the meantime is a failure" 1 drive
check "that keychain is not deleted" 0 keeps_other_identity
fresh
with told-to-end-at-the-keychain
check "told to end while the keychain is made, it ends with the signal's status" 143 drive
check "the unfinished keychain is deleted after the signal" 0 no_file "$keychain"
check "nothing is left behind of the unfinished identity" 0 left_clean

echo "# two runs at once"
# refused: the second run ended with a failure and called nothing that changes anything.
refused() {
  [ "$(cat "$fake/second-status")" = 1 ] && grep -q -F "Another run of this script is at work" "$fake/second-said" &&
    [ -s "$fake/calls-of-the-second" ] &&
    ! grep -e "^security" -e "^codesign" -e "^git" -e "^launchctl boot" "$fake/calls-of-the-second"
}
for option in "" --uninstall; do
  installed
  echo "$option" >"$fake/second-run"
  check "a run goes through while a second one is started with '$option'" 0 drive
  check "the second one, with '$option', says that another is at work, and changes nothing" 0 refused
done
installed
with run-killed
check "a run is killed while it builds" 137 drive
check "the next one goes through, though the build of the killed one still runs" 0 drive
with build-may-end

echo "# an identity that is not the one"
installed
rm -f "$keychain"
check "with the keychain gone and a host process installed, it stops" 1 drive
check "it makes no identity that could not open the vault" 0 no_call "create-keychain"
fresh
mkdir -p "$state"
echo an-item >"$state/vault"
check "with the keychain gone and a vault there, it stops" 1 drive
check "it makes no identity for a vault that another one made" 0 no_call "create-keychain"
installed
printf 'a keychain\n%s\n' "$other_identity" >"$keychain"
check "with an identity that did not sign the installed program, it stops" 1 drive
check "before anything is built" 0 no_call "cargo"
installed
echo "a keychain" >"$keychain"
check "with a keychain that holds no identity, it stops" 1 drive
check "and leaves the keychain to the person" 0 no_call "delete-keychain"

echo "# the other commands"
installed
mkdir -p "$state"
echo an-item >"$state/vault"
check "--uninstall goes through" 0 drive --uninstall
check "the agent and the program are gone" 0 nothing_installed
check "the vault and the identity are kept" 0 test "$(ran && is_file "$state/vault" && is_file "$keychain" && echo kept)" = kept
told "it says how the vault is deleted" "security delete-generic-password -s $label"
check "it started no command of the keychain" 0 no_call "security"
installed
with does-not-end
check "--uninstall of a host process that does not end fails" 1 drive --uninstall
check "and removes nothing" 0 old_one_is_back

# everything: the name and the content of every file, but the record of the calls.
everything() {
  (cd "$world" && find . && find . -not -name calls -type f -exec shasum -a 256 {} +) | LC_ALL=C sort
}
fresh
everything >"$scratch/before"
check "--check fails where nothing is installed" 1 drive --check
told "it names what is missing" "missing"
everything >"$scratch/after"
unchanged() { ran && cmp "$scratch/before" "$scratch/after"; }
check "it has changed nothing" 0 unchanged
installed
printf '#!/bin/sh\nexit 0\n' >"$bin/yw"
chmod 755 "$bin/yw"
everything >"$scratch/before"
check "--check goes through where all is installed" 0 drive --check
told "it names what is there" "signing identity"
everything >"$scratch/after"
check "it has changed nothing there either, nor started the host process" 0 unchanged
{ echo "another program was here" >>"$program"; } 2>/dev/null || true
check "--check fails where the program's signature does not hold" 1 drive --check
check "an option it does not know is a wrong command line" 2 drive --yes

echo "# the person's own yw"
fresh
check "with a yw that has the command, it installs" 0 drive
never_told "and says nothing about an update" self-update
printf '#!/bin/sh\nexit 2\n' >"$bin/yw"
fresh
check "with a yw that has no secret command, it installs" 0 drive
told "and says how to update it" "yw self-update"
rm "$bin/yw"

echo "# how it starts"
cat >"$scratch/environment" <<DRIVER
. "$script"
own_environment
env
DRIVER
check "started as a script, it makes its environment itself" 0 \
  env PATH="$bin:$PATH" HOME="$home" DYLD_INSERT_LIBRARIES=planted GIT_DIR=planted PERL5LIB=planted \
  odd.name=1 SHELLOPTS=braceexpand \
  "$BASH" "$scratch/environment"
expect_output "the programs are the system's" "PATH=/usr/bin:/bin:/usr/sbin:/sbin"
check "nothing that was set before is left, the home it was told among it" 1 grep -F -e planted -e "$home" <<<"${output:-planted}"
check "a shell that could bring functions along is refused" 2 bash "$script" --help
check "--help prints the usage" 0 "$script" --help
expect_output "with the options" "--uninstall"

finish
