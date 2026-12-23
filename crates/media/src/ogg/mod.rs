//! Ogg Vorbis: the pages and packets, and where in the sound they are. What is in a packet
//! is worked out by [`crate::vorbis`].
//!
//! Each page says at which place in the sound its last packet ends. How long the packets
//! before it are, can be seen by their first byte. So reading can begin at any page, and a
//! jump finds the right one by looking at a page in the middle, and then in the middle of
//! one of the halves.

mod page;

use alloc::vec::Vec;

use duffos_audio::SILENCE;
use duffos_audio::convert::{Layout, Sample};
use duffos_lang::t;

use crate::input::{Input, PIECE};
use crate::tags::{Cover, Notes, Pull, comments};
use crate::vorbis::{Decoder, Head, NAME_BYTES};
use crate::{Frame, Info, MediaError, Source, grow, make_room};
use page::{Miss, Packet, Page, Part, Parts, SIGN, find};

/// So many streams that begin together are looked at.
const MOST_STREAMS: usize = 64;
/// The longest packet that is read. That of the setup has some thousand bytes, and one of
/// the sound some hundred.
const MOST_BYTES: usize = 256 * 1024;
/// So many frames are handed out in one go, and so many packets are read for them at the
/// most.
const BLOCK_FRAMES: usize = 1024;
const MOST_PACKETS: usize = 64;
/// So often a file that is damaged is searched on when its length is wanted.
const MOST_SEARCHES: usize = 64;

pub struct Ogg {
    input: Input,
    info: Info,
    cover: Option<Cover>,
    stream: u32,
    /// The pages with which the comments and the sound begin.
    comments: u64,
    first: u64,
    /// The places in the sound where it begins to be heard and where it ends, as the pages
    /// count them.
    begin: i64,
    end: i64,
    /// The place that is handed out next.
    next: i64,

    decoder: Decoder,
    /// What is not read yet of a page, and where the page behind it is expected.
    parts: Option<Parts>,
    at: u64,
    /// The beginning of a packet that goes on on the next page.
    packet: Vec<u8>,
    state: State,
    /// Whether it has come here from the first page on, and nothing was missing.
    is_whole: bool,
    /// The place behind the samples that have come out of the decoder last. `None` until a
    /// page has said it.
    place: Option<i64>,

    layout: Layout,
    /// Some frames as numbers with a point, which the mixer reads.
    written: Vec<u8>,
}

/// What is known about the packet to which the next part belongs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// It begins there.
    New,
    /// It has begun already.
    Begun,
    /// Its beginning is missing, or it is too long.
    Lost,
}

/// What a step has brought.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Done,
    /// The page behind the last one is not found yet.
    Later,
    End,
}

/// For each number of channels: where those of Vorbis are that the mixer wants first,
/// second and so on.
const ORDER: [&[usize]; 8] = [&[0], &[0, 1], &[0, 2, 1], &[0, 1, 2, 3], &[0, 2, 1, 3, 4], &[0, 2, 1, 5, 3, 4], &[0, 2, 1, 6, 5, 3, 4], &[0, 2, 1, 7, 5, 6, 3, 4]];

impl Ogg {
    /// Opens the file whose first page is at `start`.
    pub fn open(mut input: Input, start: u64, mut notes: Notes) -> Result<Self, MediaError> {
        // All streams begin before any of them goes on. The first one that is Vorbis is
        // played.
        let mut chosen = None;
        let mut other = None;
        let mut at = start;
        for _ in 0..MOST_STREAMS {
            let Some(page) = Page::read(&mut input, at)?.filter(Page::is_first) else {
                break;
            };
            at = page.end();
            let stream = page.stream;
            let mut first = [0; 64];
            let there = Packet::new(&mut input, page).pull_all(&mut first)?;
            if chosen.is_none() {
                chosen = Head::read(&first[..there])?.map(|head| (stream, head));
                other = other.or(other_kind(&first));
            }
        }
        let Some((stream, head)) = chosen else {
            // If not even the first page is whole, nobody can say what it would have been.
            return Err(if at == start { MediaError::ENDS } else { MediaError::NotSupported(other.unwrap_or("Ogg")) });
        };

        let Ok(page) = find(&mut input, stream, at)? else {
            return Err(MediaError::ENDS);
        };
        let comments = page.at;
        let mut packet = Packet::new(&mut input, page);
        // In front of them stands only which packet this is.
        packet.skip(NAME_BYTES as u64)?;
        comments::read(&mut packet, &mut notes)?;
        packet.next()?;
        let setup = packet.pull_whole(MOST_BYTES)?.ok_or(MediaError::TABLES)?;
        let last = packet.parts.page;
        let decoder = Decoder::new(head, &setup)?;
        drop(setup);

        let channels = head.channels as u8;
        let layout = Layout::new(Sample::F32, channels).ok_or(MediaError::MANY_CHANNELS)?;
        let cover = notes.cover().cloned();
        let info = Info { rate: head.rate, channels, bits: 16, frames: None, format: "Ogg Vorbis", tags: notes.tags };
        let mut ogg = Self {
            input,
            info,
            cover,
            stream,
            comments,
            first: last.end(),
            begin: 0,
            end: i64::MAX,
            next: 0,
            decoder,
            parts: None,
            at: 0,
            packet: Vec::new(),
            state: State::New,
            is_whole: false,
            place: None,
            layout,
            written: Vec::new(),
        };

        // The sound begins at nothing, or at a later place if it was cut out of a longer one;
        // but if there is a page missing, or something else in front of it, a part of the
        // sound is gone.
        let Ok(first) = find(&mut ogg.input, stream, ogg.first)? else {
            return Err(MediaError::Empty);
        };
        let is_first = first.at == ogg.first || first.number == last.number.wrapping_add(1);
        ogg.first = first.at;
        if let Some(place) = ogg.enter(first.at)?
            && is_first
            && ogg.is_whole
        {
            ogg.begin = place.max(0);
        }
        if let Some(end) = ogg.find_end()? {
            ogg.end = end;
            ogg.info.frames = Some(end.saturating_sub(ogg.begin).max(0) as u64);
            if end <= ogg.begin {
                return Err(MediaError::Empty);
            }
        }
        ogg.go_to(ogg.first);
        ogg.next = ogg.begin;
        Ok(ogg)
    }

    /// The place in the sound where the last page ends: from behind if it is not far from
    /// the end of the file, and else by going through all pages. `None` if there is no end
    /// of it.
    fn find_end(&mut self) -> Result<Option<i64>, MediaError> {
        const FROM_BEHIND: u64 = 1024 * 1024;
        const TRIES: usize = 64;
        let mut to = self.input.size();
        let least = self.first.max(to.saturating_sub(FROM_BEHIND));
        for _ in 0..TRIES {
            if to <= least {
                break;
            }
            let from = to.saturating_sub(PIECE as u64).max(least);
            // A sign may lie across the end of the piece.
            let bytes = self.input.look(from, PIECE.min((to - from) as usize + SIGN.len() - 1))?;
            let Some(place) = bytes.windows(SIGN.len()).rposition(|four| four == SIGN) else {
                to = from;
                continue;
            };
            to = from + place as u64;
            if let Some(page) = Page::read(&mut self.input, to)?
                && page.stream == self.stream
                && page.place.is_some()
            {
                return Ok(page.place);
            }
        }

        let (mut at, mut place) = (self.first, None);
        for _ in 0..MOST_SEARCHES {
            at = loop {
                match find(&mut self.input, self.stream, at)? {
                    Ok(page) => {
                        at = page.end();
                        place = page.place.or(place);
                        if page.is_last() {
                            return Ok(place);
                        }
                    }
                    Err(Miss::Later(at)) => break at,
                    Err(Miss::End) => return Ok(place),
                }
            };
        }
        Ok(None)
    }

    /// Forgets where it was. The next page that is read is the one at `at`, or the next one
    /// behind that.
    fn go_to(&mut self, at: u64) {
        self.at = at;
        self.parts = None;
        self.lose();
        self.is_whole = at == self.first;
    }

    /// Something is missing in front of what comes next.
    fn lose(&mut self) {
        self.packet.clear();
        self.state = State::New;
        self.place = None;
        self.decoder.reset();
    }

    /// Takes the next part of a packet, or the next page. After an error the same can be
    /// tried again.
    fn step(&mut self) -> Result<Step, MediaError> {
        let Some(part) = self.parts.as_ref().and_then(Parts::peek) else {
            return self.turn();
        };
        self.take(&part)?;
        if let Some(parts) = &mut self.parts {
            parts.next();
        }
        Ok(Step::Done)
    }

    /// Goes on to the next page.
    fn turn(&mut self) -> Result<Step, MediaError> {
        let last = self.parts.as_ref().map(|parts| &parts.page);
        if last.is_some_and(Page::is_last) {
            return Ok(Step::End);
        }
        let expected = last.map(|page| page.number.wrapping_add(1));
        let page = match find(&mut self.input, self.stream, self.at)? {
            Ok(page) => page,
            Err(Miss::Later(at)) => {
                self.go_to(at);
                return Ok(Step::Later);
            }
            Err(Miss::End) => {
                // It is not looked for again.
                self.at = self.input.size();
                return Ok(Step::End);
            }
        };
        // It has to be the one behind the last one, and both have to agree whether a packet
        // goes on.
        if expected != Some(page.number) || page.is_continued() != (self.state != State::New) {
            self.is_whole &= expected.is_none();
            self.lose();
            if page.is_continued() {
                self.state = State::Lost;
            }
        }
        let parts = Parts::new(page);
        if self.place.is_none() {
            self.place = self.place_on(parts.clone())?;
        }
        // Where the end was not found before, the last page says it. Behind one that is not
        // the last one of the file, because two were put one behind the other, it is silent.
        if self.info.frames.is_none()
            && parts.page.is_last()
            && let Some(end) = parts.page.place
        {
            self.end = self.end.min(end);
        }
        self.at = parts.page.end();
        self.parts = Some(parts);
        Ok(Step::Done)
    }

    /// Where the samples begin that come out of the packets that end on a page. It says
    /// where the last of them ends, and how much each one brings is known from its first
    /// byte. `None` if no packet with sound ends there.
    fn place_on(&mut self, parts: Parts) -> Result<Option<i64>, MediaError> {
        let (is_last, end) = (parts.page.is_last(), parts.page.place);
        let mut state = self.state;
        let (mut last, mut all) = (0, 0);
        for part in parts.filter(|part| part.is_end) {
            let first = match core::mem::replace(&mut state, State::New) {
                State::New if part.bytes > 0 => self.input.look(part.at, 1)?.first().copied(),
                State::Begun => self.packet.first().copied(),
                _ => None,
            };
            if let Some(length) = first.and_then(|first| self.decoder.length(first)) {
                all += Decoder::between(last, length) as i64;
                last = length;
            }
        }
        if last == 0 {
            return Ok(None);
        }
        // A page has to say it. If this one does not, it goes on where it was.
        let place = end.map_or(self.next, |end| end - all);
        // What is too much on the first page belongs to nothing and is in front of the
        // sound; but if it is the last one as well, it is behind it.
        Ok(Some(if self.is_whole && is_last { place.max(0) } else { place }))
    }

    /// Takes a part of a packet over, and turns the packet into samples if it ends with it.
    fn take(&mut self, part: &Part) -> Result<(), MediaError> {
        if self.state != State::Lost {
            if self.packet.len() + part.bytes > MOST_BYTES {
                // The rest of it is passed over, and what follows goes on where it was.
                self.lose();
                self.place = Some(self.next);
                self.state = State::Lost;
            } else {
                make_room(&mut self.packet, part.bytes)?;
                self.packet.extend_from_slice(self.input.look(part.at, part.bytes)?);
                self.state = State::Begun;
            }
        }
        if part.is_end {
            if self.state == State::Begun {
                self.decoder.decode(&self.packet);
                self.place = self.place.map(|place| place + self.decoder.count() as i64);
            }
            self.packet.clear();
            self.state = State::New;
        }
        Ok(())
    }

    /// Goes to a page and on until it is known where the samples begin that come out from
    /// there on. `None` if that cannot be found out.
    fn enter(&mut self, at: u64) -> Result<Option<i64>, MediaError> {
        self.go_to(at);
        for _ in 0..MOST_PACKETS {
            if self.place.is_some() || self.step()? != Step::Done {
                break;
            }
        }
        Ok(self.place)
    }

    /// The page at `at` or the next one behind it, and what [`enter`](Self::enter) says of
    /// it. The last page of a sound may say that it ends in the middle of a packet, so
    /// nothing can be counted from there.
    fn entry(&mut self, at: u64) -> Result<Option<(u64, i64)>, MediaError> {
        let Ok(page) = find(&mut self.input, self.stream, at)? else {
            return Ok(None);
        };
        let place = self.enter(page.at)?;
        let is_last = self.parts.as_ref().is_some_and(|parts| parts.page.is_last());
        Ok(place.filter(|_| !is_last).map(|place| (page.at, place)))
    }

    /// The last page from which on everything from `target` on comes out.
    fn find_page(&mut self, target: i64) -> Result<u64, MediaError> {
        let (mut from, mut to) = (self.first, self.input.size());
        while to.saturating_sub(from) > 2 * PIECE as u64 {
            let middle = from + (to - from) / 2;
            match self.entry(middle)? {
                Some((at, place)) if at < to && place <= target => from = at,
                _ => to = middle,
            }
        }
        // The rest is in memory, so it is quick to go from page to page.
        while let Some(page) = Page::read(&mut self.input, from)?
            && let Some((at, place)) = self.entry(page.end())?
            && at < to
            && place <= target
        {
            from = at;
        }
        Ok(from)
    }

    /// Hands out silence, up to a place at the most.
    fn add_silence(&mut self, to: i64, frames: &mut Vec<Frame>) -> Result<(), MediaError> {
        let silent = (to - self.next).min(BLOCK_FRAMES as i64);
        grow(frames, silent as usize, SILENCE)?;
        self.next += silent;
        Ok(())
    }

    /// Hands out some of the samples that have come out of the decoder, or silence for what
    /// is missing in front of them.
    fn hand_out(&mut self, to: i64, frames: &mut Vec<Frame>) -> Result<(), MediaError> {
        let count = self.decoder.count();
        let from = to - count as i64;
        if self.next < from {
            return self.add_silence(from.min(self.end), frames);
        }
        let skipped = (self.next - from) as usize;
        let some = (count - skipped).min((self.end - self.next).min(BLOCK_FRAMES as i64) as usize);
        make_room(frames, some)?;
        let order = ORDER[usize::from(self.info.channels) - 1];
        self.written.clear();
        make_room(&mut self.written, some * self.layout.frame_bytes())?;
        for at in skipped..skipped + some {
            for &channel in order {
                self.written.extend(self.decoder.samples(channel)[at].to_le_bytes());
            }
        }
        self.layout.read(&self.written, frames);
        self.next += some as i64;
        Ok(())
    }
}

impl Source for Ogg {
    fn info(&self) -> &Info {
        &self.info
    }

    fn read(&mut self, frames: &mut Vec<Frame>) -> Result<bool, MediaError> {
        let before = frames.len();
        for _ in 0..MOST_PACKETS {
            if self.next >= self.end {
                return Ok(frames.len() > before);
            }
            if frames.len() - before >= BLOCK_FRAMES {
                break;
            }
            match self.place {
                Some(to) if self.next < to => self.hand_out(to, frames)?,
                _ => match self.step()? {
                    Step::Done => {}
                    Step::Later => break,
                    // The last page says that there is more: it was damaged.
                    Step::End if self.info.frames.is_some() => self.add_silence(self.end, frames)?,
                    Step::End => return Ok(frames.len() > before),
                },
            }
        }
        Ok(true)
    }

    fn seek(&mut self, frame: u64) -> Result<u64, MediaError> {
        let frame = frame.min((self.end - self.begin).max(0) as u64);
        let target = self.begin + frame as i64;
        let found = self.find_page(target);
        // If that has failed, the next place is still the old one. From the first page on,
        // it is found in any case.
        self.go_to(*found.as_ref().unwrap_or(&self.first));
        found?;
        self.next = target;
        Ok(frame)
    }

    fn cover(&mut self, limit: usize) -> Result<Option<Vec<u8>>, MediaError> {
        match self.cover {
            Some(Cover::Comment(number)) => {
                let Some(page) = Page::read(&mut self.input, self.comments)? else {
                    return Ok(None);
                };
                let mut packet = Packet::new(&mut self.input, page);
                packet.skip(NAME_BYTES as u64)?;
                comments::cover(&mut packet, number, limit)
            }
            Some(Cover::Stretch(ref stretch)) => stretch.clone().of(&mut self.input).pull_whole(limit),
            None => Ok(None),
        }
    }
}

/// The name of what else may be in an Ogg.
fn other_kind(packet: &[u8]) -> Option<&'static str> {
    let kinds: [(&[u8], &str); 3] = [(b"OpusHead", "Opus"), (b"Speex   ", "Speex"), (b"\x7FFLAC", t!("a FLAC inside an Ogg"))];
    kinds.iter().find(|(signature, _)| packet.starts_with(signature)).map(|&(_, name)| name)
}
