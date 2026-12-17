use zeroize::Zeroizing;

use super::*;
use crate::model::CapturedStream;

#[test]
fn an_output_is_read_with_its_own_key_until_all_are_forgotten() {
    let store = FakeOutputStore::default();
    let [key, other] = [1, 2].map(|byte| OutputKey::from_bytes([byte; 32]));
    let run = RunId::from_bytes([1; 8]);
    let output = ProgramOutput {
        stdout: CapturedStream {
            bytes: Zeroizing::new(b"done".to_vec()),
            ..CapturedStream::default()
        },
        ..ProgramOutput::default()
    };
    store.keep(run, &key, &output).unwrap();
    assert_eq!(store.read(run, &key).unwrap(), output);
    assert!(matches!(
        store.read(run, &other),
        Err(OutputStoreError::Unreadable)
    ));
    assert!(matches!(
        store.read(RunId::from_bytes([2; 8]), &key),
        Err(OutputStoreError::Absent)
    ));
    store.forget_all().unwrap();
    assert!(matches!(
        store.read(run, &key),
        Err(OutputStoreError::Absent)
    ));
}
