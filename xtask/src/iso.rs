//! The live medium: a bootable ISO 9660 image.
//!
//! The image is written by hand, because it needs very little of the format.
//! Its sectors are 2048 bytes long:
//!
//! ```text
//! sector  0..16   system area: unused by ISO 9660; holds a partition table
//!                 for when the image is written to a USB stick (see below)
//! sector 16       primary volume descriptor
//! sector 17       boot record ("El Torito"), which points to the boot catalog
//! sector 18       end of the volume descriptors
//! sector 19, 20   path table, once in each byte order
//! sector 21       root directory
//! sector 22       BOOT.CAT: the boot catalog, with one entry, for UEFI
//! sector 23       README.TXT
//! sector 24...    EFIBOOT.IMG: the boot volume (FAT32), up to the end
//! ```
//!
//! UEFI firmware does not read the ISO 9660 file system. It follows the boot
//! record to the boot catalog, treats the image named there as a FAT volume
//! and starts `\EFI\BOOT\BOOTX64.EFI` from it: the kernel. The kernel then
//! asks the firmware for `\DUFFOS\LIVE.IMG` from the same volume (see
//! `image.rs`). The directory only exists so that other systems show what
//! is on the disc.
//!
//! The same file is also a disk image: its first sector holds a partition
//! table that describes the boot volume as an EFI system partition. Written
//! to a USB stick as it is, it starts the same way.

use std::fs;
use std::io::Write;
use std::path::Path;

use crate::Result;

/// Bytes per sector of an ISO 9660 volume.
pub const ISO_SECTOR: u64 = 2048;
/// Bytes per sector as partition tables count them.
const DISK_SECTOR: u64 = 512;

const PRIMARY_DESCRIPTOR_SECTOR: u64 = 16;
const BOOT_RECORD_SECTOR: u64 = 17;
const TERMINATOR_SECTOR: u64 = 18;
const PATH_TABLE_L_SECTOR: u64 = 19;
const PATH_TABLE_M_SECTOR: u64 = 20;
const ROOT_DIRECTORY_SECTOR: u64 = 21;
const BOOT_CATALOG_SECTOR: u64 = 22;
const README_SECTOR: u64 = 23;
/// First sector of the boot volume. It is the last thing on the disc, which
/// is what lets the boot catalog leave its size open.
pub const BOOT_VOLUME_SECTOR: u64 = 24;

/// The path table has one entry, for the root directory.
const PATH_TABLE_BYTES: u32 = 10;

/// What `README.TXT` on the disc says, which is something else if the kernel is signed
/// for Secure Boot with the key of `signer`. Lines end the way every system shows them
/// properly.
fn readme(signer: Option<&str>) -> String {
    let secure_boot = match signer {
        None => "Secure Boot has to be off: nobody has signed this kernel. The document\r\n\
                 docs/SECURE-BOOT.md of DuffOS says how to sign it with your own key.\r\n"
            .into(),
        Some(signer) => format!(
            "Secure Boot can stay on if the owner of the computer has given the\r\n\
             firmware the certificate EFI\\DUFFOS\\duffos.cer. The key that has\r\n\
             signed the kernel is none of Microsoft and none of the maker of a\r\n\
             computer. Its name:\r\n\
             \"{signer}\"\r\n\
             The document docs/SECURE-BOOT.md of DuffOS says how that is done.\r\n"
        ),
    };
    format!(
        "DuffOS {}\r\n\
         \r\n\
         This disc starts DuffOS on a computer or a virtual machine with UEFI\r\n\
         firmware (x86_64). DuffOS then runs from memory: the files it shows are\r\n\
         a copy of the ones on this disc, and what is changed is lost when the\r\n\
         computer is switched off or restarted.\r\n\
         \r\n\
         {secure_boot}\
         \r\n\
         It needs 128 MiB of memory or more, and a keyboard and a mouse that\r\n\
         are PS/2 devices or USB devices in sockets of the computer itself.\r\n\
         \r\n\
         The system itself is in EFIBOOT.IMG, a FAT32 volume with the kernel\r\n\
         (EFI\\BOOT\\BOOTX64.EFI) and a small disk image (DUFFOS\\LIVE.IMG).\r\n",
        env!("CARGO_PKG_VERSION")
    )
}

/// A 32-bit number in both byte orders, as ISO 9660 stores most of them.
fn both_u32(value: u32) -> [u8; 8] {
    let mut out = [0u8; 8];
    out[..4].copy_from_slice(&value.to_le_bytes());
    out[4..].copy_from_slice(&value.to_be_bytes());
    out
}

/// A 16-bit number in both byte orders.
fn both_u16(value: u16) -> [u8; 4] {
    let mut out = [0u8; 4];
    out[..2].copy_from_slice(&value.to_le_bytes());
    out[2..].copy_from_slice(&value.to_be_bytes());
    out
}

/// Fills a text field: the text, then spaces.
fn fill_text(field: &mut [u8], text: &str) {
    field.fill(b' ');
    field[..text.len()].copy_from_slice(text.as_bytes());
}

/// A directory record: where a file or a folder is and how long it is.
/// The recording date stays zero, which stands for "not specified".
fn directory_record(identifier: &[u8], sector: u64, bytes: u64, is_directory: bool) -> Vec<u8> {
    // Records have an even length.
    let length = 33 + identifier.len() + (identifier.len() + 1) % 2;
    let mut record = vec![0u8; length];
    record[0] = length as u8;
    record[2..10].copy_from_slice(&both_u32(sector as u32));
    record[10..18].copy_from_slice(&both_u32(bytes as u32));
    record[25] = if is_directory { 0x02 } else { 0x00 };
    record[28..32].copy_from_slice(&both_u16(1)); // volume sequence number
    record[32] = identifier.len() as u8;
    record[33..33 + identifier.len()].copy_from_slice(identifier);
    record
}

/// The start of every volume descriptor: its type, the standard identifier
/// and the version.
fn descriptor(kind: u8) -> Vec<u8> {
    let mut sector = vec![0u8; ISO_SECTOR as usize];
    sector[0] = kind;
    sector[1..6].copy_from_slice(b"CD001");
    sector[6] = 1;
    sector
}

fn primary_volume_descriptor(total_sectors: u64) -> Vec<u8> {
    let mut sector = descriptor(1);
    fill_text(&mut sector[8..40], ""); // system identifier
    fill_text(&mut sector[40..72], "DUFFOS"); // volume identifier
    sector[80..88].copy_from_slice(&both_u32(total_sectors as u32));
    sector[120..124].copy_from_slice(&both_u16(1)); // volume set size
    sector[124..128].copy_from_slice(&both_u16(1)); // volume sequence number
    sector[128..132].copy_from_slice(&both_u16(ISO_SECTOR as u16));
    sector[132..140].copy_from_slice(&both_u32(PATH_TABLE_BYTES));
    sector[140..144].copy_from_slice(&(PATH_TABLE_L_SECTOR as u32).to_le_bytes());
    sector[148..152].copy_from_slice(&(PATH_TABLE_M_SECTOR as u32).to_be_bytes());
    sector[156..190].copy_from_slice(&directory_record(&[0], ROOT_DIRECTORY_SECTOR, ISO_SECTOR, true));
    fill_text(&mut sector[190..318], ""); // volume set identifier
    fill_text(&mut sector[318..446], ""); // publisher
    fill_text(&mut sector[446..574], ""); // data preparer
    fill_text(&mut sector[574..702], "DUFFOS XTASK"); // application
    fill_text(&mut sector[702..739], ""); // copyright file
    fill_text(&mut sector[739..776], ""); // abstract file
    fill_text(&mut sector[776..813], ""); // bibliographic file
    // Creation, modification, expiration and effective date: sixteen digits
    // and a time zone. All zero stands for "not specified".
    for date in [813, 830, 847, 864] {
        sector[date..date + 16].fill(b'0');
    }
    sector[881] = 1; // file structure version
    sector
}

/// The boot record of the "El Torito" specification: it says where the boot
/// catalog is.
fn boot_record() -> Vec<u8> {
    let mut sector = descriptor(0);
    let system = b"EL TORITO SPECIFICATION";
    sector[7..7 + system.len()].copy_from_slice(system);
    sector[71..75].copy_from_slice(&(BOOT_CATALOG_SECTOR as u32).to_le_bytes());
    sector
}

/// The path table: a list of all folders, of which there is only the root.
fn path_table(big_endian: bool) -> Vec<u8> {
    let mut table = vec![0u8; ISO_SECTOR as usize];
    table[0] = 1; // length of the identifier
    let sector = ROOT_DIRECTORY_SECTOR as u32;
    table[2..6].copy_from_slice(&if big_endian { sector.to_be_bytes() } else { sector.to_le_bytes() });
    table[6..8].copy_from_slice(&if big_endian { 1u16.to_be_bytes() } else { 1u16.to_le_bytes() }); // parent
    // The identifier of the root is a zero byte, followed by one of padding.
    table
}

fn root_directory(readme_bytes: u64, boot_volume_bytes: u64) -> Vec<u8> {
    let mut sector = vec![0u8; ISO_SECTOR as usize];
    let records = [
        // The folder itself and the one above it, which for the root is
        // the root again.
        directory_record(&[0], ROOT_DIRECTORY_SECTOR, ISO_SECTOR, true),
        directory_record(&[1], ROOT_DIRECTORY_SECTOR, ISO_SECTOR, true),
        // Files, in the order of their names.
        directory_record(b"BOOT.CAT;1", BOOT_CATALOG_SECTOR, ISO_SECTOR, false),
        directory_record(b"EFIBOOT.IMG;1", BOOT_VOLUME_SECTOR, boot_volume_bytes, false),
        directory_record(b"README.TXT;1", README_SECTOR, readme_bytes, false),
    ];
    let mut offset = 0;
    for record in records {
        sector[offset..offset + record.len()].copy_from_slice(&record);
        offset += record.len();
    }
    sector
}

/// The boot catalog: a validation entry that names the platform, and the
/// entry of the one boot image.
fn boot_catalog() -> Vec<u8> {
    let mut catalog = vec![0u8; ISO_SECTOR as usize];
    catalog[0] = 1; // validation entry
    catalog[1] = 0xEF; // platform: EFI
    catalog[4..10].copy_from_slice(b"DUFFOS"); // who made the disc
    catalog[30] = 0x55;
    catalog[31] = 0xAA;
    // The sixteen words of the entry add up to zero.
    let sum = catalog[..32]
        .chunks(2)
        .map(|word| u16::from_le_bytes([word[0], word[1]]))
        .fold(0u16, u16::wrapping_add);
    catalog[28..30].copy_from_slice(&sum.wrapping_neg().to_le_bytes());

    let entry = &mut catalog[32..64];
    entry[0] = 0x88; // bootable
    entry[1] = 0; // no emulation of a floppy or a hard disk
    // The sector count (bytes 6 and 7) stays zero. UEFI defines that as "the
    // volume reaches to the end of the disc", and a count of this volume's
    // size would not fit into the field anyway.
    entry[8..12].copy_from_slice(&(BOOT_VOLUME_SECTOR as u32).to_le_bytes());
    catalog
}

/// The partition table for the first sector, for when the image is used as
/// a disk: one entry, an EFI system partition, for the boot volume.
fn partition_table(boot_volume_bytes: u64) -> [u8; DISK_SECTOR as usize] {
    let mut table = [0u8; DISK_SECTOR as usize];
    let entry = &mut table[446..462];
    // Start and end as cylinder, head and sector: beyond what these can say.
    entry[1..4].copy_from_slice(&[0xFE, 0xFF, 0xFF]);
    entry[4] = 0xEF; // EFI system partition
    entry[5..8].copy_from_slice(&[0xFE, 0xFF, 0xFF]);
    let first = (BOOT_VOLUME_SECTOR * ISO_SECTOR / DISK_SECTOR) as u32;
    entry[8..12].copy_from_slice(&first.to_le_bytes());
    entry[12..16].copy_from_slice(&((boot_volume_bytes / DISK_SECTOR) as u32).to_le_bytes());
    table[510] = 0x55;
    table[511] = 0xAA;
    table
}

/// Puts the ISO image together, in memory. `boot_volume` is the FAT volume
/// the firmware starts the kernel from.
fn build(boot_volume: &[u8], readme: &[u8]) -> Result<Vec<u8>> {
    let volume_bytes = boot_volume.len() as u64;
    if volume_bytes == 0 || !volume_bytes.is_multiple_of(ISO_SECTOR) {
        return Err("the boot volume is not a whole number of ISO sectors".into());
    }
    if readme.len() as u64 > ISO_SECTOR {
        return Err("README.TXT does not fit into its sector".into());
    }
    let total_sectors = BOOT_VOLUME_SECTOR + volume_bytes / ISO_SECTOR;
    if total_sectors * ISO_SECTOR / DISK_SECTOR > u32::MAX as u64 {
        return Err("the boot volume is too large for an ISO image".into());
    }

    let mut image = vec![0u8; (total_sectors * ISO_SECTOR) as usize];
    let mut put = |sector: u64, bytes: &[u8]| {
        let start = (sector * ISO_SECTOR) as usize;
        image[start..start + bytes.len()].copy_from_slice(bytes);
    };
    put(0, &partition_table(volume_bytes));
    put(PRIMARY_DESCRIPTOR_SECTOR, &primary_volume_descriptor(total_sectors));
    put(BOOT_RECORD_SECTOR, &boot_record());
    put(TERMINATOR_SECTOR, &descriptor(255));
    put(PATH_TABLE_L_SECTOR, &path_table(false));
    put(PATH_TABLE_M_SECTOR, &path_table(true));
    put(ROOT_DIRECTORY_SECTOR, &root_directory(readme.len() as u64, volume_bytes));
    put(BOOT_CATALOG_SECTOR, &boot_catalog());
    put(README_SECTOR, readme);
    put(BOOT_VOLUME_SECTOR, boot_volume);
    Ok(image)
}

/// Writes the ISO image for the boot volume `boot_volume` to `out`, whose kernel is signed
/// with the key of `signer`.
pub fn build_iso(boot_volume: &[u8], signer: Option<&str>, out: &Path) -> Result<()> {
    let image = build(boot_volume, readme(signer).as_bytes())?;
    let mut file = fs::File::create(out)?;
    file.write_all(&image)?;
    file.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sector(image: &[u8], number: u64) -> &[u8] {
        &image[(number * ISO_SECTOR) as usize..((number + 1) * ISO_SECTOR) as usize]
    }

    fn le32(bytes: &[u8]) -> u32 {
        u32::from_le_bytes(bytes[..4].try_into().unwrap())
    }

    fn be32(bytes: &[u8]) -> u32 {
        u32::from_be_bytes(bytes[..4].try_into().unwrap())
    }

    /// A stand-in for the boot volume: three sectors that can be told apart.
    fn volume() -> Vec<u8> {
        (0..3 * ISO_SECTOR).map(|index| (index / ISO_SECTOR) as u8 + 0x41).collect()
    }

    #[test]
    fn numbers_are_stored_in_both_byte_orders() {
        assert_eq!(both_u32(0x1122_3344), [0x44, 0x33, 0x22, 0x11, 0x11, 0x22, 0x33, 0x44]);
        assert_eq!(both_u16(0x0800), [0x00, 0x08, 0x08, 0x00]);
    }

    #[test]
    fn directory_records_have_an_even_length() {
        let dot = directory_record(&[0], 21, 2048, true);
        assert_eq!((dot.len(), dot[0], dot[25], dot[32]), (34, 34, 2, 1));
        let file = directory_record(b"README.TXT;1", 23, 100, false);
        assert_eq!((file.len(), file[25], file[32]), (46, 0, 12));
        assert_eq!(&file[33..45], b"README.TXT;1");
        let odd = directory_record(b"EFIBOOT.IMG;1", 24, 6144, false);
        assert_eq!(odd.len(), 46);
        assert_eq!((le32(&odd[2..]), be32(&odd[6..]), le32(&odd[10..]), be32(&odd[14..])), (24, 24, 6144, 6144));
    }

    #[test]
    fn the_words_of_the_validation_entry_add_up_to_zero() {
        let catalog = boot_catalog();
        let sum = catalog[..32]
            .chunks(2)
            .map(|word| u16::from_le_bytes([word[0], word[1]]))
            .fold(0u16, u16::wrapping_add);
        assert_eq!(sum, 0);
        assert_eq!((catalog[0], catalog[1], catalog[30], catalog[31]), (1, 0xEF, 0x55, 0xAA));
    }

    #[test]
    fn firmware_finds_the_boot_volume() {
        let image = build(&volume(), b"hello").unwrap();
        assert_eq!(image.len() as u64, (BOOT_VOLUME_SECTOR + 3) * ISO_SECTOR);

        // The volume descriptors, in the order firmware reads them.
        let primary = sector(&image, 16);
        assert_eq!((primary[0], &primary[1..6], primary[6]), (1, &b"CD001"[..], 1));
        assert_eq!(le32(&primary[80..]) as u64, BOOT_VOLUME_SECTOR + 3);
        assert_eq!(be32(&primary[84..]) as u64, BOOT_VOLUME_SECTOR + 3);
        assert_eq!(u16::from_le_bytes([primary[128], primary[129]]), 2048);
        assert_eq!(&primary[40..46], b"DUFFOS");
        let record = sector(&image, 17);
        assert_eq!((record[0], &record[1..6]), (0, &b"CD001"[..]));
        assert_eq!(&record[7..30], b"EL TORITO SPECIFICATION");
        assert!(record[30..71].iter().all(|&byte| byte == 0));
        assert_eq!((sector(&image, 18)[0], &sector(&image, 18)[1..6]), (255, &b"CD001"[..]));

        // The boot record leads to the catalog, and the catalog to the volume.
        let catalog = sector(&image, le32(&record[71..]) as u64);
        assert_eq!((catalog[32], catalog[33]), (0x88, 0));
        assert_eq!(u16::from_le_bytes([catalog[38], catalog[39]]), 0);
        let start = le32(&catalog[40..]) as u64;
        assert_eq!(sector(&image, start), &volume()[..ISO_SECTOR as usize]);
        assert_eq!(*image.last().unwrap(), 0x43);
    }

    #[test]
    fn the_directory_lists_the_files_where_they_are() {
        let image = build(&volume(), b"hello").unwrap();
        let primary = sector(&image, 16);
        let root = sector(&image, le32(&primary[158..]) as u64);
        let mut files = Vec::new();
        let mut offset = 0;
        while root[offset] != 0 {
            let record = &root[offset..offset + root[offset] as usize];
            let name = &record[33..33 + record[32] as usize];
            files.push((name.to_vec(), le32(&record[2..]), le32(&record[10..]), record[25]));
            offset += record.len();
        }
        assert_eq!(
            files,
            [
                (vec![0], 21, 2048, 2),
                (vec![1], 21, 2048, 2),
                (b"BOOT.CAT;1".to_vec(), 22, 2048, 0),
                (b"EFIBOOT.IMG;1".to_vec(), 24, 6144, 0),
                (b"README.TXT;1".to_vec(), 23, 5, 0),
            ]
        );
        assert_eq!(&sector(&image, 23)[..5], b"hello");
        // Both path tables name the root directory.
        assert_eq!(le32(&sector(&image, le32(&primary[140..]) as u64)[2..]), 21);
        assert_eq!(be32(&sector(&image, be32(&primary[148..]) as u64)[2..]), 21);
    }

    #[test]
    fn the_partition_table_describes_the_boot_volume() {
        let image = build(&volume(), b"hello").unwrap();
        assert_eq!((image[510], image[511]), (0x55, 0xAA));
        let entry = &image[446..462];
        assert_eq!(entry[4], 0xEF);
        let first = le32(&entry[8..]) as usize * 512;
        let length = le32(&entry[12..]) as usize * 512;
        assert_eq!(&image[first..first + length], &volume()[..]);
        assert!(image[462..510].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn a_volume_that_does_not_fill_its_sectors_is_refused() {
        assert!(build(&[0u8; 1000], b"").is_err());
        assert!(build(&[], b"").is_err());
        assert!(build(&volume(), &[b'x'; 3000]).is_err());
    }

    #[test]
    fn the_readme_fits_and_names_the_version() {
        for signer in [None, Some("Anna's key for Secure Boot, which has a name as long as one can be")] {
            let text = readme(signer);
            assert!(text.len() as u64 <= ISO_SECTOR);
            assert!(text.starts_with(concat!("DuffOS ", env!("CARGO_PKG_VERSION"), "\r\n")));
            assert!(text.lines().all(|line| line.len() <= 72), "{text}");
            assert!(text.contains("EFI\\BOOT\\BOOTX64.EFI"));
            assert_eq!(text.contains("nobody has signed this kernel"), signer.is_none());
            assert!(signer.is_none_or(|signer| text.contains(signer)));
        }
    }
}
