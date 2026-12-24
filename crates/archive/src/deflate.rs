//! Packing and unpacking with deflate, piece by piece. The work is done by
//! `miniz_oxide`; here is what it needs around it to run from one [`Bytes`]
//! into a buffer, and into a function.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use duffos_lang::t;
use miniz_oxide::deflate::core::{CompressorOxide, TDEFLFlush, TDEFLStatus, compress_to_output, create_comp_flags_from_zip_params};
use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};

use crate::{ArchiveError, Bytes, PIECE_BYTES, Stop};

/// How hard packing tries, from 1 to 10. Others have the same as their
/// ordinary one: more takes much longer for a little less.
const LEVEL: i32 = 6;
/// The number by which `miniz_oxide` knows deflate without anything around it.
const RAW: i32 = -15;

/// Unpacks what lies packed in a part of an archive.
pub(crate) struct Inflater {
    state: Box<InflateState>,
    /// What was fetched, and which of it is still to be unpacked.
    input: Vec<u8>,
    from: usize,
    to: usize,
    /// Where the next bytes are fetched, and where the packed ones end at the
    /// latest.
    at: u64,
    end: u64,
    finished: bool,
}

impl Inflater {
    pub(crate) fn new(at: u64, end: u64) -> Self {
        Self {
            state: InflateState::new_boxed(DataFormat::Raw),
            input: vec![0; PIECE_BYTES],
            from: 0,
            to: 0,
            at,
            end,
            finished: false,
        }
    }

    /// Begins again with the packed bytes at `at`, which have nothing to do with
    /// those before.
    pub(crate) fn restart(&mut self, at: u64) {
        self.state.reset(DataFormat::Raw);
        self.finished = false;
        // They are most often a few bytes further on, and fetched already.
        let begins = self.at - self.to as u64;
        if (begins..=self.at).contains(&at) {
            self.from = (at - begins) as usize;
        } else {
            (self.at, self.from, self.to) = (at, 0, 0);
        }
    }

    /// The place in the archive up to which the packed bytes are used up.
    pub(crate) fn place(&self) -> u64 {
        self.at - (self.to - self.from) as u64
    }

    /// Unpacks the next bytes into `buffer`, which has room for some, and says
    /// how many. None means that it was all.
    pub(crate) fn read(&mut self, bytes: &mut dyn Bytes, buffer: &mut [u8]) -> Result<usize, ArchiveError> {
        while !self.finished {
            if self.from == self.to && self.at < self.end {
                let most = (self.end - self.at).min(self.input.len() as u64) as usize;
                let count = bytes.read_at(self.at, &mut self.input[..most])?;
                if count == 0 {
                    return Err(ArchiveError::ENDS);
                }
                (self.from, self.to) = (0, count);
                self.at += count as u64;
            }
            let result = inflate(&mut self.state, &self.input[self.from..self.to], buffer, MZFlush::None);
            self.from += result.bytes_consumed;
            match result.status {
                Ok(MZStatus::StreamEnd) => self.finished = true,
                // It wants more, and there is more to fetch.
                Ok(_) | Err(MZError::Buf) if self.from == self.to && self.at < self.end => {}
                Ok(_) if result.bytes_consumed + result.bytes_written > 0 => {}
                Ok(_) | Err(MZError::Buf) => return Err(ArchiveError::ENDS),
                Err(_) => return Err(ArchiveError::Damaged(t!("what is packed in it makes no sense"))),
            }
            if result.bytes_written > 0 {
                return Ok(result.bytes_written);
            }
        }
        Ok(0)
    }
}

/// Packs bytes, and hands on what comes of them.
pub(crate) struct Deflater {
    state: Box<CompressorOxide>,
}

impl Deflater {
    pub(crate) fn new() -> Self {
        Self { state: Box::new(CompressorOxide::new(create_comp_flags_from_zip_params(LEVEL, RAW, 0))) }
    }

    /// Packs more bytes.
    pub(crate) fn write(&mut self, data: &[u8], out: &mut dyn FnMut(&[u8]) -> Result<(), Stop>) -> Result<(), ArchiveError> {
        self.run(data, TDEFLFlush::None, out)
    }

    /// Hands on what is left, and is ready for something new.
    pub(crate) fn finish(&mut self, out: &mut dyn FnMut(&[u8]) -> Result<(), Stop>) -> Result<(), ArchiveError> {
        self.run(&[], TDEFLFlush::Finish, out)?;
        self.state.reset();
        Ok(())
    }

    /// Forgets what was begun.
    pub(crate) fn abandon(&mut self) {
        self.state.reset();
    }

    fn run(
        &mut self,
        data: &[u8],
        flush: TDEFLFlush,
        out: &mut dyn FnMut(&[u8]) -> Result<(), Stop>,
    ) -> Result<(), ArchiveError> {
        let (status, _) = compress_to_output(&mut self.state, data, flush, |packed| out(packed).is_ok());
        match status {
            TDEFLStatus::Okay | TDEFLStatus::Done => Ok(()),
            // Only a refusal by `out` leads here.
            TDEFLStatus::PutBufFailed | TDEFLStatus::BadParam => Err(ArchiveError::Stopped),
        }
    }
}
