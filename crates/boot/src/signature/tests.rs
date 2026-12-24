use super::*;

/// A small program, the same signed by `sbsign`, and the certificate that belongs to
/// the key (see `make.sh` beside them).
const PLAIN: &[u8] = include_bytes!("../../../../tests/secure-boot/small.efi");
const SIGNED: &[u8] = include_bytes!("../../../../tests/secure-boot/small-signed.efi");
const CERTIFICATE_OF_THE_TEST: &[u8] = include_bytes!("../../../../tests/secure-boot/test.cer");

fn signer_of_file(file: &[u8]) -> Option<Signer> {
    // A disk gives out as much as it likes at once.
    let read = |at: u64, into: &mut [u8]| -> Result<usize, ()> {
        let rest = file.get(at as usize..).unwrap_or_default();
        let count = rest.len().min(into.len()).min(1000);
        into[..count].copy_from_slice(&rest[..count]);
        Ok(count)
    };
    signer(read).unwrap()
}

#[test]
fn whoever_has_signed_a_program_is_found() {
    assert_eq!(signer_of_file(PLAIN), None);
    let signer = signer_of_file(SIGNED).unwrap();
    assert_eq!((signer_in(PLAIN), signer_in(SIGNED).as_ref()), (None, Some(&signer)));
    assert_eq!(signer.name.as_deref(), Some("DuffOS TEST KEY, everybody has it"));
    assert_eq!(signer.certificate, CERTIFICATE_OF_THE_TEST);
}

#[test]
fn the_parts_of_a_program_take_all_of_it() {
    let parts = Parts::of(PLAIN).unwrap();
    assert!(parts.signatures.is_empty());
    let mut at = parts.headers;
    for section in &parts.sections {
        assert_eq!(section.start, at);
        at = section.end;
    }
    assert_eq!(at, PLAIN.len());
    // Whoever signs changes nothing but the entry and the checksum, and adds to the end.
    let signed = Parts::of(SIGNED).unwrap();
    assert_eq!(signed.signatures, PLAIN.len() as u64..SIGNED.len() as u64);
    assert_eq!(Parts { signatures: 0..0, ..signed.clone() }, parts);
    let changed = |at: &usize| PLAIN[*at] != SIGNED[*at];
    let uncovered = |at: &usize| {
        (parts.checksum..parts.checksum + 4).contains(at) || (parts.entry..parts.entry + 8).contains(at)
    };
    assert!((0..PLAIN.len()).filter(changed).all(|at| uncovered(&at)));
}

#[test]
fn a_certificate_says_whose_it_is() {
    let about = About::read(CERTIFICATE_OF_THE_TEST).unwrap();
    assert_eq!(about.name().as_deref(), Some("DuffOS TEST KEY, everybody has it"));
    // Nobody vouches for this one.
    assert_eq!(about.issuer, about.subject);
    assert!(about.key.len() > 256 && about.number.len() > 8);
    assert_eq!(About::read(PLAIN), None);
    assert_eq!(About::read(&CERTIFICATE_OF_THE_TEST[..200]), None);
}

#[test]
fn a_name_is_shown_on_one_line() {
    let name = |text: &str| {
        let element = |mark: u8, contents: &[u8]| [&[mark, contents.len() as u8], contents].concat();
        let entry = |object: [u8; 3]| {
            let pair = [element(OBJECT, &object), element(0x0C, text.as_bytes())].concat();
            element(SET, &element(SEQUENCE, &pair))
        };
        // The country comes first.
        name_in(&[entry([0x55, 0x04, 0x06]), entry([0x55, 0x04, 0x03])].concat())
    };
    assert_eq!(name("Anna's key").as_deref(), Some("Anna's key"));
    assert_eq!(name("one\nline\u{85} ").as_deref(), Some("one line"));
    assert_eq!(name("\n "), None);
}

/// What is read can be anything: there is always an answer, and never an end of the
/// program.
#[test]
fn a_damaged_program_is_read_to_its_end() {
    for length in 0..SIGNED.len() {
        assert!(signer_of_file(&SIGNED[..length]).is_none(), "{length}");
    }
    let mut other = Vec::from(SIGNED);
    let headers = Parts::of(SIGNED).unwrap().sections[0].start;
    for at in (0..headers).chain(PLAIN.len()..SIGNED.len()) {
        for change in [0x01, 0x80, 0xFF] {
            other[at] ^= change;
            if let Some(found) = signer_of_file(&other) {
                assert!(found.certificate.len() < SIGNED.len(), "{at}");
            }
            other[at] = SIGNED[at];
        }
    }
}
