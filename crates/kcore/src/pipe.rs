//! What a pipe holds, and who has to be told when that changes.
//!
//! A pipe has two ends. What is written at the one is read at the other, once and in its order. It
//! holds so much at a time; whoever wants to write more waits for room, and whoever reads waits
//! as long as nothing is there. That is over when the other end is closed: a reader then finds what is
//! left, and after that the end; a writer is told that nobody reads any more.
//!
//! Nothing waits in here. Every answer says whether there is somebody to be woken for it, and
//! whoever asks and gets nothing has said with that what he waits for. As both happens in one
//! step, with the pipe in the hand, neither side can miss the other.
//!
//! A pipe that behaves like a terminal hands out one line at a time, as somebody types them. A
//! program that reads one and then starts another one, which goes on reading, leaves that one all
//! that comes behind it.

/// What somebody finds who wants to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum There {
    /// So many bytes, one at least.
    Bytes(usize),
    /// Nothing is left, and nothing comes any more.
    End,
    /// Nothing yet. If `is_new`, nobody has asked for something since the last time that
    /// something came: whoever wants to know that has to be woken.
    Nothing { is_new: bool },
}

/// What somebody finds who wants to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    /// All of it can be written, or has been.
    Enough,
    /// Not all of it goes in. As soon as it does [`Pipe::take`] says so.
    TooLittle,
    /// Nobody reads any more.
    Broken,
}

/// What is in a pipe, and what of it is still open.
#[derive(Debug)]
pub struct Pipe<B> {
    /// All the room there is.
    bytes: B,
    /// Where that begins which was written first, and how much there is.
    first: usize,
    length: usize,
    is_by_lines: bool,
    has_reader: bool,
    has_writer: bool,
    /// The least room that somebody waits for who wants to write.
    awaited_room: usize,
    /// Somebody wanted to read since something was written last, and has found nothing.
    is_asked: bool,
}

impl<B: AsRef<[u8]> + AsMut<[u8]>> Pipe<B> {
    /// An empty pipe that holds as much as `room` is long, and has both its ends.
    pub fn new(room: B, is_by_lines: bool) -> Self {
        Self {
            bytes: room,
            first: 0,
            length: 0,
            is_by_lines,
            has_reader: true,
            has_writer: true,
            awaited_room: usize::MAX,
            is_asked: false,
        }
    }

    /// Whether it hands out one line at a time.
    pub fn is_by_lines(&self) -> bool {
        self.is_by_lines
    }

    /// How many bytes nobody has read yet.
    pub fn length(&self) -> usize {
        self.length
    }

    /// Whether somebody can still read, and whether somebody can still write.
    pub fn ends(&self) -> (bool, bool) {
        (self.has_reader, self.has_writer)
    }

    /// Whether somebody wanted to read since something was written last, and has found nothing.
    pub fn is_asked(&self) -> bool {
        self.is_asked && self.has_reader
    }

    /// Looks for whoever wants to read, and is told if there is nothing yet.
    pub fn look(&mut self) -> There {
        match (self.length, self.has_writer) {
            (0, false) => There::End,
            (0, true) => There::Nothing { is_new: !core::mem::replace(&mut self.is_asked, true) },
            _ => There::Bytes(self.piece()),
        }
    }

    /// How much a reader gets at once: all there is, or the first line with its end.
    fn piece(&self) -> usize {
        if !self.is_by_lines {
            return self.length;
        }
        let (one, other) = self.halves();
        let end = one.iter().chain(other).position(|byte| *byte == b'\n');
        end.map_or(self.length, |place| place + 1)
    }

    /// What there is, in the two pieces in which it lies.
    fn halves(&self) -> (&[u8], &[u8]) {
        let bytes = self.bytes.as_ref();
        let until_the_edge = self.length.min(bytes.len() - self.first);
        (&bytes[self.first..self.first + until_the_edge], &bytes[..self.length - until_the_edge])
    }

    /// Takes out what there is, or the first line, as much of it as goes into `buffer`. Returns how
    /// many bytes that were, and whether there is room now that somebody waits for.
    pub fn take(&mut self, buffer: &mut [u8]) -> (usize, bool) {
        let count = self.piece().min(buffer.len());
        let (one, other) = self.halves();
        let cut = one.len().min(count);
        buffer[..cut].copy_from_slice(&one[..cut]);
        buffer[cut..count].copy_from_slice(&other[..count - cut]);
        self.length -= count;
        // What is empty begins at the front again, and is then copied in one piece.
        self.first = if self.length == 0 { 0 } else { (self.first + count) % self.holds() };
        let is_awaited = count != 0 && self.room() >= self.awaited_room;
        if is_awaited {
            self.awaited_room = usize::MAX;
        }
        (count, is_awaited)
    }

    fn holds(&self) -> usize {
        self.bytes.as_ref().len()
    }

    fn room(&self) -> usize {
        self.holds() - self.length
    }

    /// Looks for whoever wants to write so many bytes, and is told if they do not go in. More than the
    /// pipe holds never do.
    pub fn look_for_room(&mut self, count: usize) -> Room {
        if !self.has_reader {
            return Room::Broken;
        }
        if self.room() >= count {
            return Room::Enough;
        }
        self.awaited_room = self.awaited_room.min(count);
        Room::TooLittle
    }

    /// Writes all of `data`, or nothing. If it was written there is something to read.
    pub fn put(&mut self, data: &[u8]) -> Room {
        let room = self.look_for_room(data.len());
        if room == Room::Enough && !data.is_empty() {
            let end = (self.first + self.length) % self.holds();
            let until_the_edge = data.len().min(self.holds() - end);
            let (one, other) = data.split_at(until_the_edge);
            let bytes = self.bytes.as_mut();
            bytes[end..end + one.len()].copy_from_slice(one);
            bytes[..other.len()].copy_from_slice(other);
            self.length += data.len();
            self.is_asked = false;
        }
        room
    }

    /// Nobody can read any more. What is in the pipe is lost.
    pub fn close_reader(&mut self) {
        self.has_reader = false;
        self.length = 0;
    }

    /// Nobody can write any more. What is in the pipe can still be read.
    pub fn close_writer(&mut self) {
        self.has_writer = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pipe(bytes: usize) -> Pipe<Vec<u8>> {
        Pipe::new(vec![0; bytes], false)
    }

    fn read(pipe: &mut Pipe<Vec<u8>>, most: usize) -> Vec<u8> {
        let mut buffer = vec![0; most];
        let (count, _) = pipe.take(&mut buffer);
        buffer.truncate(count);
        buffer
    }

    #[test]
    fn what_is_written_is_read_in_its_order() {
        let mut pipe = pipe(7);
        // Every way in which a piece can lie across the edge.
        let (mut written, mut expected) = (0, 0);
        for round in 0..200 {
            let data: Vec<u8> = (written..written + round % 5 + 1).map(|number| number as u8).collect();
            if pipe.put(&data) == Room::Enough {
                written += data.len();
            }
            for byte in read(&mut pipe, round % 4) {
                assert_eq!(byte, expected as u8);
                expected += 1;
            }
            assert_eq!(pipe.length(), written - expected);
        }
        assert!(expected > 200);
    }

    #[test]
    fn a_piece_goes_in_whole_or_not_at_all() {
        let mut pipe = pipe(8);
        assert_eq!(pipe.put(b"12345"), Room::Enough);
        assert_eq!(pipe.put(b"6789"), Room::TooLittle);
        assert_eq!(pipe.look(), There::Bytes(5));
        assert_eq!(pipe.put(b"678"), Room::Enough);
        assert_eq!(read(&mut pipe, 100), b"12345678");
        // More than there can ever be.
        assert_eq!(pipe.put(b"123456789"), Room::TooLittle);
    }

    #[test]
    fn whoever_waits_for_room_is_woken_as_soon_as_there_is_enough() {
        let mut pipe = pipe(8);
        assert_eq!(pipe.put(b"12345678"), Room::Enough);
        assert_eq!(pipe.look_for_room(6), Room::TooLittle);
        assert_eq!(pipe.look_for_room(3), Room::TooLittle);
        let mut two = [0; 2];
        assert_eq!(pipe.take(&mut two), (2, false));
        assert_eq!(pipe.take(&mut two), (2, true));
        // Whoever was woken for nothing says once more what he waits for.
        assert_eq!(pipe.take(&mut two), (2, false));
        assert_eq!(pipe.look_for_room(8), Room::TooLittle);
        assert_eq!(pipe.take(&mut two), (2, true));
        // From an empty pipe nothing is taken, and nobody is woken for that.
        assert_eq!(pipe.take(&mut two), (0, false));
    }

    #[test]
    fn it_says_once_that_somebody_waits_for_something() {
        let mut pipe = pipe(8);
        assert!(!pipe.is_asked());
        assert_eq!(pipe.look(), There::Nothing { is_new: true });
        assert_eq!(pipe.look(), There::Nothing { is_new: false });
        assert!(pipe.is_asked());
        assert_eq!(pipe.put(b""), Room::Enough);
        assert!(pipe.is_asked(), "nothing was written");
        assert_eq!(pipe.put(b"1"), Room::Enough);
        assert!(!pipe.is_asked());
        assert_eq!(pipe.look(), There::Bytes(1));
        assert!(!pipe.is_asked());
        assert_eq!(read(&mut pipe, 8), b"1");
        assert_eq!(pipe.look(), There::Nothing { is_new: true });
        pipe.close_reader();
        assert!(!pipe.is_asked());
    }

    #[test]
    fn a_terminal_hands_out_lines() {
        let mut pipe = Pipe::new(vec![0; 12], true);
        assert_eq!(pipe.put(b"..."), Room::Enough);
        assert_eq!(read(&mut pipe, 3), b"...");
        // The second line lies across the edge.
        assert_eq!(pipe.put(b"one\n"), Room::Enough);
        assert_eq!(pipe.put(b"two\n"), Room::Enough);
        assert_eq!(pipe.put(b"end"), Room::Enough);
        for line in [&b"one\n"[..], b"two\n", b"end"] {
            assert_eq!(pipe.look(), There::Bytes(line.len()));
            assert_eq!(read(&mut pipe, 100), line);
        }
        assert_eq!(pipe.look(), There::Nothing { is_new: true });
        // An empty line is one too.
        assert_eq!(pipe.put(b"\n\n"), Room::Enough);
        assert_eq!(pipe.look(), There::Bytes(1));
    }

    #[test]
    fn the_ends_go_one_by_one() {
        // The writer first: what he has written is still read.
        let mut pipe = pipe(8);
        assert_eq!(pipe.put(b"12"), Room::Enough);
        pipe.close_writer();
        assert_eq!(pipe.ends(), (true, false));
        assert_eq!(pipe.look(), There::Bytes(2));
        assert_eq!(read(&mut pipe, 8), b"12");
        assert_eq!((pipe.look(), pipe.look()), (There::End, There::End));
        assert!(!pipe.is_asked());
        // The reader first: nobody can write, not even nothing at all.
        let mut pipe = Pipe::new(vec![0; 8], false);
        assert_eq!(pipe.put(b"12"), Room::Enough);
        pipe.close_reader();
        assert_eq!(pipe.ends(), (false, true));
        assert_eq!((pipe.put(b"3"), pipe.put(b""), pipe.look_for_room(100)), (Room::Broken, Room::Broken, Room::Broken));
        assert_eq!(pipe.length(), 0);
    }
}
