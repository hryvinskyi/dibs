# Secrets for programs: `yw secret`

`yw secret` lets a program use a password or a token that the one who asked for the run never sees. The asker is usually
an agent. You store the value once, in a window of your own. Each time the asker wants a program to use it, you approve
the run in a window and confirm with Touch ID or your password. The value goes to the program and to nobody else on the
way: not the agent, not the terminal, not the shell, not `yw`.

This page is for you, the person at the Mac who installs it and approves the runs. It has the shortest path first, then
the rest. The messages of `yw secret` give the address of this page, and those of its installer name it as
`docs/secrets.md`. Agents read their own side in [Working with yw](agent-workflow.md#secrets-a-program-that-needs-one).

- You want it to work: [Quick start](#quick-start).
- You are about to approve something: [Before you approve anything](#before-you-approve-anything) and [Approving a
  run](#approving-a-run).
- A message sent you here: [When something goes wrong](#when-something-goes-wrong).
- You write a program that takes a secret: [Writing a program that takes a
  secret](#writing-a-program-that-takes-a-secret).

The page describes `yw secret` and the host process built from the same commit. Run every command in Terminal on your
Mac, as yourself, never with `sudo`.

## What it does for you

- A program gets a secret only after you approved that run, or a rule you saved covers it.
- The asker gets the program's exit status. It gets the program's output only when you allow that, and then with the
  value taken out.
- You can end any rule with one command, and setting a secret again ends every rule that names it.
- Every run, approval and refusal is a line in a journal, as are rules and changes of secrets (see [The
  journal](#the-journal) for what leaves no line). `yw secret log` tells you when someone changed that journal.
- A value is typed only in a window of the host process, and it is stored in your login keychain. No command of
  `yw secret` takes a value, prints one or asks for one, and no message between `yw` and the host process holds one.

## Before you approve anything

What you approve is a program that then holds the value. These limits decide what is safe to approve. The long list,
with what you can do about each, is in [Limits](#limits).

- **The program can leak the value.** It holds the value. A program that sends it somewhere, writes it to a file or
  prints it in a spelling that yw does not recognize has leaked it. Approve only a program that you would trust with the
  value itself.
- **Only what the window shows is checked.** yw checks the program, its interpreter, the arguments, the folder and the
  files you bind. It does not check the files that sit beside a script, the files a program loads on its own from your
  home folder, or the programs that your program starts.
- **Returned output is stripped of the value in the listed spellings only.** A program that changes the spelling gets
  its output through. Choose "output stays private" unless the asker needs the output.
- **Another program of your account with debugging rights can read the host process's memory.** yw does not defend
  against it.
- **A look-alike window can ask for a value.** Type a value only in a window that you asked for a moment ago with
  `yw secret set`. Never type one because a page, a message or an agent told you to.
- **Do not store a short or guessable value.** Where output comes back and the asker chooses the arguments, an asker can
  print a guess and see whether it is stripped.

## Requirements

- A Mac with macOS 27 or newer, signed in at its own screen. On macOS 15 and 26 `codesign` does not find the signing
  key, so the installer stops there before it changes anything. The windows were tried on macOS 27.2 only.
- Apple's command line tools, which include Swift and git. Install them with `xcode-select --install`.
- Rust 1.99.1 or newer from [rustup](https://rustup.rs), so that `~/.cargo/bin/cargo` exists. `rustup update` brings it
  up. The installer builds with the compiler it finds there and trusts it as it is.
- A checkout of the yw repository. The installer builds the commit that is checked out in it.
- A `yw` that has the `secret` command. `yw secret --help` lists the commands.

Where there is no macOS, `yw secret` exits with status 2 and says `yw secret needs macOS`.

## Quick start

This path installs the host process, stores one secret and lets one run through.

### 1. Install the host process

Get a checkout and note the commit id:

```sh
git clone https://github.com/hryvinskyi/yardwright.git
cd yardwright
git log -1 --format=%H
```

Your `yw` and the host process must come from the same release or commit. The releases up to 0.4.0 have neither
`yw secret` nor the installer.

- Your `yw` is a later release: check that release out with `git checkout v<version>`, where `<version>` is what
  `yw --version` prints, and note the commit id again.
- Your `yw` has no `secret` command, or you built it from a checkout: stay on the commit you have, and install `yw` from
  it with `cargo install --locked --path crates/cli`. Such a `yw` prints the number of the last release, so do not check
  that release out.

Compare the whole id with the one on the project's page, `https://github.com/hryvinskyi/yardwright/commit/<commit id>`.
Read `scripts/install-secretd.sh` before you run it. The program it signs can read every secret you store.

Start the installer. Start the file itself, as shown, and not with `bash`:

```sh
scripts/install-secretd.sh
```

The installer shows the commit's id and its subject, and asks you to type `yes`. Characters of the subject outside
ASCII are left out, so compare the id. It then builds that commit, which takes some
minutes. It downloads every library anew. Changes in your checkout that are not committed are not built.

macOS then opens dialogs. At the first install only, one asks for a new password for a keychain named `yw-signing`.
Choose a password that you use nowhere else, and keep it where no program of yours can read it. Then one or two ask for
the password of that keychain, for the program `codesign`. Choose **Allow**. Never choose **Always Allow**. Refuse every
other dialog. [The signing key](#the-signing-key) says why.

The installer ends with:

```text
yw-secretd runs, and launchd starts it whenever you sign in. The signing keychain is locked again.
Its log is /Users/<you>/Library/Application Support/yw-secret/host/host.log.
Store a secret with: yw secret set <name>
```

The last line appears when the `yw` on your path has the `secret` command. If it has none, install `yw` from the
checkout as above.

### 2. Check that it answers

```sh
yw secret list
```

Expected, on standard error, while no secret is set:

```text
yw: No secret is set. yw secret set <name> opens the window in which one is.
```

If the answer is `No host process of yw secret answers on this Mac`, see [When something goes
wrong](#no-host-process-of-yw-secret-answers-on-this-mac).

### 3. Store a secret

```sh
yw secret set deploy-token
```

The command prints `Type the value of deploy-token in the window of yw-secretd. It opens once nothing else waits for
your answer.` The window has two password fields. Type the value in both and press **Store**. A right-click in a field
pastes. macOS then asks you to authenticate with Touch ID, your watch or your password. Its reason reads `store a value
as the new secret deploy-token`.

```text
deploy-token is set.
```

`yw secret list` prints `deploy-token`. It never prints a value.

### 4. Let one run through

Write a script that reads the secret and prints it. Save it as `show-token.sh` in an empty folder and make it executable
with `chmod +x show-token.sh`:

```sh
#!/bin/sh
token=$(cat "/dev/fd/$YW_SECRET_FD_API_TOKEN")
echo "the token is $token"
```

Ask for a run, as an agent would:

```sh
yw secret run --env API_TOKEN=deploy-token --reason "Try yw secret" -- ./show-token.sh
```

`--env API_TOKEN=deploy-token` says that the program finds the secret `deploy-token` under the name `API_TOKEN`. The
program reads it from the descriptor whose number is in `YW_SECRET_FD_API_TOKEN`.

The approval window opens. Read the three rows. **Secret** shows `deploy-token as API_TOKEN`. **Runs** shows the program
and its arguments. **Asker's reason** shows your words, `Try yw secret`. Click the line that starts with `Settings:` and
choose **The output comes back to the asker, with the values taken out**. Leave the list above the
buttons at **Only this time**. Press **Allow**, then authenticate. The authentication's reason reads
`use deploy-token once, returning the output to the one who asks, in /…/show-token.sh`.

Expected output:

```text
the token is [secret deploy-token]
yw: The program ended with status 0.
```

The window started with the output private, so without that choice you would have read `Its output is private` and no
output at all. The mark `[secret deploy-token]` stands where the value was.

Look at what was recorded:

```sh
yw secret log
```

It lists `asked`, `approved (once)`, `starting` and `ended (status 0)`, each with the run's id and the operation key.
You approved this run only, so no rule was saved, and `yw secret rules list` says `There is no rule`.

## How it works

- **The command** `yw secret` sends one request over a Unix socket and prints the answer. It has no checkout, sign-in or
  server. A request names secrets and never holds a value.
- **The host process** `yw-secretd` runs in your login session, started by launchd. It owns the socket, the windows, the
  vault, the journal, and the start of every program. Nothing else can show the windows or read the vault.
- **The vault** is one item in your login keychain, named by the service `dev.yardwright.secretd`. It holds the values,
  the rules, the journal's key and the output key. It trusts the host process by its signature, so only a `yw-secretd`
  signed with your signing identity opens it.

A run goes in this order:

1. The asker runs `yw secret run`. The command sends the program, its arguments, the folder, the names of the secrets,
   the bound files and the reason.
2. The host process reads the program and the files and looks for a rule that covers exactly this request.
3. When no rule covers it, the host process opens the approval window. You choose, press **Allow** and authenticate.
   Nothing runs, and no rule is kept, until the authentication succeeds.
4. The host process starts the program with the values, writes the outcome to the journal and answers the command.

A program gets each value through a descriptor that only it has. Where you choose environment delivery, the variable
named in `--env` holds the value instead. See [Output: private or returned](#output-private-or-returned) for what the
asker gets back.

## Approving a run

When no rule covers a run, a window asks you. The window and the authentication after it are the only things that start
a run without a rule, so read the window before you press anything.

### What the window shows

The question names the program and the secrets: `Let “deploy.sh” use “deploy-token”?` or, for several secrets,
`Let “deploy.sh” use 2 secrets?`. A name longer than 40 characters is cut in the question and stands whole in the row
**Runs**.

Three rows are open, with no click:

- **Secret**: each secret and the name the program finds it under, such as `deploy-token as API_TOKEN`.
- **Runs**: the real path of the program and every fixed argument, on one line, quoted as a shell would read it back.
- **Asker's reason**: the asker's own words. The asker chooses them, and the label is the window's.

Under them are folded lines. Click a line to open its text:

- **Checked**: names what was checked, for example `Checked: program, interpreter, folder, 2 arguments, 1 bound file`.
  Its text lists the program's real path, the interpreter and its argument, the folder, each argument and the file it
  names, the bound files, and, where a task rule is offered, what it covers. Where an argument names a file, it says
  that the program may get a private copy.
- **The script** and **The file of argument N**: the text of the script, and of each file that a fixed argument names,
  with numbered lines. The text comes from the same read that decides the rule's key. Up to 64 KiB of it is shown for a
  request. The line says how much is left out, or that a file is not text.
- **Settings**: the line always shows the current choices, for example
  `Settings: exactly these 2 arguments; output stays private; values through a descriptor`. Click it to open the three
  controls below.

Characters that could mislead the eye are written as what they are, between two brackets, such as `⟨line feed⟩`,
`⟨U+202E⟩` or `⟨300 spaces⟩`. So an argument cannot pass for two, or hide the text that follows it. Characters of
private use, such as the icons of some terminal fonts, are written so too, as in `⟨U+E0B0⟩`.

The window draws every text in the order of its characters. Words in Hebrew or Arabic therefore read letter by letter
from the left, and the arguments stand in the order the program gets them.

### What you choose

The window starts at the strict choice of every control. Nothing in a request changes that.

| Control | Choices | What each means |
|---|---|---|
| Arguments | Exactly these N arguments (the start); the first N, the first N-1, down to the first 1, each "as shown: after that, anything may follow" | With fewer fixed, an approval covers any arguments after them. Those arguments are not read, copied or checked. |
| Output | Stays private (the start); comes back to the asker, with the values taken out | See [Output: private or returned](#output-private-or-returned). |
| Values | Through a descriptor that only the program has (the start); in the environment | In the environment, your other programs can read the values with `ps` or a system call. |
| How long, in the list above the buttons | Only this time (the start); For this task; Always | How long the approval lasts. See [Rules](#rules). |

The choice **For this task** is offered only when `yw secret run` is started under an agent host that tells its shell
commands which process it is (not every one in [Agent hosts](hosts.md) does). The window then names the process, its
number and since when it runs, and says that the rule covers everything started under it until it ends.

The buttons are **Don't allow** and **Allow**. Return and Escape refuse. So does closing the window. After **Allow**,
the system asks you to authenticate. Its reason names the secrets, how long the approval lasts, every choice that is not
the strict one, and the program last. Compare it with the window. When it names a choice you did not make, refuse.

A window and an authentication each wait five minutes for you. A request can use both, so it can hold your turn for ten.
One thing is put to you at a time: a window with its authentication, the authentication of a `set`, or that of an opened
output. Five more requests wait in line. The next is told `too many others wait for the person to answer`. An agent can
fill that line. It then delays you and lets nothing through.

## Setting a secret

```sh
yw secret set <name>
```

`<name>` has 1 to 64 lowercase letters, digits, `-`, `_` or `.`, and starts with a letter or a digit. A window opens
with the title `Type the value of “<name>”`. It says whether the value replaces one, and takes the value twice. A value
is one line of 1 to 8192 bytes with no NUL. When the two fields differ, the window says
`The two values are not the same. Type it again, twice.` Then the system asks you to authenticate. Its reason reads
`store a value as the new secret <name>` or `replace the value of the secret <name>`.

- **A value is typed in that window and nowhere else.** The terminal, a pipe, an argument and a variable take none. What
  you pipe into `yw secret set` is not read.
- **Setting a secret ends every rule that names it,** saved rules and rules for a task, and makes a fresh output key.
  The command says how many ended. Every rule that covers a value was then approved after that value was stored.
- **The price is one new approval after each change of a password.**
- A secret you decline to set, by closing the window or not authenticating, changes nothing and leaves no journal line.

How to tell when not to type: you typed `yw secret set <name>` a moment ago, your terminal printed
`Type the value of <name> in the window of yw-secretd`, and the window names the same secret. In any other case, close
the window.

## Rules

A rule is an approval kept. It covers one request exactly, so the next run of it needs no window.

| Choice | Holds until |
|---|---|
| Only this time | The run ends. No rule is kept. |
| For this task | The agent host's process ends, the host process restarts, or one of its secrets is set. The rule covers everything started under that process, which may be a terminal program. |
| Always | You revoke it, or one of its secrets is set. |

A rule covers a request only when all of these are what they were when you approved it:

- the program, by real path and content;
- the interpreter, by real path, content and its one argument;
- each fixed argument as text, and also by real path and content when it names a file;
- whether more arguments may follow;
- the folder the command ran in, by real path;
- each variable name with the name of its secret;
- each bound file, by real path and content.

Delivery and output are what the rule permits. They are not part of the key. A rule that does not bind a file the
request names does not cover it. Where several rules match, an exact rule goes before one with free arguments, and then
the rule that fixes more arguments.

List the rules:

```sh
yw secret rules list
```

```text
54e5459a8ed11a40fb45186419455cab237a8d6dbb0e539d7947565d423542a6
  program: /opt/tools/deploy.sh
  more arguments: no others
  folder: /opt/tools
  secret: deploy-token as API_TOKEN
  the program gets it: through a descriptor
  output: comes back to the asker
  approved: 2026-12-17T00:53:22.164798Z
  holds: until it is revoked or one of its secrets is set
```

The first line is the rule's key, the SHA-256 digest of the request. End a rule with it:

```sh
yw secret rules revoke <key>
```

The next run of that request asks you again. To end a rule for certain, set the secret again. See [Limits: the vault and
the key](#limits-the-vault-and-the-key).

Find out what a request would meet, without running, asking or recording anything:

```sh
yw secret check --env API_TOKEN=deploy-token -- /opt/tools/deploy.sh staging
```

It prints `It would run without asking: the rule <key> covers it.`, or `The person would be asked.`, or says why the
request cannot run and exits 1.

## Output: private or returned

The window starts at private output.

- **Private.** The asker gets the exit status and the word that the output is private, and nothing else. The output is
  sealed under the vault's output key. You read it with `yw secret log --open <run>`, which opens a window of the host
  process after you authenticate. The window `yw: the output of run <run>` shows both streams as the program wrote them.
  You can select the text and copy it with a right-click. The host process keeps the newest 20 outputs. After any secret
  is set, the older ones cannot be opened. That window shows the output **as written**: a program that prints its value
  shows it to you there, and to a screenshot.
- **Returned.** The asker gets each stream apart, with every occurrence of each value replaced by `[secret <name>]`. The
  host process holds the output until the program ends, strips it, then returns it. It keeps at most 10 MiB for the two
  streams together.

A program can leave a process behind that still has its output open. The host process waits two seconds for it, then
ends the run with what was written until then. So a returned stream ends in one of four ways, and the command says which
unless it is whole:

| The stream | What the command says | What is left out at the end |
|---|---|---|
| ended by itself | nothing | Nothing. |
| was longer than what is kept | `is cut: it wrote more than is kept` | The last bytes, always the same number for the same secrets. |
| was still being written by a process left behind | `is cut: a process it left behind was still writing when the run ended` | The same. |
| was only still open, with nothing written for half a second | `A process it left behind still had its standard output open when the run ended` | Nothing. |

Where bytes are left out, the end may have fallen inside a value, and nobody finds a part of one. The number never
depends on the output, since it would then tell the asker how a value begins.

Stripping finds these spellings of a whole value: as it is; with any of its bytes percent-encoded, in digits of either
case, and a space also as `+`; in hexadecimal of either case; and in base64 of either alphabet, padded or not, alone or
inside the encoding of something longer. A single line break may stand between any two characters of hexadecimal and
base64, as the usual tools wrap them. See [What stripping does not catch](#limits-what-stripping-does-not-catch).

## The journal

The host process writes one JSON line for each event: asked, approved, refused, starting, ended, rule saved, rule
revoked, secret set, output opened. A line holds the names of the secrets, the operation key, the work item when the
asker gave one, and the outcome. It holds no argument, path, host or value. Each line carries a keyed hash chained to
the line before. The host process writes and syncs a line before the step it records goes on, so when a line cannot be
written, the step does not happen.

```sh
yw secret log
```

prints the entries, oldest first. The file is `~/Library/Application Support/yw-secret/host/journal/<vault id>.jsonl`.
Until the first secret is set there is no vault, no journal key and no journal, so a refusal before that leaves no line.

- **A line that was changed, removed from the middle, moved or put in** is reported. The command shows the entries up to
  it, then prints `The journal was changed at line N by something other than the host process` and exits 1.
- **Lines removed from the end are not noticed.** A damaged last line cannot be told from a crash. The command prints
  `Line N of the journal was not written to its end, as after a crash.`
- **A declined `set` and a declined opening of output leave no line,** because their lines are written after the
  authentication.
- **The journal is refused above 256 MiB.** Nothing runs until you move the file away. A new journal then starts, and
  the old file stays where you put it, as evidence.

### Evidence for a work item

Give the asker's runs a work item with `--item <item>`. Then:

```sh
yw secret log --summary --item gh:acme/widgets#42
```

```text
journal: holds
asked: 1
approved: 1
starting: 1
ended: 1
rule saved: 1
operation: 54e5459a8ed11a40fb45186419455cab237a8d6dbb0e539d7947565d423542a6
```

It prints counts and operation keys only: no name of a secret, host, path or argument. Hand it to
`yw done <item> --evidence <file>`. A key is a digest of the request, so whoever can guess the program, the arguments
and the folder can test the guess against it. The summary says whether the journal it was read from holds.

## Which programs run

- **A program with a `#!` line.** yw resolves its interpreter once and starts it directly. `#!/usr/bin/env NAME` looks
  `NAME` up in `/usr/bin`, `/bin`, `/usr/sbin`, `/sbin`, `/usr/local/bin` and `/opt/homebrew/bin`, in this order and
  nowhere else, and takes no options. Any other `#!` form is refused: the path must be absolute, with at most one
  argument.
- **The interpreters.** `bash`, `sh`, `dash`, `zsh`, `perl`, `ruby`, `python`, `expect`, `node` and `php`, with or
  without a version at the end of the name (`python3.14` is `python`). Any other interpreter is refused with
  `yw does not know how to give a script to <name> safely`.
- **A native program.** A program that the system loads itself runs as it is. An executable that is neither a script
  with a `#!` line nor a native program is refused.
- **A script has no name.** yw gives the interpreter the script through a pipe. The script sees `/dev/fd/<n>`, or `-`
  for `python` and `ruby`, as its own name. It finds no files beside itself, so it uses absolute paths or the working
  directory.
- **A private copy.** Of a program, an interpreter or a file argument that your account could change, the program gets a
  private copy, and the copy's path stands in place of the argument. The copy can be read and not written, and it is
  deleted when the run ends. So a program that writes its result into a file it got as a fixed argument fails or loses
  it. Give it that path in a form that is not a whole path, such as `--out=<path>`, and the program gets the path as you
  typed it. A program that looks for its libraries beside itself does not start from a copy, and the run ends with
  signal 6. Homebrew's `node` is one. Use an installation that your account cannot write to, or a build that needs no
  library beside it, such as the download from Node's own site.
- **Node.** The lowest version is 20.10. An older one does not know an option that yw starts it with, and ends with
  `bad option`.
- **The environment** is `HOME`, `USER`, `LOGNAME`, `SHELL`, `PATH`, `LANG`, `TMPDIR` and `xcrun_nocache`, then the
  values. `PATH` is the search path above. `TMPDIR` is a folder `/private/tmp/yw-<id>`, closed to everybody but you and
  deleted when the run ends. Its id is drawn for it and is not the run's id. The standard input is empty. No
  descriptor is open but those of the values and, for a script, the one its interpreter reads it from. The working
  directory is the folder you ran the command in.
- **Apple's developer tools.** `/usr/bin/python3`, `/usr/bin/git` and others only look up the real program and start it.
  They read its place from a cache file that any program of your account can write. `xcrun_nocache=1` makes them ask the
  system instead. They may still write to that file.
- **Names that cannot carry a secret.** The command refuses a variable that yw sets, or that changes how a program loads
  or starts: `HOME`, `USER`, `LOGNAME`, `SHELL`, `PATH`, `LANG`, `TMPDIR`, `BASH_ENV`, `BASHOPTS`, `DEVELOPER_DIR`,
  `ENV`, `IFS`, `NODE_OPTIONS`, `NODE_PATH`, `PERLLIB`, `PHP_INI_SCAN_DIR`, `PHPRC`, `RUBYLIB`, `RUBYOPT`, `SDKROOT`,
  `SHELLOPTS`, `TOOLCHAINS`, `ZDOTDIR` and every name that starts with `DYLD_`, `LD_`, `GIT_`, `SSH_`, `PYTHON`,
  `PERL5`, `YW_` or `xcrun_`. A variable name is 1 to 64 ASCII letters, digits or `_`, and does not start with a digit.
- **Refusals.** A fixed argument that leads through a folder or to a file that your account cannot read is refused. The
  files of one request together hold at most 1 GiB.
- **Limits of a request.** Up to 16 secrets, 256 arguments and 32 KiB of arguments, 32 bound files, a reason of at most
  500 characters and a work item of at most 200.
- **The end of a run.** The program leads a process group of its own. When the asker goes away, the group gets `TERM`,
  and `KILL` five seconds later. A program that leaves its group outlives the end of the run.
- **A script that ends before its first line.** When a `zsh`, `expect` or `node` script ends with an error message
  before its first line ran, nothing of it ran. Run it again.

## Install, update and uninstall

### Where everything is

| What | Where |
|---|---|
| The host program | `~/Library/Application Support/yw-secret/bin/yw-secretd` |
| The launchd agent | `~/Library/LaunchAgents/dev.yardwright.secretd.plist` |
| The host process's folder | `~/Library/Application Support/yw-secret/host/` |
| The socket, the lock | `host.sock`, `host.lock` in that folder |
| The journal, the private outputs, the runs' folders | `journal/`, `outputs/`, `runs/` in that folder |
| The file that names the vault's item | `vault` in that folder |
| The host process's log | `host.log` in that folder |
| The signing keychain | `~/Library/Keychains/yw-signing.keychain-db` |
| The vault | An item with the service `dev.yardwright.secretd` in `~/Library/Keychains/login.keychain-db` |

`Library`, `Application Support` and `yw-secret` must be real directories of yours, not links, and writable by nobody
else. So must your home folder, which may itself be reached through a link. The host process refuses to start otherwise,
and its log names the path and the fault. The folder `host` and everything the host process makes in it are closed to
everybody but you.

The host process's log holds the kinds of requests and the system's causes. It holds no name of an argument and no
value. The installer makes a new log at each install. The log has no limit of its own. When it grows large, empty it in
place and do not delete it, since the running host process would go on writing to the deleted file:

```sh
: > "$HOME/Library/Application Support/yw-secret/host/host.log"
```

### The installer

`scripts/install-secretd.sh` takes at most one option:

- no option: build, sign and install;
- `--check`: say what is there and what is missing, and change nothing;
- `--uninstall`: end the host process and remove its program;
- `-h`, `--help`: print the usage.

Start it as `scripts/install-secretd.sh` in a checkout, in a terminal, as yourself, with a screen session open at the
Mac. It builds the commit that is checked out and never what is uncommitted. It runs the system's own programs in an
environment of its own and gives cargo a home of its own, so it downloads every library anew. When the new host process
does not start, the installer puts back what was there. One that answers with an error counts as started, so an update
also goes through when the vault is locked, damaged or lost. `yw secret list` then says which.

The installer checks three things that another program of your account could change while it works:

- **The files it compiled.** It compares them with the commit before and after the build.
- **The identity it made.** At the first install, it compares the fingerprint of the identity in the signing keychain
  with the one it made.
- **A second installer.** One install or uninstall runs at a time. `--check` can run beside it.

`--check` prints one line per fact, `ok` or `missing`: the command line tools, Rust, the signing identity, the signed
host process, its agent, whether the agent is loaded, and a `yw` on your path that has `secret`. It exits 1 when
something is missing.

### Update

1. In the checkout, bring in the commit you want. For a `yw` that is a release after 0.4.0, run
   `git checkout v<version>`, where `<version>` is the number after `yw` in what `yw --version` prints. For a `yw` you
   built from a checkout, build both from one commit, as in [Quick start](#1-install-the-host-process).
2. Compare the whole commit id with the project's page, as at the first install.
3. Run `scripts/install-secretd.sh` again.

The identity and the vault stay, so the new program opens the vault. An update ends the rules **For this task** and
whatever runs. The rules **Always** and the secrets stay. When `yw` and the host process speak different versions of the
protocol, the command says `the host process speaks version <n> of the protocol`. Install the host process that came
with your `yw`.

### Uninstall

```sh
scripts/install-secretd.sh --uninstall
```

It ends the host process and removes its program and its agent. **Your vault and the signing identity stay.** Installing
again brings your secrets back. The installer prints the commands that remove the rest. Run them only when you want the
secrets gone:

```sh
security delete-generic-password -s dev.yardwright.secretd
rm -r "$HOME/Library/Application Support/yw-secret/host"
security delete-keychain "$HOME/Library/Keychains/yw-signing.keychain-db"
```

Run the first line until it finds nothing. The second deletes the journal, the private outputs and the log with the
folder. The third deletes the signing identity, and no vault outlives it. macOS may ask you to allow a deletion.

## The signing key

The vault trusts the host process by its signature. The installer signs `yw-secretd` with an identity that it makes
once, in the keychain `yw-signing`, under a password that only you know. It locks that keychain again right after
signing, whatever happens, and keeps it out of the list of keychains that programs search.

- **Whoever can sign with that identity can read the vault.** The signing key is as sensitive as the values.
- The key trusts no program, `codesign` included, so each use asks you. That is why you choose **Allow** and never
  **Always Allow**: with **Always Allow**, any program of yours could have `codesign` sign for it without a dialog.
- Every `yw-secretd` ever signed with the key can read the vault, older ones too. After a fault in one is fixed, only a
  new identity and new values shut the old binary out.
- **Keep a backup of the signing keychain file and of its password.** Without them an update cannot open the vault, and
  you type the secrets again. Store the password where no program of yours can read it.

## Limits

This is the full list. Each entry says what yw does not do and what you can do about it.

### Limits: a recipient

- **A program that gets a secret can leak it.** Choose what you approve.
- **Where output returns and arguments are free, an asker can test a guess.** It prints the guess and sees whether it
  was stripped. Do not store short or guessable values.

### Limits: what stripping does not catch

Stripping finds the spellings listed under [Output: private or returned](#output-private-or-returned) and nothing else.
It does not catch:

- a part of a value, which includes the first pieces of one that a process left behind writes in pieces, when the last
  piece comes after the run ended;
- a value reversed, in another case, or with something between its characters;
- an encoding of an encoding;
- JSON, shell, HTML or C escapes, `\/` among them;
- hexadecimal with separators;
- base64 or hexadecimal wrapped with indentation, or with more than one line break in a row;
- base32, base58, decimal, UTF-16, compressed or encrypted output.

A value of a few characters is also found where it was not meant, in ordinary text, and replaced there.

### Limits: what is checked

- **Files beside a script, and programs it starts, are not checked** unless the rule names them as bound files. Nor are
  the files a program loads on its own from your home or its folder, such as a Python user site, `~/.zshenv` or
  `~/.curlrc`. A hostile program that can write them runs inside the approved one.
- **Only an argument that is, whole, the path of a file is read as one.** `--config=path` and `@path` are text. Name
  such a file with `--bind`.
- **A bound file is checked right before the start, and the program opens it later by its own path.** A program of your
  account can change it in between, with the whole run to do it in. The same holds for the private copy of a program, an
  interpreter or a file argument. A script started directly is safe from this. `bash script` is not, because the script
  is then a file argument.

A worked example. `/opt/tools/deploy.sh` sends the secret to the host that its first argument names, by calling
`ssh -F /opt/tools/ssh-config <alias>`. The alias `staging` stands in `/opt/tools/ssh-config`, and that file says which
host `staging` means. The window shows the script and the argument `staging`, and you approve them. If the file is not
bound, a program of your account that can write it can point `staging` at a host it controls, and the approved script
then sends the secret there. Bind the file, so that a change to it asks you again:

```sh
yw secret run --env DEPLOY_TOKEN=deploy-token --bind /opt/tools/ssh-config \
  --reason "Deploy the staging build" -- /opt/tools/deploy.sh staging
```

### Limits: windows

- **A look-alike window can ask for a value.** A value is typed only in the host process's window, but any program can
  draw one like it. See [Setting a secret](#setting-a-secret).
- **A value is pasted with a right-click** in the field.
- **macOS keeps copies of a typed value** in the host process's memory, in the fields and their editor. The host process
  cannot wipe them, so they stay there for an unknown time. Copies of a value given through the environment stay in its
  memory too.
- **A request can hold your turn for ten minutes** and the line holds five more. See [What you
  choose](#what-you-choose).

### Limits: other programs of your account

- **A program of your account with debugging rights is out of scope.** So is one that can sign with the signing key, and
  one that changes the toolchain the installer builds with. The Rust toolchain in your home folder is trusted as it is.
- **The installer does not see every change during the build.** It misses a change to the source that was undone before
  the build ended, and a change to the libraries that cargo downloaded or to what it had compiled so far.
- **Another program of your account can** end or kill the host process, take its place before it starts, fill its line
  of requests, and make the vault count as lost by writing to the file that names it. It gets no value by any of these.
- **An impostor at the socket can give false answers.** What `yw secret list` prints is no proof of what the vault
  holds. `yw secret` refuses a folder or a socket that is not yours alone.
- **After a kill, a program that runs goes on without the host process.** Its private folders are deleted at the next
  start.
- **A connection that ends without an answer after a run was asked for** means that nobody knows whether the program
  ran. `yw secret log` says.

### Limits: the vault and the key

- **An older copy of the signing keychain, or of the vault's keychain,** may be brought back by a program that can write
  those files, with a rule revoked since. To end a rule for certain, change the password it was for: set the secret
  again.
- **A program can delete the vault and plant one with made-up secrets in it.** Your values are safe from that, but the
  planter knows that vault's journal key and can rewrite the journal from then on. The sign is that your secrets are
  gone, or that `yw secret list` shows names you never set. Then remove the vault and set your secrets anew. See [The
  vault is lost](#the-vault-is-lost).
- **A program that stopped the host process before it started, or replaced the signed program,** may have read the
  vault. Whoever can sign with your identity can too. See [The signing key](#the-signing-key).

### Limits: the journal

- Removed last lines are not noticed, and a damaged last line looks like a crash.
- A declined `set` and a declined opening of output leave no line.
- Anyone who can guess a request can test the guess against an operation key.

## Commands

All of them take `--json`, which prints every answer as JSON on standard output. A failure prints
`{"error":{"code":"…","message":"…"}}` there. Names and words below are those of `yw secret --help`.

| Command | What it does |
|---|---|
| `yw secret list` | Lists the names of the secrets. |
| `yw secret set <name>` | Opens a window in which you type the value of a secret, new or in place of another. Reads nothing from the terminal or a pipe. |
| `yw secret check --env <NAME=SECRET>… [--bind <FILE>…] -- <program> [<argument>…]` | Says whether a run would go ahead unasked, would be put to you, or cannot run. Nothing runs, nobody is asked and nothing is recorded. Exits 1 when it cannot run. |
| `yw secret run --env <NAME=SECRET>… [--bind <FILE>…] --reason <reason> [--item <item>] -- <program> [<argument>…]` | Runs a program with secrets, once a rule covers it or you approve it. The program gets no standard input. |
| `yw secret rules list` | Lists the rules, saved and for a task, with what each covers and permits, and its key. |
| `yw secret rules revoke <key>` | Ends a rule, so that you are asked again. |
| `yw secret log` | Shows the journal, oldest entry first. Exits 1 when something other than the host process changed it. |
| `yw secret log --summary --item <item>` | Shows counts and operation keys for one work item. |
| `yw secret log --open <run>` | Has the private output of a run shown to you, in a window of the host process. |

Every `--env` gives one secret: `--env <NAME>=<secret>` names the variable the program looks for and the secret it finds
there. A run takes up to 16. `--bind` names a file the program depends on, such as its configuration. When the file
changes, you are asked again.

### Exit statuses

| Status | Meaning |
|---|---|
| 0 | `run`: the program ended with status 0. Other commands: done. |
| 1 | yw refused or failed: you refused, closed the window or did not authenticate, nobody answered in time, the request cannot run, the journal was changed, or no answer could be read. For `check`, the request cannot run. |
| 2 | A wrong command line, `HOME` not set, or a system that is not macOS. |
| 3 | No host process answers, the socket is not closed to others, or the host process speaks another version of the protocol. |
| 4 to 255 | `run` only: the program's own status. A signal is 128 and its number. A status outside 0 to 255 is 255. |

The program's own status 1, 2 or 3 looks like yw's. A script that has to tell them apart uses `--json`. A key `error`
means that yw failed. A key `ended` means that the program ran, and holds either `{"status": <n>}` or `{"signal": <n>}`.
After `ended`, the key `output` holds `{"returned": {"stdout": …, "stderr": …}}`, `"private"` or `"private_lost"`, and
the key `run` holds the run's id.

After `gave no answer that can be read`, read `yw secret log` before you run again. The command never sends a request
twice.

## When something goes wrong

Find your message by its words. The code is what `--json` prints under `error`. Where a message gives the
address of this page or names `docs/secrets.md`, the entry is here.

The host process's log is `~/Library/Application Support/yw-secret/host/host.log`. A line starts with the date and the
time in UTC, then names the kind of request and the cause. Look at its end:

```sh
tail -n 20 "$HOME/Library/Application Support/yw-secret/host/host.log"
```

### Messages of the command

#### No host process of yw secret answers on this Mac

Code `no_host_process`, exit 3. The full message ends with `says how to install it.`

- Nothing is installed. Follow [Quick start](#quick-start).
- It is installed but not running. Run `scripts/install-secretd.sh --check` in the checkout.
  `missing the agent is loaded` means that launchd does not run it. Sign out and in again, or run the installer again.
- It started and ended. The log says why. A line such as
  `the host process does not start: <path> is open to other users` names a folder with the wrong rights. Fix it with
  `chmod`, and the agent starts the host process again. `another host process runs already` means that a second one
  holds the lock.
- You are not signed in at the Mac's own screen. The host process runs in that session only.
- The command looks for the socket under `HOME`. A program that runs with another `HOME`, such as a sandboxed agent,
  looks elsewhere.

#### The system does not let this command reach the host process of yw secret

Code `socket_barred`, exit 3. The full message ends with `Run it outside a sandbox.` A sandbox that bars the socket
stops the command. Run the command outside it. When an agent runs the command, you have to allow the socket in the
sandbox of its agent host, or run the command yourself.

#### Nothing was asked: `<path>` is not closed to everybody but you

Code `untrusted_socket`, exit 3. The command asks nothing, because a program that took the socket's place could receive
the request. The folder `~/Library/Application Support/yw-secret/host` or the socket `host.sock` in it belongs to
another user, is open to others, or is a link. Look at both with `ls -ld` and `ls -l`.

- A folder that is open to others: you or a program changed it. Close it with `chmod 700 <path>`, and find out who
  changed it.
- A socket that is not yours: another program stands at its place. Run `scripts/install-secretd.sh` again. The new host
  process deletes what stands where the socket belongs and makes its own.

#### The host process speaks version N of the protocol

Code `other_protocol`, exit 3. The full message ends with `Install the host process that came with this yw`. Your `yw`
and the installed host process were built from commits that speak different versions. Update as described in
[Update](#update).

#### The vault is lost

Code `vault_lost`: `the vault is lost: its items are there, and which one is the vault is not known`. The login keychain
holds vault items, and the file `vault` in the host process's folder is missing or names none of them. Someone deleted
or replaced that file, or the folder. The host process opens, deletes and writes nothing, so nothing is lost. Look for
who removed the file. Two ways on:

- Put the file `vault` back from a backup of that folder, if you have one.
- Give the vault up, and type the secrets again: run `scripts/install-secretd.sh --uninstall`, run the first two
  commands that [Uninstall](#uninstall) lists, and install again. The signing identity stays. Do this also when
  `yw secret list` shows names you never set.

#### The system refused access to the vault

Code `vault_refused`. The vault item trusts the `yw-secretd` that created it, by its signature. A program signed
otherwise, with another identity or none, cannot open it. Run `scripts/install-secretd.sh --check`. When the signing
identity is the one you made first, run the installer again. When it is another one, the vault cannot be opened: give it
up as in [The vault is lost](#the-vault-is-lost).

#### The keychain that holds the vault is locked

Code `vault_locked`. The message ends with `Unlock the keychain, and ask again.` Open Keychain Access, choose the login
keychain and unlock it.

#### The vault was written by another version of yw / The vault's content is damaged

Code `vault_damaged`. The first form names a format number: a newer host process wrote the vault. Install the commit
that wrote it. The second form means that what the item holds cannot be read. Give the vault up as in [The vault is
lost](#the-vault-is-lost).

#### The vault could not be reached

Code `vault_unavailable`. The keychain failed in a way the host process has no word for. The log has the system's cause.
Try again, then sign out and in.

#### The journal was changed at line N by something other than the host process

Code `journal_broken`, exit 1. A line from N on does not match its chain, so the command shows nothing from there on.
Something other than the host process edited, removed, moved or inserted a line. That is a sign that a program of your
account touched your files, so read [Limits](#limits). Runs go on, and new lines are still written. To start a record
that shows clean, move the file `~/Library/Application Support/yw-secret/host/journal/<vault id>.jsonl` away and keep
it.

#### Line N of the journal was not written to its end, as after a crash

Not an error. The host process stopped while it wrote a line, or a program damaged the last line. Nothing needs doing.

#### The journal could not be written or read

Code `journal_unavailable`. The step that the line was for did not happen, so nothing ran. The log names the cause.

- `the journal has grown too large, and nothing runs until you move it away: <path>`: move that file away.
- `<path> is open to other users`, `belongs to another user`, `is not a directory`, `is not a regular file` or
  `has another name as well`: the folder `journal`, or the file, is not yours alone. Put it right, or move it away.
- A full disk or another system error: the log has the system's words.

#### The person could not be asked / The window could not be opened

Code `person_unavailable`. The message ends with `says what to do.` The host process cannot show a
window or ask the system for your authentication. Sign in at the Mac's own screen, and run
`scripts/install-secretd.sh --check`. The agent runs in the graphical session of your login, so a session over `ssh` has
none.

#### Too many others wait for the person to answer

Code `busy`. Five requests wait already, and one has your turn. The message ends with
`Answer or close the open window, and ask again.` Look for an open window.

The host process can also say `the host process has too many requests at once, so ask again later`. No window is
involved. Ask again after a short while.

#### The program could not be started

Code `not_started`. The message ends with `says what to do.` Nothing ran. The log has the last cause,
for example `a file of the run is open to other users`, or the system's own error.

#### The host process failed at that

Code `internal`. The message ends with `says what to do.` It names one of three causes:
`the host process failed at that`, `no random number could be drawn`, or
`the output of a run could not be kept or read`. The log says how. In the last case the run may have ended, and its
private output is lost: `yw secret log` shows the run. When it repeats, report it as an issue in the repository, with
the log's line and no value.

#### The host process of yw secret gave no answer that can be read

Code `no_answer`, exit 1. The message continues with what to do. After a run, it reads
`Nobody knows here whether the program ran: look at yw secret log before you run it again.` After a `set`,
`Nobody knows here whether the value was stored: yw secret log shows it.` After a `revoke`,
`yw secret rules list shows it.` The host process may have ended while it worked. For a run, the journal says `starting`
and then `ended` when the program ran to its end.

#### It was refused / Nobody answered in time / The one who asked is gone

Codes `refused`, `timed_out` and `withdrawn`, exit 1. You refused, closed the window or did not authenticate. Or five
minutes passed. Or the command ended while it waited.

#### The program `<program>` cannot be used

Code `cannot_bind`, exit 1. The same code covers `The script <program> cannot be started`,
`The folder <folder> cannot be used` and `The file <file> cannot be used`. The text after the colon says why:
`it does not exist`, `it is of the wrong kind`, `it is not executable`, `it cannot be read`,
`it is larger than what is read for one request`, `its first line names no interpreter in a form yw starts`,
`its interpreter <name> is itself a script`, `yw does not know how to give a script to <name> safely`. See [Which
programs run](#which-programs-run).

#### `<file>` changed after it was approved, so nothing was started

Code `changed`. A file, a secret or the rule changed between your approval and the start:
`a secret was set after the run was approved` and `the rule for this run ended before it started` are the other two
forms. Nothing ran. Ask again.

#### There is no secret named `<name>` / There is no rule with the key / There is no output of the run

Codes `unknown_secret`, `unknown_rule` and `unknown_output`. Check the name with `yw secret list`, the key with
`yw secret rules list` and the run with `yw secret log`. After any secret is set, the private outputs of earlier runs
cannot be opened. The message `the output of that run cannot be opened` (`unreadable_output`) says so.

#### The program was ended by signal 6

`run` exits with 134. A program that looks for its libraries beside itself does not start from a private copy. See
[Which programs run](#which-programs-run).

#### `unrecognized subcommand 'secret'`

The `yw` on your path has no `secret` command. The releases up to 0.4.0 have none. Update it with `yw self-update`, or
install it from the checkout with `cargo install --locked --path crates/cli`.

#### Set HOME to your home directory / yw secret needs macOS

Codes `no_home` and `needs_macos`, exit 2.

### Messages of the installer

These are the messages of `scripts/install-secretd.sh`. Most of them name `docs/secrets.md`.

#### yw-secretd needs macOS 27 or newer

Nothing was changed. Update macOS, then start the installer again.

#### The signing keychain … is gone, and a host process or a vault that belongs to it is there

A new identity could not open the old vault. Bring the keychain file `~/Library/Keychains/yw-signing.keychain-db` back
from your backup. Without a backup, give the vault up: run `--uninstall`, run the commands under
[Uninstall](#uninstall), and install again.

#### The signing keychain … does not hold exactly one signing identity

- You have no secret stored yet: delete the keychain with
  `security delete-keychain "$HOME/Library/Keychains/yw-signing.keychain-db"` and start the installer again.
- You have secrets: do not delete it. Look at what it holds with
  `security find-identity "$HOME/Library/Keychains/yw-signing.keychain-db"`. Restore the backup that holds one identity.
  When you cannot, give the vault and the identity up.

#### The installed `<program>` is not signed by the identity in `<keychain>`

One of the two was changed or replaced. A new program might not open the vault. Think of what you did: a restored backup
of one of them explains it, and the matching file puts it right. When you cannot say, treat it as a replaced program
that may have read every secret. Give the identity and the vault up, and change every password you stored. Then install
again.

#### If it asks nothing at all, the key is not yours alone

macOS asked nothing while the installer signed. The usual cause is an earlier click on **Always Allow**: any program can
then have `codesign` sign for it. Stop. Give the identity up: run `--uninstall`, delete the keychain with
`security delete-keychain "$HOME/Library/Keychains/yw-signing.keychain-db"`, delete the vault as under
[Uninstall](#uninstall), and install again. Your secrets are typed again, since a new identity cannot open the old
vault.

#### The program was not signed. Nothing was replaced.

The message goes on: `If you did allow codesign to use the key, another program may have had something signed`. You saw
a dialog that the installer did not start, or the signature failed after you allowed one. When you allowed only the
dialogs the installer announced, run it again. When you cannot say, another program may have had something signed with
your identity, which can read the vault: give the identity up as above.

#### Another program exchanged yw-secretd while it was signed

What was signed is not what was built, and it can read your secrets. Nothing was replaced. Give the identity up: run
`--uninstall`, delete the keychain with `security delete-keychain "$HOME/Library/Keychains/yw-signing.keychain-db"`,
delete the vault as under [Uninstall](#uninstall), and change every password you have stored.

#### What is in the signing keychain is not the identity that this script made

Another program put a key of its own there while the installer ran. The installer deleted that keychain and signed
nothing. No vault existed yet, so nothing is lost. Find that program before you install again.

#### The files that were compiled are no longer those of commit …

Another program changed the installer's copy of the source during the build. Nothing was signed or replaced. Find that
program before you install again.

#### Another run of this script is at work

One install or uninstall runs at a time, and this one changed nothing. The other one may still wait for your `yes` or
for a password. End it, or let it finish, and start again. After an installer was killed, close the password dialog it
left open, which still keeps the next one out.

#### The yw that was just built cannot ask for a host process

The installer asks the host process through the `yw` of the same commit, and that `yw` does not run or does not know the
command. Nothing was replaced, and the installed host process goes on. Check out another commit and start again.

#### Run this script without an option to install what is missing

`--check` ends with this line and `docs/secrets.md says more.` It listed what is missing as `missing <what>` lines. Each
line names one thing: the command line tools, Rust at `~/.cargo/bin/cargo`, the signing identity, the signed host
process, its agent, the loaded agent, or a `yw` with the command. Run the installer without an option, and it installs
what is missing. For `a yw on your path that has the command yw secret`, update `yw` as in [Quick
start](#1-install-the-host-process).

#### Others

- `Start this file itself, as scripts/install-secretd.sh, and not through a shell.` Start it as
  `scripts/install-secretd.sh` and not `bash scripts/install-secretd.sh`.
- `Start this in a terminal` and `You are not signed in at this Mac's own screen`: run it in Terminal on the Mac.
- `Start this as yourself, without sudo`.
- `The build needs Apple's command line tools` and `The build needs Rust`: see [Requirements](#requirements).
- `You did not type yes, so nothing was built.`
- `The new host process did not answer within 10 seconds. <log> may say why.` Read the log.
- `A host process that this script did not install still answers. End it, and start again.`
- `The host process that runs did not end within 25 seconds.`
- `~/Library/Keychains cannot be opened` or `The system gives no lock on ~/Library/Keychains`, with the whole path:
  nothing was changed. The folder has to be yours and open to you.

## Writing a program that takes a secret

This section is for whoever writes a program that `yw secret run` starts. It gets each value from a descriptor. These
rules keep the value from leaking through the program itself.

- **Read the descriptor once.** It holds exactly the value and then ends. The number is in `YW_SECRET_FD_<NAME>`, where
  `<NAME>` is the name given to `--env`.
- **Start every other program with it closed.** The descriptor is inherited by what you start. So is the one a shell
  script is read from, which holds no value. In a shell, close the value's after you read:

  ```sh
  fd=$YW_SECRET_FD_DEPLOY_TOKEN
  token=$(cat "/dev/fd/$fd")
  eval "exec $fd<&-"
  ```

- **Never open a path that an argument names while the descriptor is open.** `/dev/fd/3` is such a path, and the asker
  can give it as an argument. A program that opens it reads the value as a file, and its error text can hold pieces of
  it that stripping does not match.
- **Take options only before the fixed arguments.** The asker may add free arguments after the fixed ones. One that
  starts with `-` must not be read as an option.
- **Do not print the value, and do not pass it on a command line.** Any program of the same account can read a command
  line.
- **Use absolute paths.** A script has no path of its own and finds no files beside itself.
