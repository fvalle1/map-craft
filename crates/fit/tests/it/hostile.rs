use super::fixture;
#[test]
fn damaged_inputs_preserve_complete_messages() {
    let bytes = fixture::file(4);
    for i in 0..bytes.len() {
        let _ = fit::read(&bytes[..i]);
        for mask in [1, 128, 255] {
            let mut altered = bytes.clone();
            altered[i] ^= mask;
            let _ = fit::read(&altered);
        }
    }
    let mut bad_header = bytes.clone();
    bad_header[12] ^= 1;
    let recovered = fit::read(&bad_header).unwrap();
    assert_eq!(recovered.damage, Some(fit::Error::Checksum));
    assert_eq!(recovered.records.len(), 4);
    let mut bad = bytes.clone();
    *bad.last_mut().unwrap() ^= 1;
    let f = fit::read(&bad).unwrap();
    assert_eq!(f.damage, Some(fit::Error::Checksum));
    assert_eq!(f.records.len(), 4);
    let partial = fit::read(&bytes[..bytes.len() - 30]).unwrap();
    assert!(partial.damage.is_some());
    assert!(!partial.records.is_empty());
    let mut oversized = bytes;
    oversized[21] = 255;
    assert!(fit::read(&oversized).is_err());
}
