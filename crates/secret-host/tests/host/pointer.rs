use std::fs;

use yw_secret_host::VaultPointer;

use super::support::{Home, bits};

#[test]
fn the_name_kept_last_is_the_one_read_whatever_a_crash_left_of_another() {
    let home = Home::new();
    let pointer = VaultPointer::new(home.places());
    assert_eq!(pointer.read().unwrap(), None);

    pointer.write("a first name that is long").unwrap();
    assert_eq!(
        pointer.read().unwrap().as_deref(),
        Some("a first name that is long")
    );
    // A name is never in two pieces: another one takes the place of the file as a whole.
    let path = home.places().vault_pointer();
    let mut before = fs::File::open(&path).unwrap();
    fs::create_dir(path.with_extension("new")).unwrap();
    pointer.write("second").unwrap();
    assert_eq!(pointer.read().unwrap().as_deref(), Some("second"));
    assert_eq!(
        std::io::read_to_string(&mut before).unwrap(),
        "a first name that is long"
    );
    assert_eq!(bits(&path), 0o600);
    let left = fs::read_dir(home.places().directory()).unwrap().count();
    assert_eq!(left, 1);
}

/// The vault then counts as lost, and nothing is made in its place.
#[test]
fn a_file_that_holds_no_name_names_none() {
    let home = Home::new();
    let pointer = VaultPointer::new(home.places());
    for content in [vec![0xff], Vec::new(), vec![b'a'; 1 << 20]] {
        pointer.write("name").unwrap();
        assert_eq!(pointer.read().unwrap().as_deref(), Some("name"));
        fs::write(home.places().vault_pointer(), &content).unwrap();
        assert_eq!(pointer.read().unwrap(), None, "{} bytes", content.len());
    }
}
