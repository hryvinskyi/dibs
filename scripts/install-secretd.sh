#!/bin/bash -p
# Builds yw-secretd, the host process of `yw secret`, from the commit that is checked out, signs it with
# an identity that only the person can use, and has launchd run it while they are signed in. For macOS.
#
#   cd <a checkout of this repository> && scripts/install-secretd.sh
#
# Options:
#   --check       say what is there and what is missing, and change nothing
#   --uninstall   end the host process and remove its program; the vault and the identity stay
#   -h, --help    this text
#
# Whatever carries this identity's signature and the name dev.yardwright.secretd can read every secret.
# That decides how this script works:
#   - It runs the system's own programs, in an environment it makes itself. Bash starts with -p, so that
#     it takes no function and no start file from whoever called it.
#   - It builds a commit whose id the person confirmed, from a copy in which every file was checked
#     against that id. The working tree and the repository's configuration play no part. After the build
#     the files are compared with the commit again, so one that another program changed or added in the
#     meantime stops it. Two things that comparison does not see: a change that was undone before it, and
#     a change to the libraries that cargo downloaded and unpacked, or to what it compiled so far.
#   - The identity's keychain has a password that only the person knows. They type it in the system's
#     dialog, never here, and the keychain is locked again however the script ends. The key that signs is
#     the one this script made: another one in its place is found by its certificate's fingerprint.
#   - One run at a time changes anything. A second one says so and ends.
#   - Nothing that is installed is replaced before the new program has passed every check, and it is put
#     back when the new one does not start.
#
# Read as a file with `.`, this only defines its functions.

# The name the program is signed under, launchd knows it by, and its vault has in the keychain.
label=dev.yardwright.secretd

# What launchd gives the host process to end, which takes it up to 12 seconds, and what this script waits.
end_seconds=20
unload_seconds=25
answer_seconds=10

guide=docs/secrets.md

say() { printf '%s\n' "$*"; }
warn() { printf 'install-secretd: %s\n' "$*" >&2; }
die() {
  warn "$*"
  exit 1
}

usage() {
  cat <<'TEXT'
Usage: install-secretd.sh [--check | --uninstall]

Builds yw-secretd, the host process of yw secret, from the commit that is checked out in the current
directory, signs it with your own identity, and has it run while you are signed in. Run it again to
update: the identity and the vault stay.

  --check       say what is there and what is missing, and change nothing
  --uninstall   end the host process and remove its program; the vault and the identity stay
  -h, --help    this text
TEXT
}

# own_environment: drops every variable this process was given and sets the few that are needed. The home
# is that of the account's record. xcrun, which also stands behind /usr/bin/git, otherwise takes a tool's
# place from a cache that any program of the person can write.
own_environment() {
  local name account
  for name in $(compgen -e); do
    case "$name" in
      # Bash cannot drop a name that is none of its own, and nothing that is started here reads one.
      *[!A-Za-z0-9_]*) ;;
      SHELLOPTS | BASHOPTS) export -n "${name?}" ;;
      *) unset "$name" || die "The variable $name cannot be dropped." ;;
    esac
  done
  export PATH=/usr/bin:/bin:/usr/sbin:/sbin
  export LC_ALL=C xcrun_nocache=1
  account="$(id -un)" || die "The system does not say whose account this is."
  case "$account" in
    '' | *[!A-Za-z0-9._-]*) die "The account's name has characters that this script does not take." ;;
  esac
  eval "HOME=~$account"
  export HOME
}

# at_terminal: whether a person can read what is said and answer.
at_terminal() { [ -t 0 ] && [ -t 1 ]; }

# within <seconds> <command...>: waits until the command succeeds, for that long at most.
within() {
  local end=$((SECONDS + $1))
  shift
  until "$@"; do
    [ "$SECONDS" -lt "$end" ] || return 1
    sleep 1
  done
}

# digest <file>: the SHA-256 digest of its content.
digest() { shasum -a 256 <"$1" | cut -d ' ' -f 1; }

# remove_made <directory> <the one it was made in>: deletes a temporary directory of this run.
remove_made() {
  [ -n "$1" ] && [ -n "$2" ] || return 0
  case "$1" in
    "$2"/?*) ;;
    *) return 1 ;;
  esac
  [ -d "$1" ] && [ ! -L "$1" ] || return 0
  rm -rf "$1"
}

# one_at_a_time: holds the lock that keeps a second run out, or stops. The lock is on a directory that is
# there anyway, so none is made or left behind, and the system gives it back when the last process that
# has it open as descriptor 9 ends, however that one ended.
one_at_a_time() {
  local directory="$HOME/Library/Keychains" status=0
  exec 9<"$directory" || die "$directory cannot be opened, so nothing was changed."
  perl -e 'use Fcntl ":flock"; open(my $lock, "<&=", 9) or exit 1;
    flock($lock, LOCK_EX | LOCK_NB) or exit($!{EWOULDBLOCK} ? 75 : 1)' || status=$?
  [ "$status" -ne 75 ] ||
    die "Another run of this script is at work, so this one changed nothing. Start it again when the other has ended."
  [ "$status" -eq 0 ] || die "The system gives no lock on $directory, so nothing was changed."
}

# end_on_signals: has a signal end the script, and with it run the cleanup.
end_on_signals() {
  trap 'exit 129' HUP
  trap 'exit 130' INT
  trap 'exit 143' TERM
}

# --- The signing identity --------------------------------------------------------------------------------

lock_keychain() {
  [ ! -e "$keychain" ] || security lock-keychain "$keychain"
}

# keep_out_of_search_list: takes the signing keychain out of the list of keychains that programs look
# through, where making it puts it. The others stay as they are.
keep_out_of_search_list() {
  local list line found=no others=()
  list="$(security list-keychains -d user)" || return 1
  while IFS= read -r line; do
    line="${line#*\"}"
    line="${line%\"*}"
    case "$line" in
      '') ;;
      "${keychain##*/}" | */"${keychain##*/}") found=yes ;;
      *) others+=("$line") ;;
    esac
  done <<<"$list"
  [ "$found" = no ] || security list-keychains -d user -s ${others[@]+"${others[@]}"}
}

# find_identity: sets `identity` to the fingerprint of the one certificate in the signing keychain that
# has its key there. This asks for no password.
find_identity() {
  local found
  found="$(security find-identity "$keychain" 2>/dev/null |
    sed -n 's/^ *[0-9][0-9]*) \([0-9A-F]\{40\}\) .*/\1/p' | sort -u)" || return 1
  case "$found" in
    '' | *[!0-9A-F]*) return 1 ;;
  esac
  identity="$found"
}

# signed_by_identity <file>: whether the file carries a valid signature of the identity, under our name.
signed_by_identity() {
  codesign --verify --strict -R="identifier \"$label\" and certificate leaf = H\"$identity\"" "$1" 2>/dev/null
}

# look_at_identity: stops where the identity there is, or the lack of one, would end in a program that
# cannot open the vault.
look_at_identity() {
  if [ ! -e "$keychain" ]; then
    if [ -e "$program" ] || [ -e "$state/vault" ]; then
      die "The signing keychain $keychain is gone, and a host process or a vault that belongs to it is there. A new identity could not open that vault. Bring the keychain back from a backup, or give the vault up: $guide says how."
    fi
    return 0
  fi
  find_identity ||
    die "The signing keychain $keychain does not hold exactly one signing identity. If you have no secret stored yet, delete it with: security delete-keychain \"$keychain\" and start this script again. Otherwise read $guide first."
  if [ -e "$program" ] && ! signed_by_identity "$program"; then
    die "The installed $program is not signed by the identity in $keychain. One of the two was changed or replaced, and a new program might not open the vault. Read $guide before you go on."
  fi
}

# make_identity: makes the signing keychain and the identity in it. The private key goes from the program
# that makes it to the keychain through pipes and this shell's memory, and is in no file and no argument:
# a here-document would be a file. The keychain lets no program use it without asking, and gives it to none.
make_identity() {
  local key_name="$work/yw-secretd signing key" ended="" made fingerprint
  say ""
  say "You have no signing identity yet, so one is made now."
  say "macOS opens a dialog that asks for a new password, for a keychain named yw-signing. Type one that you use nowhere else, and keep it where no program of yours can read it: whoever has it can sign a program that reads all your secrets. This script never sees it."
  # A keychain that was there already is somebody's only key to a vault, so it is this run's to delete only
  # once this run has made it. A signal waits until that is written down.
  trap 'ended=129' HUP
  trap 'ended=130' INT
  trap 'ended=143' TERM
  security create-keychain -P "$keychain" || die "No keychain was made, so nothing was installed."
  identity_unfinished=yes
  end_on_signals
  [ -z "$ended" ] || exit "$ended"
  keep_out_of_search_list || die "The signing keychain could not be taken out of the search list."
  # Should this script be killed, the keychain locks itself.
  security set-keychain-settings -l -u -t 60 "$keychain" || die "The signing keychain did not take its settings."
  cat >"$work/certificate.cnf" <<'TEXT' || die "The temporary directory cannot be written."
[req]
distinguished_name = name
x509_extensions = use
prompt = no
[name]
CN = yw-secretd local signing
[use]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
TEXT
  made="$(openssl req -x509 -newkey rsa:3072 -nodes -sha256 -days 7300 -config "$work/certificate.cnf" \
    -keyout /dev/stdout -out /dev/stdout 2>/dev/null)" || die "openssl made no signing identity."
  fingerprint="$(printf '%s\n' "$made" | openssl x509 -noout -fingerprint -sha1 | sed 's/^.*=//' | tr -d ':')" ||
    die "openssl does not say which certificate it made."
  # The system shows the name of the file as the name of the key. The import reads what is in the pipe
  # when it starts, and no more: so everything is written at once, and the import waits for that.
  ln -s /dev/stdin "$key_name" || die "The temporary directory cannot be written."
  {
    printf '%s\n' "$made" | dd obs=65536 2>/dev/null
    : >"$work/key-is-written"
  } | {
    within 120 test -e "$work/key-is-written" &&
      security import "$key_name" -k "$keychain" -t agg -f pemseq -x -T "" >/dev/null
  } || die "The signing identity could not be put into its keychain."
  made=""
  find_identity || die "The signing keychain does not show the identity that was put into it."
  # Another program of the person can have the name lead to a key of its own while the import waits, and
  # whoever has that key signs what they like.
  [ "$identity" = "$fingerprint" ] ||
    die "What is in the signing keychain is not the identity that this script made: another program put its own there. The keychain is deleted, and nothing was signed. Find that program before you start again."
  identity_unfinished=no
}

# --- The commit ------------------------------------------------------------------------------------------

# own_git <repository> <arguments...>: git on a repository of this run, with no configuration but that
# repository's own, and with every object taken for what its id says.
own_git() {
  local repository="$1"
  shift
  GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_ATTR_NOSYSTEM=1 GIT_NO_REPLACE_OBJECTS=1 \
    git -c core.attributesFile=/dev/null --git-dir="$repository" "$@"
}

# own_repository <path>: an empty repository of this run, in which git takes every file as it is.
own_repository() {
  own_git "$1" init -q --bare --template= && mkdir -p "$1/info" &&
    printf '* -export-ignore -export-subst -text -eol -ident -filter -working-tree-encoding\n' \
      >"$1/info/attributes"
}

# take_commit: copies the commit that is checked out, with its files, into a repository of this run. Git
# names each file it takes in by its content there, so one that was exchanged under its id is missing, and
# the copy fails. The checkout's own configuration is read to find the commit, and for nothing else: it
# can leave files out of an export, rewrite them, and run programs.
take_commit() {
  local objects
  commit="$(git -C "$checkout" rev-parse --verify --quiet 'HEAD^{commit}')" ||
    die "$checkout is in no checkout with a commit. Change to a checkout of this repository, and start the script there."
  case "$commit" in
    '' | *[!0-9a-f]*) die "git does not say which commit is checked out." ;;
  esac
  objects="$(git -C "$checkout" rev-parse --path-format=absolute --git-path objects)" ||
    die "git does not say where the checkout's objects are."
  if ! {
    own_repository "$work/all.git" && own_repository "$work/commit.git" &&
      mkdir -p "$work/all.git/objects/info" &&
      printf '%s\n' "$objects" >"$work/all.git/objects/info/alternates" &&
      printf '%s\n' "$commit" >"$work/commit.git/shallow"
  }; then
    die "The temporary directory cannot be written."
  fi
  own_git "$work/all.git" rev-list --objects --no-walk "$commit" |
    own_git "$work/all.git" pack-objects -q --stdout |
    own_git "$work/commit.git" index-pack --stdin --strict >/dev/null ||
    die "Commit $commit cannot be copied whole: a file of it is missing, or is not what its id says. Nothing was built."
  own_git "$work/commit.git" cat-file -e "$commit:crates/secret-host/Cargo.toml" 2>/dev/null ||
    die "Commit $commit holds no yw-secretd. Check out one that does."
}

# holds_tree <directory> <tree>: whether the directory holds the files of that tree and no other. The files
# are named by their content in a repository made for this, since the one they came from lay open to other
# programs. What git would pass over without a word counts as a file too many.
holds_tree() {
  local passed_over found
  passed_over="$(find "$1" \( -iname .git -o ! -type f ! -type d ! -type l \) -print)" && [ -z "$passed_over" ] &&
    own_repository "$work/found.git" &&
    own_git "$work/found.git" --work-tree="$1" -C "$1" add --all --force . 2>/dev/null &&
    found="$(own_git "$work/found.git" write-tree)" && [ "$found" = "$2" ]
}

# confirm_commit: shows the commit, and goes on only when the person types yes.
confirm_commit() {
  local subject main held signer answer=""
  # A subject is somebody's text, and a terminal acts on more than the control characters of ASCII: only
  # what prints in ASCII is shown.
  subject="$(own_git "$work/commit.git" log -1 --format=%s "$commit" | LC_ALL=C tr -cd '\040-\176')" ||
    die "The commit's subject cannot be read."
  if ! main="$(git -C "$checkout" rev-parse --verify --quiet refs/remotes/origin/main)"; then
    held="There is no copy of origin/main here to look in."
  elif own_git "$work/all.git" merge-base --is-ancestor "$commit" "$main" 2>/dev/null; then
    held="Your copy of origin/main holds it."
  else
    held="Your copy of origin/main does not hold it."
  fi
  signer="a new one, made after the build"
  [ -z "$identity" ] || signer="the one you made before, in $keychain"
  say "This builds yw-secretd, signs it and installs it, from this commit:"
  say ""
  say "  commit    $commit"
  say "  subject   $subject"
  say "  main      $held"
  say "  identity  $signer"
  say ""
  say "What is in this commit can read every secret you store. Compare the whole id with one you trust, such as the one on the project's page: your copy of origin/main is a file that your other programs can change."
  say "Changes in the checkout that are not committed are not in it."
  say "The build downloads what it needs and takes some minutes. After it, macOS opens dialogs that ask for a password."
  printf 'Type yes to build and sign this commit: '
  IFS= read -r answer || :
  [ "$answer" = yes ] || die "You did not type yes, so nothing was built."
}

# --- The build -------------------------------------------------------------------------------------------

# make_work: the temporary directory of this run, in the one the system keeps for the person. Cargo takes
# settings from every directory above the one it builds in, so there must be none.
make_work() {
  local above name
  work_parent="$(getconf DARWIN_USER_TEMP_DIR)" || die "The system names no temporary directory."
  work_parent="$(cd "$work_parent" && pwd -P)" || die "The system's temporary directory cannot be opened."
  work="$(mktemp -d "$work_parent/yw-secretd.XXXXXX")" || die "No temporary directory could be made."
  above="$work_parent"
  while [ -n "$above" ]; do
    for name in config config.toml; do
      [ ! -e "$above/.cargo/$name" ] ||
        die "$above/.cargo/$name would change how the program is built. Look at who put it there, remove it, and start again."
    done
    above="${above%/*}"
  done
  [ ! -e /.cargo ] || die "/.cargo would change how the program is built. Remove it, and start again."
}

# build: the host process and the command line, from the files of the commit alone. Cargo gets a home of
# its own, so it downloads every library anew and checks it against the commit's Cargo.lock: it does not
# check again what lies in the person's ~/.cargo, and it would take settings from there. The compiler is
# the person's.
#
# The files lie open to the person's other programs while cargo works, so they are compared with the commit
# when it has ended. That finds what is still changed then, not a change that was undone by then, nor one in
# the libraries cargo unpacked or in what it had compiled so far.
build() {
  local sdk tree
  sdk="$(xcrun --show-sdk-path)" || die "xcrun finds no SDK. Install Apple's command line tools with: xcode-select --install"
  # Other programs had time to reach the copy while the person was reading, so it is checked once more.
  own_git "$work/commit.git" fsck --full --strict --no-dangling "$commit" >/dev/null 2>&1 ||
    die "The copy of commit $commit was changed while this script waited. Nothing was built."
  tree="$(own_git "$work/commit.git" rev-parse --verify --quiet "$commit^{tree}")" ||
    die "The files of commit $commit cannot be read."
  mkdir "$work/source" "$work/home" "$work/cargo" "$work/target" "$work/tmp" ||
    die "The temporary directory cannot be written."
  own_git "$work/commit.git" archive --format=tar "$commit" | tar -xf - -C "$work/source" ||
    die "The files of commit $commit could not be written out."
  # Should this script be killed, cargo goes on for a while: it gets no hold on the lock.
  (
    cd "$work/source" &&
      env -i HOME="$work/home" PATH="$PATH:$HOME/.cargo/bin" TMPDIR="$work/tmp" SDKROOT="$sdk" \
        RUSTUP_HOME="$HOME/.rustup" CARGO_HOME="$work/cargo" CARGO_TARGET_DIR="$work/target" xcrun_nocache=1 \
        "$HOME/.cargo/bin/cargo" build --release --locked \
        -p yw-secret-host --bin yw-secretd -p yw --bin yw </dev/null
  ) 9<&- || die "The build failed. Nothing was signed or replaced."
  holds_tree "$work/source" "$tree" ||
    die "The files that were compiled are no longer those of commit $commit: another program changed them during the build. Nothing was signed or replaced. Find that program before you start again."
  built="$work/target/release/yw-secretd"
  built_content="$(content_of "$built")" || die "The build left no yw-secretd."
}

# content_of <program>: a digest of the program without its signature. Taking a signature off leaves a
# trace of its length, so all get the same empty one in its place.
content_of() {
  local copy="$work/content"
  cp "$1" "$copy" &&
    codesign --remove-signature "$copy" &&
    codesign --force --sign - --identifier content "$copy" 2>/dev/null &&
    digest "$copy" &&
    rm -f "$copy"
}

# --- The signature ---------------------------------------------------------------------------------------

# check_signature <program>: stops unless it is signed by the identity, under our name, with the hardened
# runtime, which keeps other programs out of its memory, and with no entitlement, since one would let
# them in again.
check_signature() {
  local shown entitlements
  signed_by_identity "$1" || die "$1 is not signed by the identity in $keychain."
  shown="$(codesign --display --verbose=4 "$1" 2>&1)" || die "The signature of $1 cannot be read."
  case "$shown" in
    *"flags=0x10000(runtime)"*) ;;
    *) die "$1 is signed without the hardened runtime." ;;
  esac
  entitlements="$(codesign --display --entitlements - --xml "$1" 2>/dev/null)" ||
    die "The entitlements of $1 cannot be read."
  [ -z "$entitlements" ] || die "$1 is signed with entitlements, and it must have none."
}

# sign: signs the built program in a directory of this run. The keychain is locked first, so the system
# asks for its password, and locked again right after.
sign() {
  signed="$work/signed/yw-secretd"
  if ! { mkdir "$work/signed" && cp "$built" "$signed" && chmod 700 "$signed"; }; then
    die "The temporary directory cannot be written."
  fi
  lock_keychain || die "The signing keychain cannot be locked, so nothing was signed or replaced."
  say ""
  say "The program is built. To sign it, macOS asks for the password of the keychain yw-signing, for the program codesign."
  say "Type the password and choose Allow. Do not choose Always Allow: any program could then sign without asking you."
  say "There is one signature to make. macOS may ask once to open the keychain and once to use the key. Refuse any dialog after that, and any at another time: it would sign something else."
  say "If it asks nothing at all, the key is not yours alone: read $guide."
  [ "$(content_of "$signed")" = "$built_content" ] ||
    die "The program was changed after it was built. Nothing was signed or replaced."
  codesign --force --sign "$identity" --keychain "$keychain" --identifier "$label" --options runtime \
    --timestamp=none "$signed" 2>"$work/codesign.said" || {
    cat "$work/codesign.said" >&2
    die "The program was not signed. Nothing was replaced. If you did allow codesign to use the key, another program may have had something signed: read $guide."
  }
  lock_keychain || die "The signing keychain cannot be locked again, so nothing was replaced."
  signed_digest="$(digest "$signed")" || die "The signed program cannot be read."
  if [ "$(content_of "$signed")" != "$built_content" ]; then
    die "Another program exchanged yw-secretd while it was signed. What was signed is not what was built, and it can read your secrets. Nothing was replaced. Give the identity up: run this script with --uninstall, delete the identity with: security delete-keychain \"$keychain\" and change every password you have stored. $guide says more."
  fi
  check_signature "$signed"
  [ "$(digest "$signed")" = "$signed_digest" ] || die "The signed program was changed while it was checked. Nothing was replaced."
}

# --- The agent ------------------------------------------------------------------------------------------

agent_loaded() { launchctl print "$domain/$label" >/dev/null 2>&1; }
agent_not_loaded() { ! agent_loaded; }

# unload: has launchd end the host process, and waits until it has.
unload() {
  agent_loaded || return 0
  launchctl bootout "$domain/$label" >/dev/null 2>&1 || :
  within "$unload_seconds" agent_not_loaded
}

# ask_host: asks for a host process with the command line that was just built, and sets `heard` to what
# came of it. A host process that cannot open its vault answers too, with an error. The command ends with
# 3 when it reaches none it can speak with: none is there, its socket is closed or not trusted, or it
# speaks another version of the protocol. It gives the error no_answer when one took the question and gave
# no answer, as one does that ends over it. It ends with 2 when it does not take the question, and with 126
# or more when it did not start or was ended, which says nothing about a host process. What it prints can
# be the names of the secrets, which are nobody's business here: it is looked at only when the command
# failed.
ask_host() {
  local status=0 printed
  printed="$("$work/target/release/yw" secret list --json </dev/null 2>/dev/null)" || status=$?
  if [ "$status" -eq 3 ] || { [ "$status" -eq 1 ] && [[ "${printed//[[:space:]]/}" == *'"code":"no_answer"'* ]]; }; then
    heard=silence
  elif [ "$status" -eq 2 ] || [ "$status" -ge 126 ]; then
    heard=nothing
  else
    heard=answer
  fi
}

answers() { ask_host && [ "$heard" = answer ]; }

# as_xml <text>: the text as the content of an element.
as_xml() { printf '%s' "$1" | sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g'; }

# write_agent <file>: what launchd reads. It starts the program again however it ended: it also ends when
# another one takes its place for a moment.
write_agent() {
  cat >"$1" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>$label</string>
  <key>ProgramArguments</key>
  <array>
    <string>$(as_xml "$program")</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
  <key>ExitTimeOut</key>
  <integer>$end_seconds</integer>
  <key>LimitLoadToSessionType</key>
  <string>Aqua</string>
  <key>StandardErrorPath</key>
  <string>$(as_xml "$log")</string>
</dict>
</plist>
PLIST
}

# own_directory <path>: makes it where it is missing. The host process refuses a link in its place.
own_directory() {
  mkdir -p "$1" && [ -d "$1" ] && [ ! -L "$1" ] || die "$1 is not a directory that can be used."
}

# new_log: an empty file that only the person can read, since the log has no limit of its own.
new_log() { rm -f "$log" && (set -C && : >"$log"); }

# replace: puts the signed program in the place of the one there, and has launchd run it. From the moment
# the old host process is told to end until the new one answers, `put_back` undoes it.
replace() {
  own_directory "$own"
  own_directory "$state"
  own_directory "${program%/*}"
  own_directory "${agent%/*}"
  staging="$(mktemp -d "${program%/*}/.install.XXXXXX")" || die "${program%/*} cannot be written."
  if ! {
    cp "$signed" "$staging/yw-secretd" && chmod 700 "$staging/yw-secretd" &&
      write_agent "$staging/new.plist" && chmod 644 "$staging/new.plist"
  }; then
    die "${program%/*} cannot be written."
  fi
  [ "$(digest "$staging/yw-secretd")" = "$signed_digest" ] ||
    die "The signed program was changed on its way to its place. Nothing was replaced."
  if [ -e "$program" ]; then
    ln "$program" "$staging/old" || die "The installed program cannot be kept. Nothing was replaced."
  fi
  if [ -e "$agent" ]; then
    cp "$agent" "$staging/old.plist" || die "The installed agent cannot be kept. Nothing was replaced."
  fi
  if agent_loaded; then was_loaded=yes; fi
  # Without this the update would be undone at its end, however sound it is.
  ask_host
  [ "$heard" != nothing ] ||
    die "The yw that was just built cannot ask for a host process, so this script could not see whether the new one works. Nothing was replaced."

  replacing=yes
  unload || die "The host process that runs did not end within $unload_seconds seconds."
  ! answers || die "A host process that this script did not install still answers. End it, and start again."
  new_log || die "$log cannot be written."
  replaced=yes
  mv -f "$staging/yw-secretd" "$program" || die "$program cannot be written."
  check_signature "$program"
  [ "$(digest "$program")" = "$signed_digest" ] || die "$program was changed right after it was put there."
  mv -f "$staging/new.plist" "$agent" || die "$agent cannot be written."
  launchctl bootstrap "$domain" "$agent" || die "launchd did not take $agent."
  within "$answer_seconds" answers ||
    die "The new host process did not answer within $answer_seconds seconds. $log may say why."
  replacing=no
}

# put_back: what was installed before, or nothing where nothing was.
put_back() {
  replacing=no
  if [ "$replaced" = yes ]; then
    unload || warn "The new host process does not end."
    if [ -e "$staging/old" ]; then mv -f "$staging/old" "$program"; else rm -f "$program"; fi ||
      warn "$program could not be put back."
    if [ -e "$staging/old.plist" ]; then mv -f "$staging/old.plist" "$agent"; else rm -f "$agent"; fi ||
      warn "$agent could not be put back."
  fi
  if [ "$was_loaded" = no ]; then
    say "What was there before is as it was."
  elif agent_loaded || launchctl bootstrap "$domain" "$agent"; then
    say "The host process that was installed before is in its place."
  else
    warn "The host process that was installed before is in its place, but launchd does not start it. Sign out and in again."
  fi
}

# cleanup: what happens however the script ends.
cleanup() {
  local status=$?
  trap '' HUP INT TERM
  set +e
  if [ "$replacing" = yes ]; then put_back; fi
  if [ "$identity_unfinished" = yes ] && [ -e "$keychain" ]; then
    security delete-keychain "$keychain" ||
      warn "The unfinished signing keychain is still there. Delete it with: security delete-keychain \"$keychain\""
  fi
  if ! lock_keychain; then
    warn "The signing keychain is still open. Open Keychain Access, choose yw-signing and lock it, or restart the Mac."
    [ "$status" -ne 0 ] || status=1
  fi
  if ! keep_out_of_search_list; then
    warn "The signing keychain may be in the list of keychains that programs look through. Remove yw-signing from the list in Keychain Access, and keep its file."
    [ "$status" -ne 0 ] || status=1
  fi
  remove_made "$staging" "${program%/*}"
  remove_made "$work" "$work_parent" || warn "Delete $work: it could not be removed."
  exit "$status"
}

# --- The commands ----------------------------------------------------------------------------------------

# yw_of_person: whether the yw on the person's own path has the command `secret`.
yw_of_person() {
  local yw
  yw="$(PATH="$person_path" type -P yw)" && "$yw" secret --help </dev/null >/dev/null 2>&1
}

need_desktop() {
  launchctl print "$domain" >/dev/null 2>&1 ||
    die "You are not signed in at this Mac's own screen, where the dialogs and windows open. Start this script in a terminal there."
}

# need_system: before macOS 27, codesign finds no key in a keychain that is not on the person's search list,
# and the signing keychain is kept off it.
need_system() {
  local version
  version="$(sw_vers -productVersion)" || die "The system does not say its version."
  [ "${version%%.*}" -ge 27 ] 2>/dev/null ||
    die "yw-secretd needs macOS 27 or newer, and this is $version. An older codesign does not find the signing key. Nothing was changed."
}

install() {
  need_desktop
  need_system
  xcrun --find swiftc >/dev/null 2>&1 ||
    die "The build needs Apple's command line tools, Swift among them. Install them with: xcode-select --install and start again."
  [ -x "$HOME/.cargo/bin/cargo" ] ||
    die "The build needs Rust, and $HOME/.cargo/bin/cargo is not there. Install it from https://rustup.rs and start again."

  one_at_a_time
  trap cleanup EXIT
  end_on_signals

  look_at_identity
  make_work
  take_commit
  confirm_commit
  build
  [ -n "$identity" ] || make_identity
  sign
  replace

  say ""
  say "yw-secretd runs, and launchd starts it whenever you sign in. The signing keychain is locked again."
  say "Its log is $log."
  if yw_of_person; then
    say "Store a secret with: yw secret set <name>"
  else
    say "The yw on your path is missing or has no secret command yet. Update it with: yw self-update. Where the newest release has none either, install it from this checkout with: cargo install --locked --path crates/cli"
  fi
}

uninstall() {
  need_desktop
  one_at_a_time
  unload || die "The host process did not end within $unload_seconds seconds. Nothing was removed."
  rm -f "$agent" "$program" || die "$agent or $program could not be removed."
  # Whatever else is in the directory is not this script's.
  rmdir "${program%/*}" 2>/dev/null || :
  say "The host process has ended, and its program and its agent are removed."
  say "Your vault is kept, and so is the signing identity: install again, and your secrets are there."
  say ""
  say "To delete the vault with every secret in it, run the first line again until it finds nothing, then the second:"
  say "  security delete-generic-password -s $label"
  say "  rm -r \"$state\""
  say "To delete the signing identity as well, which no vault outlives:"
  say "  security delete-keychain \"$keychain\""
}

# report <what> <command...>: says whether it is there, and remembers when it is not.
report() {
  local what="$1"
  shift
  if "$@" >/dev/null 2>&1; then
    say "ok       $what"
  else
    say "missing  $what"
    all_there=no
  fi
}

# The program is looked at and never started: started by hand, it would take the place of launchd's.
installed_rightly() { [ -n "$identity" ] && (check_signature "$program"); }

check() {
  local all_there=yes
  report "Apple's command line tools, with Swift" xcrun --find swiftc
  report "Rust, at $HOME/.cargo/bin/cargo" test -x "$HOME/.cargo/bin/cargo"
  report "the signing identity, in $keychain" find_identity
  report "the host process, signed by it, at $program" installed_rightly
  report "its agent, at $agent" test -f "$agent"
  report "the agent is loaded" agent_loaded
  report "a yw on your path that has the command yw secret" yw_of_person
  [ "$all_there" = yes ] || {
    say "Run this script without an option to install what is missing. $guide says more."
    return 1
  }
}

# main <the directory to find the checkout from> <the person's own path> [options...]
main() {
  set -euo pipefail
  umask 077
  checkout="$1"
  person_path="$2"
  shift 2
  local action=install
  [ "$#" -le 1 ] || action=unknown
  case "${1:-}" in
    '') ;;
    --check) action=check ;;
    --uninstall) action=uninstall ;;
    -h | --help)
      usage
      return 0
      ;;
    *) action=unknown ;;
  esac
  if [ "$#" -gt 1 ] || [ "$action" = unknown ]; then
    warn "It takes one option at most: --check, --uninstall or --help."
    return 2
  fi

  [ "$(uname -s)" = Darwin ] || die "yw-secretd needs macOS, whose keychain and windows it works with."
  user="$(id -u)" || die "The system does not say who you are."
  [ "$user" -ne 0 ] || die "Start this as yourself, without sudo: the host process and the vault are yours."
  at_terminal || die "Start this in a terminal: it shows what it builds and asks you."
  case "${HOME:-}" in
    /?*) ;;
    *) die "Your account has no home directory." ;;
  esac
  cd / || die "The directory / cannot be opened."

  domain="gui/$user"
  keychain="$HOME/Library/Keychains/yw-signing.keychain-db"
  # Not in the directory yw beside it: once that is there, yw no longer takes its state from the one it had
  # under its older name.
  own="$HOME/Library/Application Support/yw-secret"
  state="$own/host"
  log="$state/host.log"
  program="$own/bin/yw-secretd"
  agent="$HOME/Library/LaunchAgents/$label.plist"
  identity=""
  identity_unfinished=no
  work=""
  work_parent=""
  staging=""
  was_loaded=no
  replaced=no
  replacing=no

  "$action"
}

# One command, which bash has read to its end before it runs it: a change to this file while it runs
# changes nothing.
if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  case "$-" in
    *p*) ;;
    *)
      warn "Start this file itself, as scripts/install-secretd.sh, and not through a shell."
      exit 2
      ;;
  esac
  started_in="$(pwd -P)"
  started_with="${PATH:-}"
  own_environment
  main "$started_in" "$started_with" "$@"
  exit
fi
