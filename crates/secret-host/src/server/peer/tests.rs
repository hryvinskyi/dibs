use std::os::unix::net::UnixStream;

use nix::unistd::Uid;

use super::is_of;

#[test]
fn a_connection_of_another_user_is_told_from_one_of_this_user() {
    let (stream, _other_end) = UnixStream::pair().unwrap();
    let me = Uid::effective();
    assert!(is_of(&stream, me));
    assert!(!is_of(&stream, Uid::from_raw(me.as_raw() + 1)));
}
