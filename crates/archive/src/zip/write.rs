//! Writing a ZIP archive.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_fs::Timestamp;
use duffos_fs::crc::Crc32;

use super::read::find_data;
use super::*;
use crate::deflate::Deflater;
use crate::{ArchiveError, Bytes, Entry, Held, Method, PIECE_BYTES, Stop, read_exactly};

/// A file that is said to be longer than this gets numbers of 64 bits. It is
/// not quite what 32 bits can say, because packing can make it a little longer.
const LONG_FILE_BYTES: u64 = 0xFFF0_0000;

/// What the directory will say about something that was written.
struct Written {
    /// With a `/` at the end for a folder.
    name: String,
    system: u8,
    attributes: u32,
    flags: u16,
    method: u16,
    time: (u16, u16),
    crc: u32,
    size: u64,
    packed: u64,
    from: u64,
}

/// Makes a ZIP archive, from its first byte to its last.
///
/// `out` gets the bytes one behind the other and is never asked to go back: so
/// what a file came to stands behind it, and not in its head.
pub struct Writer<'a> {
    out: &'a mut dyn FnMut(&[u8]) -> Result<(), Stop>,
    /// The bytes that `out` has got. The tests begin with more than none.
    pub(super) at: u64,
    written: Vec<Written>,
    held: Held,
    deflater: Deflater,
    buffer: Vec<u8>,
}

impl<'a> Writer<'a> {
    pub fn new(out: &'a mut dyn FnMut(&[u8]) -> Result<(), Stop>) -> Self {
        Self { out, at: 0, written: Vec::new(), held: Held::default(), deflater: Deflater::new(), buffer: vec![0; PIECE_BYTES] }
    }

    fn put(&mut self, data: &[u8]) -> Result<(), ArchiveError> {
        (self.out)(data)?;
        self.at += data.len() as u64;
        Ok(())
    }

    /// The head in front of something, and its name. `wide` gives it numbers
    /// of 64 bits.
    fn put_head(&mut self, thing: &Written, wide: bool) -> Result<(), ArchiveError> {
        // Numbers that stand behind the file are zero here, and those of 32
        // bits say only that there are others.
        let behind = thing.flags & DESCRIBED_BEHIND != 0;
        let (size, packed) = if behind { (0, 0) } else { (thing.size, thing.packed) };
        let short = |number: u64| if wide { SEE_64 } else { number as u32 };
        let mut head = Vec::with_capacity(LOCAL_BYTES + thing.name.len() + 20);
        head.extend(LOCAL.to_le_bytes());
        head.extend(if wide { VERSION_64 } else { VERSION }.to_le_bytes());
        head.extend(thing.flags.to_le_bytes());
        head.extend(thing.method.to_le_bytes());
        head.extend(thing.time.1.to_le_bytes());
        head.extend(thing.time.0.to_le_bytes());
        head.extend(if behind { 0 } else { thing.crc }.to_le_bytes());
        head.extend(short(packed).to_le_bytes());
        head.extend(short(size).to_le_bytes());
        head.extend((thing.name.len() as u16).to_le_bytes());
        head.extend(if wide { 20u16 } else { 0 }.to_le_bytes());
        head.extend(thing.name.as_bytes());
        if wide {
            head.extend(EXTRA_64.to_le_bytes());
            head.extend(16u16.to_le_bytes());
            head.extend(size.to_le_bytes());
            head.extend(packed.to_le_bytes());
        }
        self.put(&head)
    }

    /// What is written about something before its bytes come.
    fn thing(&self, name: &str, is_dir: bool, time: Option<Timestamp>) -> Result<Written, ArchiveError> {
        // It would be made for nothing: here nobody could unpack it.
        crate::names::safe_name(name)?;
        let mut name = String::from(name);
        if is_dir && !name.ends_with('/') {
            name.push('/');
        }
        self.held.check(&name)?;
        Ok(Written {
            name,
            // Not MS-DOS, although it would have less to say: the `unzip` of
            // Ubuntu takes the names of everything from there for those of an old
            // PC, even if they are marked as UTF-8.
            system: UNIX,
            attributes: if is_dir { UNIX_FOLDER | FOLDER_ATTRIBUTE } else { UNIX_FILE },
            flags: UTF_8,
            method: Method::Stored.number(),
            time: to_dos(time),
            crc: 0,
            size: 0,
            packed: 0,
            from: self.at,
        })
    }

    /// Something is in the archive as a whole, and the directory will name it.
    fn keep(&mut self, thing: Written) {
        self.held.add(&thing.name);
        self.written.push(thing);
    }

    /// Adds a folder. One that is not empty need not be added: a file brings
    /// the folders in its name along.
    pub fn add_folder(&mut self, name: &str, time: Option<Timestamp>) -> Result<(), ArchiveError> {
        let thing = self.thing(name, true, time)?;
        self.put_head(&thing, false)?;
        self.keep(thing);
        Ok(())
    }

    /// Adds a file, whose name has a `/` behind each folder it lies in. `size`
    /// is what it is said to be long; `read` fills the front of a buffer with
    /// its next bytes and says how many, none at its end.
    ///
    /// If `read` cannot go on, the file is not in the archive, and other files
    /// can still be added: the bytes that were written of it are named nowhere.
    /// If `out` cannot, the archive is worth nothing.
    pub fn add_file(
        &mut self,
        name: &str,
        time: Option<Timestamp>,
        size: u64,
        read: &mut dyn FnMut(&mut [u8]) -> Result<usize, Stop>,
    ) -> Result<(), ArchiveError> {
        let mut thing = self.thing(name, false, time)?;
        let mut count = read(&mut self.buffer)?;
        if count == 0 {
            self.put_head(&thing, false)?;
            self.keep(thing);
            return Ok(());
        }
        thing.flags |= DESCRIBED_BEHIND;
        thing.method = Method::Deflated.number();
        let wide = size > LONG_FILE_BYTES;
        self.put_head(&thing, wide)?;

        let data_from = self.at;
        let mut crc = Crc32::new();
        let Self { out, at, deflater, buffer, .. } = self;
        let mut put = |packed: &[u8]| {
            out(packed)?;
            *at += packed.len() as u64;
            Ok(())
        };
        let packing = loop {
            if count == 0 {
                break deflater.finish(&mut put);
            }
            crc.add(&buffer[..count]);
            thing.size += count as u64;
            if !wide && thing.size > u64::from(u32::MAX - 1) {
                // It has grown since somebody looked how long it is.
                break Err(ArchiveError::TooLarge);
            }
            if let Err(error) = deflater.write(&buffer[..count], &mut put) {
                break Err(error);
            }
            match read(buffer) {
                Ok(more) => count = more,
                Err(stop) => break Err(stop.into()),
            }
        };
        if let Err(error) = packing {
            // The next file begins with nothing of this one.
            deflater.abandon();
            return Err(error);
        }
        thing.crc = crc.value();
        thing.packed = self.at - data_from;
        self.put_descriptor(&thing, wide)?;
        self.keep(thing);
        Ok(())
    }

    /// What a file came to, behind it.
    fn put_descriptor(&mut self, thing: &Written, wide: bool) -> Result<(), ArchiveError> {
        let mut behind = Vec::with_capacity(24);
        behind.extend(DESCRIPTOR.to_le_bytes());
        behind.extend(thing.crc.to_le_bytes());
        for number in [thing.packed, thing.size] {
            if wide {
                behind.extend(number.to_le_bytes());
            } else {
                behind.extend(u32::try_from(number).map_err(|_| ArchiveError::TooLarge)?.to_le_bytes());
            }
        }
        self.put(&behind)
    }

    /// Takes something over from another archive, as it is packed there. This is
    /// how files are added to an archive that is there already: a new one is
    /// made of what is in it and of them, and takes its place.
    ///
    /// What only other systems understand of it goes along: a program of Unix can
    /// be run there afterwards, and a link is still one. Comments, and fields
    /// that nothing here knows, do not.
    pub fn add_packed(&mut self, bytes: &mut dyn Bytes, entry: &Entry) -> Result<(), ArchiveError> {
        let new = self.thing(&entry.name, entry.is_dir, entry.modified)?;
        let thing = Written { system: entry.along.system, attributes: entry.along.attributes, ..new };
        if entry.is_dir {
            self.put_head(&thing, false)?;
            self.keep(thing);
            return Ok(());
        }
        if entry.encrypted {
            return Err(ArchiveError::Encrypted);
        }
        let thing = Written {
            flags: thing.flags | entry.along.flags,
            method: entry.method.number(),
            crc: entry.crc,
            size: entry.size,
            packed: entry.packed,
            ..thing
        };
        let from = find_data(bytes, entry)?;
        self.put_head(&thing, thing.size.max(thing.packed) >= u64::from(SEE_64))?;
        let mut done = 0;
        while done < entry.packed {
            let count = (entry.packed - done).min(self.buffer.len() as u64) as usize;
            read_exactly(bytes, from + done, &mut self.buffer[..count])?;
            (self.out)(&self.buffer[..count])?;
            self.at += count as u64;
            done += count as u64;
        }
        self.keep(thing);
        Ok(())
    }

    /// Writes the directory and the end. Without it, there is no archive. Says
    /// how long the archive is.
    pub fn finish(mut self) -> Result<u64, ArchiveError> {
        let directory = self.at;
        let written = core::mem::take(&mut self.written);
        for thing in &written {
            self.put(&central(thing))?;
        }
        let directory_ends = self.at;
        let directory_bytes = directory_ends - directory;
        let count = written.len() as u64;

        let mut end = Vec::with_capacity(END_64_BYTES + LOCATOR_BYTES + END_BYTES);
        let wide = count >= u64::from(SEE_64_SHORT) || directory_ends >= u64::from(SEE_64);
        if wide {
            end.extend(END_64.to_le_bytes());
            end.extend((END_64_BYTES as u64 - 12).to_le_bytes());
            end.extend([VERSION_64.to_le_bytes(); 2].concat());
            // This part, and the one the directory begins in.
            end.extend([0; 8]);
            end.extend([count.to_le_bytes(); 2].concat());
            end.extend(directory_bytes.to_le_bytes());
            end.extend(directory.to_le_bytes());

            end.extend(LOCATOR.to_le_bytes());
            end.extend(0u32.to_le_bytes());
            end.extend(directory_ends.to_le_bytes());
            end.extend(1u32.to_le_bytes());
        }
        let short_count = u16::try_from(count).unwrap_or(SEE_64_SHORT);
        let short = |number: u64| if wide { SEE_64 } else { number as u32 };
        end.extend(END.to_le_bytes());
        end.extend([0; 4]);
        end.extend([short_count.to_le_bytes(); 2].concat());
        end.extend(short(directory_bytes).to_le_bytes());
        end.extend(short(directory).to_le_bytes());
        end.extend(0u16.to_le_bytes());
        self.put(&end)?;
        Ok(self.at)
    }
}

/// What the directory says about something.
fn central(thing: &Written) -> Vec<u8> {
    let mut wide = Vec::new();
    let mut short = |number: u64| {
        u32::try_from(number).ok().filter(|&number| number != SEE_64).unwrap_or_else(|| {
            wide.extend(number.to_le_bytes());
            SEE_64
        })
    };
    // In the order in which the field has them.
    let (size, packed, from) = (short(thing.size), short(thing.packed), short(thing.from));
    let version = if wide.is_empty() { VERSION } else { VERSION_64 };

    let mut head = Vec::with_capacity(CENTRAL_BYTES + thing.name.len() + wide.len() + 4);
    head.extend(CENTRAL.to_le_bytes());
    // Made by, and needed. The upper half of the first one says whose the
    // attributes are.
    head.extend((version | u16::from(thing.system) << 8).to_le_bytes());
    head.extend(version.to_le_bytes());
    head.extend(thing.flags.to_le_bytes());
    head.extend(thing.method.to_le_bytes());
    head.extend(thing.time.1.to_le_bytes());
    head.extend(thing.time.0.to_le_bytes());
    head.extend(thing.crc.to_le_bytes());
    head.extend(packed.to_le_bytes());
    head.extend(size.to_le_bytes());
    head.extend((thing.name.len() as u16).to_le_bytes());
    head.extend(if wide.is_empty() { 0 } else { wide.len() as u16 + 4 }.to_le_bytes());
    // No comment, the first part, and nothing about whether it is text.
    head.extend([0; 6]);
    head.extend(thing.attributes.to_le_bytes());
    head.extend(from.to_le_bytes());
    head.extend(thing.name.as_bytes());
    if !wide.is_empty() {
        head.extend(EXTRA_64.to_le_bytes());
        head.extend((wide.len() as u16).to_le_bytes());
        head.extend(wide);
    }
    head
}
