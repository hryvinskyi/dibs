//! The interpreters that are known to take a script that has no name.

use std::io;
use std::path::Path;

use crate::handover::Handover;

/// How an interpreter takes a script that has no name any more. It reads the script from a pipe, which
/// no other program can open, so nobody can change what it has still to read.
pub(crate) trait ScriptWay: Send + Sync {
    /// Hands `script` over, and gives the words that stand for it on the command line: the options the
    /// interpreter needs for this, and the script's name.
    fn give(&self, script: io::PipeReader, to: &mut Handover) -> (&'static [&'static str], String);
}

/// The script has a descriptor of its own, and its path is the name.
struct ByDescriptor {
    options: &'static [&'static str],
}

/// The script is the standard input. Only for an interpreter that reads all of it before it runs any:
/// with another one, a program the script starts would read the rest of the script.
///
/// Python and Ruby ask about a script's path before they open it. Apple's Python then runs nothing
/// of a file it was given as a descriptor, and ends with success. Ruby fails now and then, since macOS
/// sometimes denies that a descriptor is there while other programs ask about theirs.
struct ByStandardInput;

impl ScriptWay for ByDescriptor {
    fn give(&self, script: io::PipeReader, to: &mut Handover) -> (&'static [&'static str], String) {
        (self.options, to.descriptor(script))
    }
}

impl ScriptWay for ByStandardInput {
    fn give(&self, script: io::PipeReader, to: &mut Handover) -> (&'static [&'static str], String) {
        to.input(script);
        (&[], "-".to_owned())
    }
}

const DESCRIPTOR: &dyn ScriptWay = &ByDescriptor { options: &[] };

/// Node reads a script twice when it finds that it is an ES module. The second time a pipe is at its
/// end, and node runs nothing and ends with success. Without the search for modules it says that the
/// script cannot be read.
const NODE: &dyn ScriptWay = &ByDescriptor {
    options: &["--no-experimental-detect-module"],
};

/// Those that were seen to run a script longer than any buffer to its last line, in the way beside
/// their name.
const KNOWN: [(&str, &dyn ScriptWay); 10] = [
    ("bash", DESCRIPTOR),
    ("dash", DESCRIPTOR),
    ("expect", DESCRIPTOR),
    ("node", NODE),
    ("perl", DESCRIPTOR),
    ("php", DESCRIPTOR),
    ("python", &ByStandardInput),
    ("ruby", &ByStandardInput),
    ("sh", DESCRIPTOR),
    ("zsh", DESCRIPTOR),
];

/// How the interpreter at this real path takes a script, when that is known. The version at the end of
/// its name does not count: `python3.14` is `python`.
pub(crate) fn way_of(interpreter: &Path) -> Option<&'static dyn ScriptWay> {
    let name = name_of(interpreter);
    let name = name.trim_end_matches(|last: char| last.is_ascii_digit() || ".-".contains(last));
    KNOWN
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, way)| *way)
}

/// The name of the program at `path`.
pub(crate) fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
