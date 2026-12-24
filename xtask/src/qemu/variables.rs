//! The keys of a firmware with Secure Boot, written into its variables before it starts.
//!
//! A computer comes with keys that its maker has put there. The firmware of a virtual
//! machine comes without: only some packages of it have a file with keys, each other
//! ones. So the runner puts the certificate of the scenarios (`tests/secure-boot`) into
//! the file with the variables of a new machine, the way the firmware does when somebody
//! has gone through its setup. That needs three variables: PK, whose owner may change the
//! second one, KEK, whose owners may change the third, and db, with what is accepted.
//!
//! The file is what the chip on the board of a computer holds. It begins with the header
//! of a firmware volume, behind which is the store of the variables. One variable lies
//! behind the other, each with a header, its name and its contents, and what has never
//! been written is FFh. The names of the fields are those of EDK II
//! (`MdeModulePkg/Include/Guid/VariableFormat.h`).

use crate::Result;
use crate::image::Guid;

/// The signature of the header of a firmware volume, and where it stands.
const VOLUME: (usize, &[u8]) = (40, b"_FVH");
/// Where that header says how long it is.
const VOLUME_HEADER_BYTES: usize = 48;
/// `VARIABLE_STORE_HEADER`: whose format it is, how long the store is, that it is
/// formatted and that it is in order.
const STORE_HEADER_BYTES: usize = 28;
const AUTHENTICATED_VARIABLES: Guid = Guid(0xAAF3_2C78, 0x947B, 0x439A, [0xA1, 0x80, 0x2E, 0x14, 0x4E, 0xC3, 0x77, 0x92]);
const STORE_FORMATTED: u8 = 0x5A;
const STORE_HEALTHY: u8 = 0xFE;
/// `AUTHENTICATED_VARIABLE_HEADER`: this begins one, and this says that it is written
/// whole. Each begins at a multiple of four bytes.
const START: [u8; 2] = [0xAA, 0x55];
const ADDED: u8 = 0x3F;
/// It stays when the computer is switched off, it can be read before and after the start
/// of a system, and it changes only for whoever has signed the change.
const ATTRIBUTES: u32 = 0x27;
/// When the change was signed, for the firmware to refuse an older one: the moment the
/// scenarios begin (`option clock`) or any before it. The fields of `EFI_TIME`.
const CHANGED: [u8; 16] = [0xE8, 0x07, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// `EFI_GLOBAL_VARIABLE` and `EFI_IMAGE_SECURITY_DATABASE_GUID`, to which the names belong.
const GLOBAL: Guid = Guid(0x8BE4_DF61, 0x93CA, 0x11D2, [0xAA, 0x0D, 0x00, 0xE0, 0x98, 0x03, 0x2B, 0x8C]);
const DATABASE: Guid = Guid(0xD719_B2CB, 0x3D3A, 0x4596, [0xA3, 0xBC, 0xDA, 0xD0, 0x0E, 0x67, 0x65, 0x6F]);
/// `EFI_CERT_X509_GUID`: a list of certificates.
const CERTIFICATES: Guid = Guid(0xA5C0_59A1, 0x94E4, 0x4AA7, [0x87, 0xB5, 0xAB, 0x15, 0x5C, 0x2B, 0xF0, 0x72]);
/// Who has put a certificate there, by which the setup of a firmware tells the entries
/// apart: the runner.
const OWNER: Guid = Guid(0xDFF0_5E54, 0x5EC5, 0x4B00, [0x80, 0x07, 0xDF, 0xF0, 0x5E, 0x57, 0x4E, 0x57]);

/// Puts `certificate` into the variables of a firmware that has never been started, as
/// each of the three keys. From then on it starts what is signed with the key to it, and
/// nothing else.
pub fn enroll(variables: &mut [u8], certificate: &[u8]) -> Result<()> {
    let store = store_in(variables).ok_or("the file with the variables of the firmware has another form than this tool knows")?;
    let keys = signature_list(certificate);
    let mut added = Vec::new();
    for (vendor, name) in [(GLOBAL, "PK"), (GLOBAL, "KEK"), (DATABASE, "db")] {
        added.extend(variable(vendor, name, &keys));
        added.resize(added.len().next_multiple_of(4), 0xFF);
    }
    let place = store.get_mut(..added.len()).ok_or("the variables of the firmware have no room for the keys")?;
    if place.iter().any(|&byte| byte != 0xFF) {
        return Err("the firmware has variables already".into());
    }
    place.copy_from_slice(&added);
    Ok(())
}

/// The part of the file that the variables are in.
fn store_in(file: &mut [u8]) -> Option<&mut [u8]> {
    let (at, signature) = VOLUME;
    if !file.get(at..)?.starts_with(signature) {
        return None;
    }
    let start = u16::from_le_bytes(file.get(VOLUME_HEADER_BYTES..)?.first_chunk().copied()?);
    let store = file.get_mut(usize::from(start)..)?;
    let header: &[u8; STORE_HEADER_BYTES] = store.first_chunk()?;
    let length = u32::from_le_bytes(header[16..].first_chunk().copied()?) as usize;
    let is_known = header.starts_with(&AUTHENTICATED_VARIABLES.to_disk()) && header[20..22] == [STORE_FORMATTED, STORE_HEALTHY];
    if !is_known {
        return None;
    }
    store.get_mut(STORE_HEADER_BYTES..length)
}

/// One variable with its header.
fn variable(vendor: Guid, name: &str, contents: &[u8]) -> Vec<u8> {
    let name: Vec<u8> = name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    let mut variable = Vec::from(START);
    variable.extend([ADDED, 0]);
    variable.extend(ATTRIBUTES.to_le_bytes());
    // How often it has changed, which only an older kind of variables counts, the time of
    // the change, and the number of a key, which only those have as well.
    variable.extend(0u64.to_le_bytes());
    variable.extend(CHANGED);
    variable.extend(0u32.to_le_bytes());
    variable.extend((name.len() as u32).to_le_bytes());
    variable.extend((contents.len() as u32).to_le_bytes());
    variable.extend(vendor.to_disk());
    [variable, name, contents.into()].concat()
}

/// `EFI_SIGNATURE_LIST` with one certificate.
fn signature_list(certificate: &[u8]) -> Vec<u8> {
    const HEADER_BYTES: u32 = 28;
    let entry = 16 + certificate.len() as u32;
    let mut list = Vec::from(CERTIFICATES.to_disk());
    for field in [HEADER_BYTES + entry, 0, entry] {
        list.extend(field.to_le_bytes());
    }
    list.extend(OWNER.to_disk());
    list.extend(certificate);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADERS: usize = 72 + STORE_HEADER_BYTES;

    /// A file with an empty store of `bytes` bytes.
    fn empty(bytes: usize) -> Vec<u8> {
        let mut file = vec![0; 72];
        file[40..44].copy_from_slice(b"_FVH");
        file[48] = 72;
        file.extend(AUTHENTICATED_VARIABLES.to_disk());
        file.extend(((STORE_HEADER_BYTES + bytes) as u32).to_le_bytes());
        file.extend([STORE_FORMATTED, STORE_HEALTHY, 0, 0, 0, 0, 0, 0]);
        file.resize(HEADERS + bytes + 100, 0xFF);
        file
    }

    #[test]
    fn the_three_keys_lie_one_behind_the_other() {
        let mut file = empty(1024);
        enroll(&mut file, b"a certificate").unwrap();
        // 60 bytes of header, the name with its end, and the list of 28 + 16 + 13 bytes.
        let mut at = HEADERS;
        for (name, vendor) in [("P\0K\0\0\0", GLOBAL), ("K\0E\0K\0\0\0", GLOBAL), ("d\0b\0\0\0", DATABASE)] {
            let variable = &file[at..];
            assert_eq!(variable[..8], [0xAA, 0x55, 0x3F, 0, 0x27, 0, 0, 0]);
            assert_eq!(variable[36..44], [name.len() as u8, 0, 0, 0, 57, 0, 0, 0]);
            assert_eq!(variable[44..60], vendor.to_disk());
            assert!(variable[60..].starts_with(name.as_bytes()));
            let list = &variable[60 + name.len()..][..57];
            assert_eq!(list[..16], CERTIFICATES.to_disk());
            assert_eq!(list[16..28], [57, 0, 0, 0, 0, 0, 0, 0, 29, 0, 0, 0]);
            assert_eq!(list[44..], *b"a certificate");
            at = (at + 60 + name.len() + 57).next_multiple_of(4);
        }
        assert!(file[at..].iter().all(|&byte| byte == 0xFF));
        assert!(enroll(&mut file, b"a certificate").unwrap_err().to_string().contains("already"));
    }

    #[test]
    fn a_file_of_another_form_is_not_written_to() {
        assert!(enroll(&mut empty(200), b"a certificate").unwrap_err().to_string().contains("no room"));
        for (at, byte) in [(40, b'x'), (49, 0xFF), (72, 0), (92, 0), (93, 0), (90, 0xFF)] {
            let mut file = empty(1024);
            file[at] = byte;
            let before = file.clone();
            assert!(enroll(&mut file, b"a certificate").unwrap_err().to_string().contains("another form"), "{at}");
            assert!(file == before);
        }
        for length in 0..HEADERS {
            assert!(enroll(&mut empty(0)[..length], b"").is_err());
        }
    }
}
