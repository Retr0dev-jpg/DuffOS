//! MP3: MPEG 1, 2 and 2.5, layer III.
//!
//! What is in a frame is worked out by `nanomp3-core`. Finding the frames is done here,
//! and so is everything around them:
//!
//! * A frame does not say which one it is. To know the place of the sound that is heard, or
//!   to find another one, the frames have to be counted from the first one on. That is what
//!   [`Places`] is for: it keeps where some of them begin.
//! * A frame may use up to 511 bytes that the frames before it have left over, and its
//!   beginning is mixed with the end of the one before. So a jump begins to decode some
//!   frames earlier, and what comes out is what would have come out without it. (Right
//!   behind a damaged frame it may be a little different, as something else is mixed in.)
//! * The programs that write MP3 put some silence in front of the sound and behind it, and
//!   most say in the first frame how much, and how many frames there are.

use alloc::boxed::Box;
use alloc::vec::Vec;

use duffos_audio::SILENCE;
use nanomp3_core::{Channels, Decoder, MAX_SAMPLES_PER_FRAME};

use crate::input::{Input, WINDOW};
use crate::tags::{Cover, Notes, Pull, id3};
use crate::{Frame, Info, MediaError, Source, grow, make_room, put};

/// The longest frame, 1440 bytes and one more, and the shortest one.
const LONGEST: usize = 1441;
const SHORTEST: u32 = 24;
const HEAD_BYTES: usize = 4;
/// How far the first frame may be from where it should be, and how far the next one is
/// looked for in one go.
const FIRST_WITHIN: u64 = 256 * 1024;
const SEARCH_BYTES: u64 = 1024 * 1024;
/// So many frames in a row have to look alike, before a file without any other sign is
/// taken for an MP3.
const ALIKE: usize = 4;

/// What a decoder has read before the first sample comes out that somebody recorded.
const DECODER_DELAY: u64 = 529;

pub struct Mp3 {
    input: Input,
    info: Info,
    cover: Option<Cover>,
    form: Form,
    /// The samples in front of the sound that belong to nothing, and where it ends, both
    /// counted from the first sample of the first frame.
    skipped: u64,
    end: u64,
    places: Places,
    decoder: Box<Decoder>,
    decoded: Vec<i16>,
    /// Where the next frame is expected, and which one it is.
    at: u64,
    number: u64,
    /// The sample that is handed out next, counted as `end` is.
    next: u64,
}

/// What is the same for all frames of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Form {
    /// The two bits of the version, as they are in the head.
    version: u8,
    rate: u32,
}

impl Form {
    /// The samples a frame has.
    fn samples(self) -> u64 {
        if self.version == VERSION_1 { 1152 } else { 576 }
    }
}

const VERSION_1: u8 = 3;

/// The head of a frame.
#[derive(Clone, Copy, Debug)]
struct Head {
    form: Form,
    is_mono: bool,
    has_checksum: bool,
    /// How long the frame is.
    bytes: usize,
}

impl Head {
    fn read(bytes: &[u8]) -> Option<Self> {
        let &[0xFF, second, third, fourth, ..] = bytes else {
            return None;
        };
        let version = second >> 3 & 3;
        // Three bits more that are set; the layer; and one version that does not exist.
        if second & 0xE0 != 0xE0 || second >> 1 & 3 != 1 || version == 1 {
            return None;
        }
        const RATES: [u32; 3] = [44_100, 48_000, 32_000];
        const KILOBITS: [[u16; 14]; 2] = [
            [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
            [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
        ];
        let is_first = version == VERSION_1;
        let rate = *RATES.get(usize::from(third >> 2 & 3))? >> [2, 0, 1, 0][usize::from(version)];
        // 0 is a frame that does not say how long it is, and 15 is none.
        let kilobits = *KILOBITS[usize::from(is_first)].get(usize::from(third >> 4).checked_sub(1)?)?;
        let filler = usize::from(third >> 1 & 1);
        let bytes = if is_first { 144_000 } else { 72_000 } * u32::from(kilobits) / rate;
        Some(Self { form: Form { version, rate }, is_mono: fourth >> 6 == 3, has_checksum: second & 1 == 0, bytes: bytes as usize + filler })
    }

    /// The bytes in front of the sound: the head, a checksum, and how it is packed.
    fn side_bytes(&self) -> usize {
        let side = match (self.form.version == VERSION_1, self.is_mono) {
            (true, false) => 32,
            (true, true) | (false, false) => 17,
            (false, true) => 9,
        };
        HEAD_BYTES + if self.has_checksum { 2 } else { 0 } + side
    }
}

/// Whether a frame is of the one kind for which `nanomp3-core` 0.2.0 ends the program: at
/// 8000 Hz its table for blocks that are long at the bottom and short above is longer than a
/// block. No program writes such blocks at that rate, but anybody can.
fn would_panic(frame: &[u8], head: &Head) -> bool {
    if head.form.rate != 8000 {
        return false;
    }
    let side = &frame[..head.side_bytes()];
    let channels = if head.is_mono { 1 } else { 2 };
    // Behind the head and the checksum: what is used of the frames before, a bit or two that
    // mean nothing, and 63 bits for each channel. After 38 of these it says that the block
    // is a special one, which one of three, and whether it is of both kinds.
    let begin = 8 * (HEAD_BYTES + if head.has_checksum { 2 } else { 0 }) + 8 + channels;
    let bit = |at: usize| side[at / 8] >> (7 - at % 8) & 1;
    (0..channels).any(|channel| {
        let at = begin + 63 * channel + 38;
        [bit(at), bit(at + 1), bit(at + 2), bit(at + 3)] == [1, 1, 0, 1]
    })
}

/// Where looking for a frame has led to.
enum Search {
    Found(u64, Head),
    /// Nowhere yet: this is where it goes on.
    Later(u64),
    /// There is none any more.
    Nothing,
}

/// Finds the frame at `at`, or the next one if there is something else. Of a file whose
/// form is not known yet any frame will do.
///
/// One that begins where the last one has ended is taken as it is. If there is rubbish
/// between, it takes more than something that looks like a head: behind the frame there
/// has to be another one, or the end.
fn find(input: &mut Input, form: Option<Form>, at: u64) -> Result<Search, MediaError> {
    let fits = |head: &Head| form.is_none_or(|form| form == head.form);
    if form.is_some()
        && let Some(head) = Head::read(input.look(at, HEAD_BYTES)?).filter(fits)
        && at + head.bytes as u64 <= input.size()
    {
        return Ok(Search::Found(at, head));
    }
    let end = at.saturating_add(SEARCH_BYTES);
    let mut at = at;
    while at < end {
        let bytes = input.look(at, WINDOW)?;
        let is_last = bytes.len() < WINDOW;
        let places = if is_last { bytes.len() } else { WINDOW - LONGEST - HEAD_BYTES };
        for place in 0..places {
            if bytes[place] != 0xFF {
                continue;
            }
            let Some(head) = Head::read(&bytes[place..]).filter(fits) else {
                continue;
            };
            let behind = bytes.get(place + head.bytes..).unwrap_or(&[]);
            let is_end = is_last && place + head.bytes == bytes.len();
            if is_end || Head::read(behind).is_some_and(|next| next.form == head.form) {
                return Ok(Search::Found(at + place as u64, head));
            }
        }
        if is_last {
            return Ok(Search::Nothing);
        }
        at += places as u64;
    }
    Ok(Search::Later(at))
}

/// The most places that are kept.
const MOST_PLACES: usize = 4096;

/// Where frames begin: every `every`th one, as far as they were counted.
struct Places {
    every: u64,
    places: Vec<u64>,
    /// How many there are, and where the next one is expected.
    count: u64,
    at: u64,
    is_whole: bool,
}

impl Places {
    fn new(at: u64) -> Result<Self, MediaError> {
        let mut places = Vec::new();
        make_room(&mut places, MOST_PLACES)?;
        Ok(Self { every: 1, places, count: 0, at, is_whole: false })
    }

    /// Counts until there are more than `number`, or all of them.
    fn count_past(&mut self, input: &mut Input, form: Form, number: u64) -> Result<(), MediaError> {
        while self.count <= number && !self.is_whole {
            match find(input, Some(form), self.at)? {
                Search::Found(at, head) => {
                    if self.count.is_multiple_of(self.every) {
                        if self.places.len() == MOST_PLACES {
                            // Half of them are enough.
                            self.every *= 2;
                            let mut index = 0;
                            self.places.retain(|_| {
                                index += 1;
                                index % 2 == 1
                            });
                        }
                        if self.count.is_multiple_of(self.every) {
                            self.places.push(at);
                        }
                    }
                    self.count += 1;
                    self.at = at + head.bytes as u64;
                }
                Search::Later(at) => self.at = at,
                Search::Nothing => self.is_whole = true,
            }
        }
        Ok(())
    }
}

/// What the first frame says, if it is one that was put there for that (Xing), and about
/// the silence around the sound (LAME).
#[derive(Default)]
struct Opening {
    frames: Option<u32>,
    bytes: Option<u32>,
    around: Option<(u16, u16)>,
}

impl Opening {
    fn read(frame: &[u8], head: &Head) -> Option<Self> {
        // The programs of those who have invented MP3 have another one, in one place always.
        // The frames are counted then.
        if frame.get(36..40) == Some(b"VBRI") {
            return Some(Self::default());
        }
        // Some programs forget that there is a checksum.
        let places = [head.side_bytes(), head.side_bytes() - if head.has_checksum { 2 } else { 0 }];
        let mut rest = places.into_iter().find_map(|place| {
            let (name, rest) = frame.get(place..)?.split_first_chunk::<4>()?;
            matches!(name, b"Xing" | b"Info").then_some(rest)
        })?;
        let mut number = || {
            let (number, behind) = rest.split_first_chunk::<4>()?;
            rest = behind;
            Some(u32::from_be_bytes(*number))
        };
        let flags = number()?;
        let mut opening = Self::default();
        if flags & 1 != 0 {
            opening.frames = number();
        }
        if flags & 2 != 0 {
            opening.bytes = number();
        }
        // A table of a hundred places, which are not exact, and how good it sounds.
        let passed = if flags & 4 != 0 { 100 } else { 0 } + if flags & 8 != 0 { 4 } else { 0 };
        if let Some(&[name, .., a, b, c]) = rest.get(passed..passed + 24)
            && name != 0
        {
            let [a, b, c] = [a, b, c].map(u16::from);
            opening.around = Some((a << 4 | b >> 4, (b & 15) << 8 | c));
        }
        Some(opening)
    }
}

impl Mp3 {
    /// Opens the file whose first frame is at `start` or not far behind it. `None` if there
    /// is none.
    pub fn open(mut input: Input, start: u64, mut notes: Notes) -> Result<Option<Self>, MediaError> {
        let Some((mut first, head)) = find_first(&mut input, start)? else {
            return Ok(None);
        };
        id3::last(&mut input, &mut notes)?;
        let form = head.form;

        let opening = Opening::read(input.look(first, head.bytes)?, &head);
        let mut known = None;
        let mut said = None;
        let mut around = None;
        if let Some(opening) = opening {
            (said, around) = (opening.frames.map(u64::from), opening.around);
            // The number of frames is right if the sound ends where it is said to. If the
            // file was cut off, or another one was put behind it, they are counted.
            if let (Some(frames), Some(bytes)) = (opening.frames, opening.bytes) {
                let end = first + u64::from(bytes);
                let is_end = end <= input.size() && Head::read(input.look(end, HEAD_BYTES)?).is_none_or(|head| head.form != form);
                let is_possible = (bytes / LONGEST as u32..=bytes / SHORTEST).contains(&frames);
                known = (is_end && is_possible).then_some(u64::from(frames));
            }
            first += head.bytes as u64;
        }
        let mut places = Places::new(first)?;
        let frames = match known {
            Some(frames) => frames,
            None => {
                places.count_past(&mut input, form, u64::MAX)?;
                places.count
            }
        };

        let samples = frames * form.samples();
        let (skipped, end) = match around {
            Some((in_front, behind)) => {
                // What is behind the sound is not there if the file was cut off.
                let behind = if said == Some(frames) { u64::from(behind).saturating_sub(DECODER_DELAY) } else { 0 };
                (u64::from(in_front) + DECODER_DELAY, samples.saturating_sub(behind))
            }
            None => (0, samples),
        };
        if end <= skipped {
            return Err(MediaError::Empty);
        }
        let mut decoded = Vec::new();
        grow(&mut decoded, MAX_SAMPLES_PER_FRAME, 0)?;
        let cover = notes.cover().cloned();
        let info = Info { rate: form.rate, channels: if head.is_mono { 1 } else { 2 }, bits: 16, frames: Some(end - skipped), format: "MP3", tags: notes.tags };
        Ok(Some(Self { input, info, cover, form, skipped, end, places, decoder: put(Decoder::new())?, decoded, at: first, number: 0, next: skipped }))
    }
}

/// Finds the first frame: the first of some that look alike.
fn find_first(input: &mut Input, start: u64) -> Result<Option<(u64, Head)>, MediaError> {
    let mut at = start;
    while at - start < FIRST_WITHIN {
        let Search::Found(place, head) = find(input, None, at)? else {
            break;
        };
        let mut next = place;
        let mut alike = 0;
        while alike < ALIKE {
            match Head::read(input.look(next, HEAD_BYTES)?) {
                Some(other) if other.form == head.form => next += other.bytes as u64,
                _ => break,
            }
            alike += 1;
        }
        // A sound may be shorter than that.
        if alike == ALIKE || next == input.size() && (alike > 1 || place == start) {
            return Ok(Some((place, head)));
        }
        at = place + 1;
    }
    Ok(None)
}

/// The bytes that a frame may use of those before it.
const LEFT_OVER: usize = 511;
/// The most frames that one has to begin earlier: the shortest ones may have a single byte
/// for the sound, and those of their kind may use 255.
const MOST_EARLIER: usize = 260;

impl Source for Mp3 {
    fn info(&self) -> &Info {
        &self.info
    }

    fn read(&mut self, frames: &mut Vec<Frame>) -> Result<bool, MediaError> {
        if self.next >= self.end {
            return Ok(false);
        }
        let (at, head) = match find(&mut self.input, Some(self.form), self.at)? {
            Search::Found(at, head) => (at, head),
            Search::Later(at) => {
                self.at = at;
                *self.decoder = Decoder::new();
                return Ok(true);
            }
            Search::Nothing => {
                // Frames are missing whose heads were damaged. The sound is as long as it was
                // said to be all the same.
                self.at = self.input.size();
                let silent = (self.end - self.next).min(self.form.samples());
                grow(frames, silent as usize, SILENCE)?;
                self.next += silent;
                return Ok(true);
            }
        };
        make_room(frames, self.form.samples() as usize)?;
        let bytes = self.input.look(at, head.bytes)?;
        if bytes.len() < head.bytes {
            // The file has become shorter since it was opened. This is known now, so the
            // next call finds its end in front of this frame.
            return Ok(true);
        }
        let is_left_out = would_panic(bytes, &head);
        if at != self.at || is_left_out {
            // What the frames before the rubbish have left is not what this one means, and
            // the ones behind a frame that is left out would take that for what it has left.
            *self.decoder = Decoder::new();
        }
        let samples = self.form.samples();
        let decoded = if is_left_out { None } else { self.decoder.decode(bytes, &mut self.decoded).1.ok() };
        let is_mono = decoded.as_ref().is_some_and(|info| info.channels == Channels::Mono);
        if decoded.is_none() {
            // It is damaged, or the first one of a sound that was cut out of another. It is
            // silent, so that what follows is heard at its time.
            self.decoded.fill(0);
        }

        // What was heard already, lies in front of the place that was asked for, or behind
        // the end.
        let start = self.number * samples;
        let from = self.next.saturating_sub(start).min(samples) as usize;
        let to = self.end.saturating_sub(start).min(samples) as usize;
        let heard = from..to.max(from);
        if is_mono {
            frames.extend(self.decoded[heard.clone()].iter().map(|&sample| [sample; 2]));
        } else {
            frames.extend(&self.decoded.as_chunks::<2>().0[heard.clone()]);
        }
        self.next += heard.len() as u64;
        self.at = at + head.bytes as u64;
        self.number += 1;
        Ok(true)
    }

    fn seek(&mut self, frame: u64) -> Result<u64, MediaError> {
        let target = frame.min(self.end - self.skipped) + self.skipped;
        let wanted = target / self.form.samples();
        self.places.count_past(&mut self.input, self.form, wanted)?;
        let wanted = wanted.min(self.places.count);

        // From a place that is known up to the frame that is wanted. The last ones before it
        // are kept, and how many bytes for the sound each of them has.
        let index = wanted.saturating_sub(MOST_EARLIER as u64) / self.places.every;
        let mut number = index * self.places.every;
        let mut at = self.places.places.get(index as usize).copied().unwrap_or(self.places.at);
        let mut before = Vec::new();
        make_room(&mut before, 2 * MOST_EARLIER)?;
        while number < wanted {
            match find(&mut self.input, Some(self.form), at)? {
                Search::Found(place, head) => {
                    if before.len() == 2 * MOST_EARLIER {
                        before.drain(..MOST_EARLIER);
                    }
                    before.push((place, head.bytes - head.side_bytes()));
                    at = place + head.bytes as u64;
                    number += 1;
                }
                Search::Later(place) => at = place,
                Search::Nothing => break,
            }
        }
        // The sound of the last two is mixed with that of the one that is wanted. In front of
        // them has to be all they may use.
        let mut left_over = 0;
        for (count, &(place, bytes)) in before.iter().rev().enumerate() {
            if left_over >= LEFT_OVER {
                break;
            }
            if count >= 2 {
                left_over += bytes;
            }
            at = place;
            number -= 1;
        }
        *self.decoder = Decoder::new();
        (self.at, self.number, self.next) = (at, number, target);
        Ok(target - self.skipped)
    }

    fn cover(&mut self, limit: usize) -> Result<Option<Vec<u8>>, MediaError> {
        match &self.cover {
            Some(Cover::Stretch(stretch)) => stretch.clone().of(&mut self.input).pull_whole(limit),
            _ => Ok(None),
        }
    }
}
