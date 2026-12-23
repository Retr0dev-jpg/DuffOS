//! Writes Ogg Vorbis by chance: every kind of book, floor, residue and mapping there is,
//! which no program that makes music uses all of, on pages of every size. What is in the
//! packets is noise. What it sounds like is asked of ffmpeg (programs.rs); here it only has
//! to be whole.

use duffos_audio::SILENCE;
use duffos_media::{MediaError, open};

use crate::{Random, heard, rest};

/// Bits, the lowest one of each byte first.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    count: usize,
}

impl Bits {
    fn put(&mut self, value: u32, bits: u32) {
        for bit in 0..bits {
            if self.count.is_multiple_of(8) {
                self.bytes.push(0);
            }
            *self.bytes.last_mut().unwrap() |= ((value >> bit & 1) as u8) << (self.count % 8);
            self.count += 1;
        }
    }
}

fn width(number: usize) -> u32 {
    usize::BITS - number.leading_zeros()
}

struct Book {
    dimensions: usize,
    /// For each number its code, the first bit being the lowest one, and how long that is.
    codes: Vec<Option<(u32, u32)>>,
}

impl Book {
    /// One with `used` numbers of `entries`.
    fn write(random: &mut Random, bits: &mut Bits, dimensions: usize, entries: usize, used: usize, has_values: bool) -> Self {
        bits.put(0x56_4342, 24);
        bits.put(dimensions as u32, 16);
        bits.put(entries as u32, 24);
        // A tree that grows at any of its ends.
        let mut lengths = vec![0u32];
        while lengths.len() < used {
            // Once in a while the same one again, so that some codes are very long.
            let at = if random.is_one_in(3) { lengths.len() - 1 } else { random.below(lengths.len()) };
            if lengths[at] < 32 {
                lengths[at] += 1;
                lengths.push(lengths[at]);
            }
        }
        if used == 1 {
            lengths[0] = 1;
        }
        let is_ordered = used == entries && random.is_one_in(3);
        if is_ordered {
            lengths.sort_unstable();
            bits.put(1, 1);
            bits.put(lengths[0] - 1, 5);
            let mut at = 0;
            for length in lengths[0].. {
                let count = lengths[at..].iter().filter(|&&one| one == length).count();
                bits.put(count as u32, width(entries - at));
                at += count;
                if at == entries {
                    break;
                }
            }
        } else {
            lengths.resize(entries, 0);
            for at in (1..entries).rev() {
                lengths.swap(at, random.below(at + 1));
            }
            bits.put(0, 1);
            let is_sparse = used < entries;
            bits.put(is_sparse.into(), 1);
            for &length in &lengths {
                if is_sparse {
                    bits.put((length > 0).into(), 1);
                }
                if length > 0 {
                    bits.put(length - 1, 5);
                }
            }
        }

        // A code is the first one that is free, tried out one after the other. A code is kept
        // as the place of its beginning in all there are.
        let mut taken: Vec<(u64, u64)> = Vec::new();
        let codes = lengths.iter().map(|&length| {
            if length == 0 {
                return None;
            }
            let size = 1u64 << (32 - length);
            let mut from = 0;
            for &(begin, end) in &taken {
                if from + size <= begin {
                    break;
                }
                from = end.next_multiple_of(size);
            }
            let place = taken.partition_point(|&(begin, _)| begin < from);
            taken.insert(place, (from, from + size));
            Some(((from as u32).reverse_bits(), length))
        });
        let codes = codes.collect();

        if has_values {
            let is_grid = random.is_one_in(2);
            bits.put(if is_grid { 1 } else { 2 }, 4);
            let digits = 1 + random.below(8) as u32;
            // With few digits, so that all sums are exact. Of two channels that are a pair it
            // matters whether a sum is a little more than nothing or a little less, and that
            // must not depend on how somebody rounds.
            let step = 0.5f64.powi((digits + 3) as i32 + random.below(5) as i32) * (8 + random.below(8)) as f64 / 8.0;
            bits.put(packed(-step * f64::from(1u32 << (digits - 1))), 32);
            bits.put(packed(step), 32);
            bits.put(digits - 1, 4);
            bits.put(random.is_one_in(4).into(), 1);
            let count = if is_grid { (1..=entries).take_while(|root| root.pow(dimensions as u32) <= entries).last().unwrap() } else { entries * dimensions };
            (0..count).for_each(|_| bits.put(random.any() as u32, digits));
        } else {
            bits.put(0, 4);
        }
        Self { dimensions, codes }
    }

    /// Writes one of the numbers below `end`, and says which one. There has to be one.
    fn put(&self, random: &mut Random, bits: &mut Bits, end: usize) -> usize {
        loop {
            let number = random.below(end.min(self.codes.len()));
            if let Some((code, length)) = self.codes[number] {
                bits.put(code, length);
                return number;
            }
        }
    }
}

/// A number with a point as Vorbis writes it.
fn packed(value: f64) -> u32 {
    let exponent = value.abs().log2().floor() as i32 - 20;
    let digits = (value.abs() * 2f64.powi(-exponent)) as u32;
    u32::from(value < 0.0) << 31 | ((exponent + 788) as u32) << 21 | digits
}

struct Kind {
    count: usize,
    digits: u32,
    master: usize,
    books: Vec<Option<usize>>,
}

struct Floor {
    groups: Vec<usize>,
    kinds: Vec<Kind>,
    range: usize,
}

impl Floor {
    /// The first books have no values and at most 60 numbers.
    fn write(random: &mut Random, bits: &mut Bits, books: usize) -> Self {
        bits.put(1, 16);
        let kinds: Vec<Kind> = (0..1 + random.below(3))
            .map(|_| {
                let (digits, master) = (random.below(4) as u32, random.below(books));
                let books = (0..1 << digits).map(|_| (!random.is_one_in(4)).then(|| random.below(books))).collect();
                Kind { count: 1 + random.below(8), digits, master, books }
            })
            .collect();
        let mut groups: Vec<usize> = (0..random.below(7)).map(|_| random.below(kinds.len())).collect();
        // The kinds that exist are those up to the highest one that is used.
        groups.push(kinds.len() - 1);
        bits.put(groups.len() as u32, 5);
        groups.iter().for_each(|&group| bits.put(group as u32, 4));
        for kind in &kinds {
            bits.put(kind.count as u32 - 1, 3);
            bits.put(kind.digits, 2);
            if kind.digits > 0 {
                bits.put(kind.master as u32, 8);
            }
            kind.books.iter().for_each(|book| bits.put(book.map_or(0, |book| book as u32 + 1), 8));
        }
        let factor = random.below(4);
        bits.put(factor as u32, 2);
        let digits = 7 + random.below(6) as u32;
        bits.put(digits, 4);
        let mut points = vec![0, 1 << digits];
        for _ in 0..groups.iter().map(|&group| kinds[group].count).sum() {
            let point = std::iter::repeat_with(|| random.below(1 << digits)).find(|point| !points.contains(point)).unwrap();
            points.push(point);
            bits.put(point as u32, digits);
        }
        Self { groups, kinds, range: [256, 128, 86, 64][factor] }
    }

    /// Writes a curve, and says whether there is one.
    fn put(&self, random: &mut Random, bits: &mut Bits, books: &[Book]) -> bool {
        let is_heard = !random.is_one_in(6);
        bits.put(is_heard.into(), 1);
        if is_heard {
            for _ in 0..2 {
                bits.put(random.below(self.range) as u32, width(self.range - 1));
            }
            for &group in &self.groups {
                let kind = &self.kinds[group];
                let mut choice = if kind.digits > 0 { books[kind.master].put(random, bits, usize::MAX) } else { 0 };
                for _ in 0..kind.count {
                    if let Some(book) = kind.books[choice % (1 << kind.digits)] {
                        books[book].put(random, bits, self.range);
                    }
                    choice >>= kind.digits;
                }
            }
        }
        is_heard
    }
}

struct Residue {
    kind: u32,
    begin: usize,
    end: usize,
    stretch: usize,
    class_book: usize,
    classes: Vec<[Option<usize>; 8]>,
}

impl Residue {
    /// The books from `values` on have some.
    fn write(random: &mut Random, bits: &mut Bits, books: &[Book], values: usize, channels: usize) -> Self {
        let kind = random.below(3) as u32;
        // Where the channels are together, each has as much of a stretch as the others: no
        // program writes anything else, and what the description says about it is not what
        // its own decoder does. 840 can be divided by all numbers up to eight.
        let (stretch, begin) = if kind == 2 && channels > 2 { (840, 840 * random.below(2)) } else { (8 * (1 + random.below(12)), random.below(3) * 4 * random.below(10)) };
        let end = begin + stretch * random.below(100);
        // As many classes as the book can tell apart.
        let class_book = random.below(values);
        let most = (1..=8).take_while(|classes: &usize| classes.pow(books[class_book].dimensions as u32) <= books[class_book].codes.len()).last().unwrap();
        let mut classes: Vec<[Option<usize>; 8]> = (0..1 + random.below(most))
            .map(|_| core::array::from_fn(|_| random.is_one_in(4).then(|| values + random.below(books.len() - values))))
            .collect();
        // A residue that never has anything is another thing no program writes. There the
        // decoder of those who made Vorbis does not even look for the classes.
        classes[0][random.below(8)] = Some(values);
        bits.put(kind, 16);
        bits.put(begin as u32, 24);
        bits.put(end as u32, 24);
        bits.put(stretch as u32 - 1, 24);
        bits.put(classes.len() as u32 - 1, 6);
        bits.put(class_book as u32, 8);
        for class in &classes {
            let passes = (0..8).filter(|&pass| class[pass].is_some()).fold(0, |passes, pass| passes | 1 << pass);
            bits.put(passes & 7, 3);
            bits.put((passes > 7).into(), 1);
            if passes > 7 {
                bits.put(passes >> 3, 5);
            }
        }
        classes.iter().flatten().flatten().for_each(|&book| bits.put(book as u32, 8));
        Self { kind, begin, end, stretch, class_book, classes }
    }

    fn put(&self, random: &mut Random, bits: &mut Bits, books: &[Book], channels: &[bool], length: usize) {
        if !channels.contains(&true) {
            return;
        }
        let (rows, all) = if self.kind == 2 { (vec![true], length * channels.len()) } else { (channels.to_vec(), length) };
        let stretches = (self.end.min(all) - self.begin.min(all)) / self.stretch;
        let class_book = &books[self.class_book];
        let numbers = self.classes.len().pow(class_book.dimensions as u32);
        let mut class_of = vec![vec![0; rows.len()]; stretches + class_book.dimensions];
        for pass in 0..8 {
            for from in (0..stretches).step_by(class_book.dimensions) {
                for row in (0..rows.len()).filter(|&row| pass == 0 && rows[row]) {
                    let mut number = class_book.put(random, bits, numbers);
                    for at in (from..from + class_book.dimensions).rev() {
                        class_of[at][row] = number % self.classes.len();
                        number /= self.classes.len();
                    }
                }
                for class_of in &class_of[from..(from + class_book.dimensions).min(stretches)] {
                    for row in (0..rows.len()).filter(|&row| rows[row]) {
                        if let Some(book) = self.classes[class_of[row]][pass] {
                            for _ in 0..self.stretch / books[book].dimensions {
                                books[book].put(random, bits, usize::MAX);
                            }
                        }
                    }
                }
            }
        }
    }
}

struct Mapping {
    pairs: Vec<(usize, usize)>,
    part_of: Vec<usize>,
    parts: Vec<(usize, usize)>,
}

impl Mapping {
    fn write(random: &mut Random, bits: &mut Bits, channels: usize, floors: usize, residues: usize) -> Self {
        let parts: Vec<(usize, usize)> = (0..1 + random.below(3)).map(|_| (random.below(floors), random.below(residues))).collect();
        let count = if channels > 1 { random.below(4) } else { 0 };
        let pairs: Vec<(usize, usize)> = (0..count)
            .map(|_| {
                let first = random.below(channels);
                (first, (first + 1 + random.below(channels - 1)) % channels)
            })
            .collect();
        let part_of: Vec<usize> = (0..channels).map(|_| random.below(parts.len())).collect();
        bits.put(0, 16);
        bits.put((parts.len() > 1).into(), 1);
        if parts.len() > 1 {
            bits.put(parts.len() as u32 - 1, 4);
        }
        bits.put((!pairs.is_empty()).into(), 1);
        if !pairs.is_empty() {
            bits.put(pairs.len() as u32 - 1, 8);
            pairs.iter().flat_map(|&(first, second)| [first, second]).for_each(|channel| bits.put(channel as u32, width(channels - 1)));
        }
        bits.put(0, 2);
        if parts.len() > 1 {
            part_of.iter().for_each(|&part| bits.put(part as u32, 4));
        }
        for &(floor, residue) in &parts {
            bits.put(0, 8);
            bits.put(floor as u32, 8);
            bits.put(residue as u32, 8);
        }
        Self { pairs, part_of, parts }
    }
}

/// A page, or one of the parts of a packet on it.
pub fn page(flags: u8, place: i64, stream: u32, number: u32, pieces: &[u8], body: &[u8]) -> Vec<u8> {
    let numbers = [&place.to_le_bytes()[..], &stream.to_le_bytes(), &number.to_le_bytes(), &[0; 4]].concat();
    let mut page = [b"OggS\0", &[flags][..], &numbers, &[pieces.len() as u8], pieces, body].concat();
    put_sum(&mut page);
    page
}

/// The checksum of a page, made while its own place is empty.
fn put_sum(page: &mut [u8]) {
    page[22..26].fill(0);
    let sum = page.iter().fold(0u32, |sum, &byte| (0..8).fold(sum ^ u32::from(byte) << 24, |sum, _| if sum >> 31 != 0 { sum << 1 ^ 0x04C1_1DB7 } else { sum << 1 }));
    page[22..26].copy_from_slice(&sum.to_le_bytes());
}

/// Gives all pages from the front on the right checksum.
pub fn mend(bytes: &mut [u8]) {
    let mut rest = bytes;
    while rest.starts_with(b"OggS") && rest.len() > 27 {
        let pieces = usize::from(rest[26]);
        let length = 27 + pieces + rest[27..].iter().take(pieces).map(|&piece| usize::from(piece)).sum::<usize>();
        let Some((page, behind)) = rest.split_at_mut_checked(length) else {
            return;
        };
        put_sum(page);
        rest = behind;
    }
}

/// Puts packets on pages, as many as `pieces` says at the most, and begins a new one where
/// a packet is the last one of its page. Each packet comes with the place at its end.
fn pages(random: &mut Random, stream: u32, number: &mut u32, packets: &[(Vec<u8>, i64, bool)], most: usize, flags: (u8, u8)) -> Vec<Vec<u8>> {
    let mut done = Vec::new();
    let (mut pieces, mut body, mut place, mut is_continued) = (Vec::new(), Vec::new(), -1, false);
    let mut limit = 1 + random.below(most);
    let count = packets.len();
    for (index, (packet, end, is_last)) in packets.iter().enumerate() {
        let lengths: Vec<u8> = packet.chunks(255).map(|piece| piece.len() as u8).chain(packet.len().is_multiple_of(255).then_some(0)).collect();
        let mut at = 0;
        for (piece, &length) in lengths.iter().enumerate() {
            pieces.push(length);
            body.extend(&packet[at..at + usize::from(length)]);
            at += usize::from(length);
            let is_end = piece + 1 == lengths.len();
            if is_end {
                place = *end;
            }
            if pieces.len() == limit || is_end && (*is_last || index + 1 == count) {
                let begin = if done.is_empty() { flags.0 } else { 0 };
                let end = if index + 1 == count && is_end { flags.1 } else { 0 };
                done.push(page(begin | end | u8::from(is_continued), place, stream, *number, &pieces, &body));
                *number += 1;
                (place, is_continued) = (-1, !is_end);
                pieces.clear();
                body.clear();
                limit = 1 + random.below(most);
            }
        }
    }
    done
}

pub struct Made {
    /// The pages, of which the first ones are the head.
    pub pages: Vec<Vec<u8>>,
    pub head: usize,
    pub channels: usize,
    pub rate: u32,
    /// How many moments are heard.
    pub frames: usize,
}

impl Made {
    pub fn bytes(&self) -> Vec<u8> {
        self.pages.concat()
    }
}

/// Makes a file, with `extra` as its comments.
pub fn make(random: &mut Random, extra: &[&[u8]]) -> Made {
    let channels = if random.is_one_in(2) { 2 } else { 1 + random.below(8) };
    let rate: u32 = [8000, 22_050, 44_100, 48_000][random.below(4)];
    let sizes = {
        let two = [6 + random.below(8), 6 + random.below(8)];
        [two[0].min(two[1]), two[0].max(two[1])]
    };
    let mut head = b"\x01vorbis\0\0\0\0".to_vec();
    head.push(channels as u8);
    head.extend(rate.to_le_bytes());
    head.extend([0; 12]);
    head.extend([(sizes[0] | sizes[1] << 4) as u8, 1]);
    let low = |text: &[u8]| [&(text.len() as u32).to_le_bytes(), text].concat();
    let mut comments = [&b"\x03vorbis"[..], &low(b"nobody"), &(extra.len() as u32).to_le_bytes()].concat();
    extra.iter().for_each(|line| comments.extend(low(line)));
    comments.push(1);

    let mut bits = Bits::default();
    b"\x05vorbis".iter().for_each(|&byte| bits.put(byte.into(), 8));
    let (plain, valued) = (2 + random.below(4), 1 + random.below(5));
    bits.put((plain + valued) as u32 - 1, 8);
    let books: Vec<Book> = (0..plain + valued)
        .map(|index| {
            let has_values = index >= plain;
            let dimensions = if has_values { 1 << random.below(4) } else { 1 + random.below(4) };
            let entries = if has_values { 1 + random.below(300) } else { 1 + random.below(60) };
            // All of them, so that every number that is needed can be written.
            let used = if has_values && random.is_one_in(2) { 1 + random.below(entries) } else { entries };
            Book::write(random, &mut bits, dimensions, entries, used, has_values)
        })
        .collect();
    bits.put(0, 6);
    bits.put(0, 16);
    let floor_count = 1 + random.below(3);
    bits.put(floor_count as u32 - 1, 6);
    let floors: Vec<Floor> = (0..floor_count).map(|_| Floor::write(random, &mut bits, plain)).collect();
    let residue_count = 1 + random.below(3);
    bits.put(residue_count as u32 - 1, 6);
    let residues: Vec<Residue> = (0..residue_count).map(|_| Residue::write(random, &mut bits, &books, plain, channels)).collect();
    let mapping_count = 1 + random.below(3);
    bits.put(mapping_count as u32 - 1, 6);
    let mappings: Vec<Mapping> = (0..mapping_count).map(|_| Mapping::write(random, &mut bits, channels, floor_count, residue_count)).collect();
    let modes: Vec<(usize, usize)> = (0..1 + random.below(5)).map(|_| (random.below(2), random.below(mapping_count))).collect();
    bits.put(modes.len() as u32 - 1, 6);
    for &(is_long, mapping) in &modes {
        bits.put(is_long as u32, 1);
        bits.put(0, 32);
        bits.put(mapping as u32, 8);
    }
    bits.put(1, 1);
    let setup = bits.bytes;

    let chosen: Vec<usize> = (0..2 + random.below(60)).map(|_| random.below(modes.len())).collect();
    let length = |packet: usize| 1usize << sizes[modes[chosen[packet]].0];
    let mut all = 0;
    let mut packets = Vec::new();
    for (packet, &mode) in chosen.iter().enumerate() {
        let (is_long, mapping) = modes[mode];
        let mapping = &mappings[mapping];
        let mut bits = Bits::default();
        bits.put(0, 1);
        bits.put(mode as u32, width(modes.len() - 1));
        if is_long == 1 {
            let is_long = |packet: usize| chosen.get(packet).is_none_or(|&mode| modes[mode].0 == 1);
            bits.put(is_long(packet.wrapping_sub(1)).into(), 1);
            bits.put(is_long(packet + 1).into(), 1);
        }
        let mut is_heard: Vec<bool> = (0..channels).map(|channel| floors[mapping.parts[mapping.part_of[channel]].0].put(random, &mut bits, &books)).collect();
        for &(first, second) in &mapping.pairs {
            let either = is_heard[first] || is_heard[second];
            (is_heard[first], is_heard[second]) = (either, either);
        }
        for (part, &(_, residue)) in mapping.parts.iter().enumerate() {
            let own: Vec<bool> = (0..channels).filter(|&channel| mapping.part_of[channel] == part).map(|channel| is_heard[channel]).collect();
            residues[residue].put(random, &mut bits, &books, &own, length(packet) / 2);
        }
        if packet > 0 {
            all += (length(packet - 1) + length(packet)) / 4;
        }
        packets.push((bits.bytes, all as i64, false));
    }

    let mut number = 0;
    let mut done = pages(random, 7, &mut number, &[(head, 0, true)], 1, (2, 0));
    done.extend(pages(random, 7, &mut number, &[(comments, 0, false), (setup, 0, true)], 255, (0, 0)));
    let head = done.len();
    // The sound may end in the middle of the last packet.
    let cut = random.below(length(chosen.len() - 1) / 4 + 1).min(all - 1);
    packets.last_mut().unwrap().1 -= cut as i64;
    let most = [1, 10, 255][random.below(3)];
    done.extend(pages(random, 7, &mut number, &packets, most, (0, 4)));
    Made { pages: done, head, channels, rate, frames: all - cut }
}

/// The largest file of codes that is taken: eight channels, the longest blocks, and two
/// books with so many numbers of so many bits, whose values are said to be `values`. The
/// packets are all ones.
pub fn largest(bits_of_code: u32, values: u32) -> Vec<u8> {
    let mut head = b"\x01vorbis\0\0\0\0\x08".to_vec();
    head.extend(48_000u32.to_le_bytes());
    head.extend([0; 12]);
    head.extend([0xDD, 1]);
    let mut bits = Bits::default();
    b"\x05vorbis".iter().for_each(|&byte| bits.put(byte.into(), 8));
    bits.put(1, 8);
    for kind in [0, 2] {
        bits.put(0x56_4342, 24);
        bits.put(if kind == 0 { 1 } else { values }, 16);
        bits.put(1 << bits_of_code, 24);
        // All codes have the same length.
        bits.put(1, 1);
        bits.put(bits_of_code - 1, 5);
        bits.put(1 << bits_of_code, bits_of_code + 1);
        bits.put(kind, 4);
        if kind == 2 {
            [packed(0.001), packed(0.001)].into_iter().for_each(|number| bits.put(number, 32));
            bits.put(0, 5);
            (0..values << bits_of_code).for_each(|_| bits.put(1, 1));
        }
    }
    bits.put(0, 6 + 16);
    // A floor that is one line.
    [(0, 6), (1, 16), (0, 5), (0, 2), (12, 4)].into_iter().for_each(|(number, count)| bits.put(number, count));
    // A residue with one class for every value, and all passes.
    [(0, 6), (2, 16), (0, 24), (1 << 16, 24), (0, 24), (0, 6), (0, 8), (7, 3), (1, 1), (31, 5)].into_iter().for_each(|(number, count)| bits.put(number, count));
    (0..8).for_each(|_| bits.put(1, 8));
    // One way of putting them together, with nothing in it, and one kind of blocks.
    [(0, 6 + 16), (0, 1 + 1 + 2), (0, 24)].into_iter().for_each(|(number, count)| bits.put(number, count));
    [(0, 6), (1, 1), (0, 32), (0, 8), (1, 1)].into_iter().for_each(|(number, count)| bits.put(number, count));

    let mut packet = vec![0xFF; 200_000];
    packet[0] = 0xFE;
    let comments = b"\x03vorbis\0\0\0\0\0\0\0\0\x01".to_vec();
    let mut random = Random::new(1);
    let mut number = 0;
    let mut done = pages(&mut random, 7, &mut number, &[(head, 0, true)], 1, (2, 0));
    done.extend(pages(&mut random, 7, &mut number, &[(comments, 0, false), (bits.bytes, 0, true)], 255, (0, 0)));
    let packets: Vec<_> = (0..4).map(|index| (packet.clone(), 4096 * index, false)).collect();
    done.extend(pages(&mut random, 7, &mut number, &packets, 255, (0, 4)));
    done.concat()
}

#[test]
fn files_made_by_chance_are_whole() {
    let mut random = Random::new(20);
    for _ in 0..200 {
        let made = make(&mut random, &[b"TITLE=One", b"ARTIST=Two"]);
        let bytes = made.bytes();
        let (info, frames) = heard(&bytes).unwrap();
        assert_eq!((info.rate, usize::from(info.channels), info.frames, info.format), (made.rate, made.channels, Some(made.frames as u64), "Ogg Vorbis"));
        assert_eq!((info.tags.title.as_deref(), info.tags.artist.as_deref()), (Some("One"), Some("Two")));
        assert_eq!(frames.len(), made.frames);
        let mut source = open(Box::new(bytes)).unwrap();
        for _ in 0..5 {
            let place = random.below(made.frames + 1);
            assert_eq!(source.seek(place as u64), Ok(place as u64));
            assert!(rest(&mut *source).unwrap() == frames[place..], "{place} of {}", made.frames);
        }
    }
}

/// If a page is lost, what was on it is silent, and everything else is heard at its place.
#[test]
fn a_lost_page_is_silent() {
    let mut random = Random::new(21);
    let mut silent = 0;
    for _ in 0..200 {
        let made = make(&mut random, &[]);
        let count = made.pages.len() - made.head;
        if count < 6 {
            continue;
        }
        let whole = heard(&made.bytes()).unwrap().1;
        // Gone, or with a wrong bit. If the first one is not there at all, nothing says that
        // it ever was.
        let is_gone = random.is_one_in(2);
        let lost = made.head + if is_gone { 1 + random.below(count - 3) } else { random.below(count - 2) };
        let mut pages = made.pages.clone();
        if is_gone {
            pages.remove(lost);
        } else {
            let at = random.below(pages[lost].len());
            pages[lost][at] ^= 1 << random.below(8);
        }
        let bytes = pages.concat();
        let (info, frames) = heard(&bytes).unwrap();
        assert_eq!((info.frames, frames.len()), (Some(whole.len() as u64), whole.len()));
        // What is wrong lies between two places, and up to the second one it is silent, but
        // for what the packets in front of the page have brought.
        let same = |(one, two): (&[i16; 2], &[i16; 2])| one == two;
        let from = frames.iter().zip(&whole).take_while(|&pair| same(pair)).count();
        let to = frames.len() - frames.iter().rev().zip(whole.iter().rev()).take_while(|&pair| same(pair)).count();
        // But if it is not known before the last page where the sound goes on, it may be a
        // little beside its place: that page only says where it ends, which may be in the middle
        // of a packet.
        assert!(to == frames.len() || frames[from.min(to)..to].iter().all(|&frame| frame == SILENCE), "{from}, {to}, {}", frames.len());
        silent += usize::from(from < to);

        let mut source = open(Box::new(bytes)).unwrap();
        for _ in 0..3 {
            let place = random.below(frames.len());
            source.seek(place as u64).unwrap();
            assert!(rest(&mut *source).unwrap() == frames[place..], "{place}");
        }
    }
    assert!(silent > 30, "{silent}");
}

/// The first page of what somebody has recorded from a radio says that hours have passed.
#[test]
fn a_sound_that_was_cut_out_begins_at_nothing() {
    let mut random = Random::new(22);
    let made = std::iter::repeat_with(|| make(&mut random, &[])).find(|made| made.pages.len() - made.head > 10).unwrap();
    let whole = heard(&made.bytes()).unwrap().1;
    for lost in 1..5 {
        let pages = [&made.pages[..made.head], &made.pages[made.head + lost..]].concat().concat();
        let (info, frames) = heard(&pages).unwrap();
        assert_eq!(info.frames, Some(frames.len() as u64));
        assert!(whole.ends_with(&frames), "{lost}");
    }
}

/// Two files one behind the other that have the same number for their streams, so that
/// nothing tells them apart from behind: what was said to be the length is what comes out,
/// and it begins with the first one.
#[test]
fn two_files_with_one_number_are_as_long_as_they_say() {
    let mut random = Random::new(24);
    for _ in 0..100 {
        let [first, second] = [0; 2].map(|_| make(&mut random, &[]));
        let (info, frames) = heard(&[first.bytes(), second.bytes()].concat()).unwrap();
        assert_eq!((info.frames, frames.len()), (Some(second.frames as u64), second.frames));
        let whole = heard(&first.bytes()).unwrap().1;
        let both = whole.len().min(frames.len());
        assert!(frames[..both] == whole[..both]);
        // The last packet of the first one may bring some more than belongs to it.
        assert!(frames[both..].iter().skip(8192 / 4).all(|&frame| frame == SILENCE));
    }
}

/// Other streams on pages between, as a film has them, and another sound behind the first.
#[test]
fn other_streams_are_passed_over() {
    let mut random = Random::new(23);
    for _ in 0..20 {
        let made = make(&mut random, &[]);
        let whole = heard(&made.bytes()).unwrap();
        let film = |flags: u8, number: usize| page(flags, 0, 8, number as u32, &[100], &[b"\x80theora", &[number as u8; 93][..]].concat());
        let mut mixed = if random.is_one_in(2) { vec![film(2, 0), made.pages[0].clone()] } else { vec![made.pages[0].clone(), film(2, 0)] };
        for (number, page) in made.pages[1..].iter().enumerate() {
            mixed.extend([page.clone(), film(0, number + 1)]);
        }
        assert!(heard(&mixed.concat()).unwrap() == whole);
        let other = make(&mut random, &[]);
        let other: Vec<u8> = other.pages.iter().flat_map(|bytes| {
            let mut bytes = bytes.clone();
            bytes[14] = 9;
            let pieces = usize::from(bytes[26]);
            page(bytes[5], i64::from_le_bytes(bytes[6..14].try_into().unwrap()), 9, u32::from_le_bytes(bytes[18..22].try_into().unwrap()), &bytes[27..27 + pieces], &bytes[27 + pieces..])
        }).collect();
        assert!(heard(&[made.bytes(), other].concat()).unwrap() == whole);
    }
    assert_eq!(heard(&page(2, 0, 8, 0, &[7], b"\x80theora")).err(), Some(MediaError::NotSupported("Ogg")));
}
