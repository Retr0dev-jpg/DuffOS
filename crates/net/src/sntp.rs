//! The time from a server (SNTP, version 4): the question a client asks,
//! the answer read, and the answer a server gives.
//!
//! A packet is 48 bytes. A moment in it is 32 bits of seconds since the
//! start of 1900 and 32 bits of the parts of a second. Those seconds run
//! out in 2036; a moment whose highest bit is not set is taken to lie
//! after that, as the standard says a client should.

use crate::time::Date;

/// The port a time server listens on.
pub const PORT: u16 = 123;
/// The size of a question and of an answer.
pub const PACKET_BYTES: usize = 48;

/// The seconds from the start of 1900 to the start of 1970.
const FROM_1900_TO_1970: i64 = 2_208_988_800;
/// The seconds that 32 bits count.
const ERA: i64 = 1 << 32;

const MODE_CLIENT: u8 = 3;
const MODE_SERVER: u8 = 4;
const VERSION: u8 = 4;
/// The two highest bits of the first byte when the server has no time.
const NOT_IN_STEP: u8 = 3;

const RECEIVE: usize = 32;
const ORIGINATE: usize = 24;
const TRANSMIT: usize = 40;

/// The question of a client. `mark` is any number: the server sends it
/// back, which shows that the answer belongs to this question.
pub fn request(mark: u64) -> [u8; PACKET_BYTES] {
    let mut packet = [0u8; PACKET_BYTES];
    packet[0] = (VERSION << 3) | MODE_CLIENT;
    packet[TRANSMIT..TRANSMIT + 8].copy_from_slice(&mark.to_be_bytes());
    packet
}

/// What a server said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    /// Seconds since the start of 1970, in UTC.
    pub seconds: i64,
    /// The thousandths of a second on top of that.
    pub millis: u16,
    /// How far the server is from a clock that keeps the time itself:
    /// 1 has one beside it, 2 asks such a server, and so on.
    pub stratum: u8,
}

impl Answer {
    /// The moment as a date in UTC.
    pub fn date(&self) -> Option<Date> {
        Date::from_seconds(self.seconds)
    }
}

/// Why a packet is no answer to go by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerError {
    /// Fewer than 48 bytes.
    Short,
    /// Not the answer of a server.
    NotAnAnswer,
    /// It answers another question.
    WrongMark,
    /// The server says it does not know the time, or sends the client away.
    NoTime,
}

/// Seconds since 1970 and thousandths, from a moment as a packet holds it.
fn moment(field: &[u8]) -> (i64, u16) {
    let seconds = u32::from_be_bytes([field[0], field[1], field[2], field[3]]) as i64;
    let fraction = u32::from_be_bytes([field[4], field[5], field[6], field[7]]) as u64;
    // Before 2036 the highest bit is set; without it the count has begun
    // again.
    let since_1900 = if seconds & 0x8000_0000 != 0 { seconds } else { seconds + ERA };
    (since_1900 - FROM_1900_TO_1970, ((fraction * 1000) >> 32) as u16)
}

/// A moment as a packet holds it.
fn field_of(seconds: i64, millis: u16) -> [u8; 8] {
    let since_1900 = (seconds + FROM_1900_TO_1970).rem_euclid(ERA) as u32;
    let fraction = (((millis.min(999) as u64) << 32) / 1000) as u32;
    let mut field = [0u8; 8];
    field[..4].copy_from_slice(&since_1900.to_be_bytes());
    field[4..].copy_from_slice(&fraction.to_be_bytes());
    field
}

/// Reads the answer to the question that was asked with `mark`.
pub fn read_answer(packet: &[u8], mark: u64) -> Result<Answer, AnswerError> {
    if packet.len() < PACKET_BYTES {
        return Err(AnswerError::Short);
    }
    let (leap, mode, stratum) = (packet[0] >> 6, packet[0] & 7, packet[1]);
    if mode != MODE_SERVER {
        return Err(AnswerError::NotAnAnswer);
    }
    if packet[ORIGINATE..ORIGINATE + 8] != mark.to_be_bytes() {
        return Err(AnswerError::WrongMark);
    }
    let transmit = &packet[TRANSMIT..TRANSMIT + 8];
    if leap == NOT_IN_STEP || stratum == 0 || transmit.iter().all(|&byte| byte == 0) {
        return Err(AnswerError::NoTime);
    }
    let (seconds, millis) = moment(transmit);
    Ok(Answer {
        seconds,
        millis,
        stratum,
    })
}

/// The answer of a server that says it is `seconds` since 1970 and
/// `millis` thousandths. `None` if `request` is not a client's question.
pub fn answer(request: &[u8], seconds: i64, millis: u16) -> Option<[u8; PACKET_BYTES]> {
    if request.len() < PACKET_BYTES || request[0] & 7 != MODE_CLIENT {
        return None;
    }
    let version = (request[0] >> 3) & 7;
    let now = field_of(seconds, millis);
    let mut packet = [0u8; PACKET_BYTES];
    packet[0] = (version << 3) | MODE_SERVER;
    // Stratum 1: this server has the clock beside it.
    packet[1] = 1;
    packet[2] = request[2];
    // Precision: about a thousandth of a second (two to the power of -10).
    packet[3] = (-10i8) as u8;
    packet[12..16].copy_from_slice(b"LOCL");
    packet[16..24].copy_from_slice(&now);
    packet[ORIGINATE..ORIGINATE + 8].copy_from_slice(&request[TRANSMIT..TRANSMIT + 8]);
    packet[RECEIVE..RECEIVE + 8].copy_from_slice(&now);
    packet[TRANSMIT..TRANSMIT + 8].copy_from_slice(&now);
    Some(packet)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_48_bytes_with_the_mark_at_the_end() {
        let packet = request(0x0102_0304_0506_0708);
        assert_eq!(packet.len(), 48);
        assert_eq!(packet[0], 0x23, "no warning, version 4, a client");
        assert!(packet[1..40].iter().all(|&byte| byte == 0));
        assert_eq!(packet[40..], [1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn a_server_answers_and_the_client_reads_it() {
        let mark = 0xDEAD_BEEF_0000_0001;
        let seconds = Date {
            year: 2030,
            month: 1,
            day: 2,
            hour: 3,
            minute: 4,
            second: 5,
        }
        .to_seconds()
        .unwrap();
        let packet = answer(&request(mark), seconds, 250).unwrap();
        assert_eq!(packet[0], 0x24, "no warning, version 4, a server");
        let read = read_answer(&packet, mark).unwrap();
        assert_eq!(read.seconds, seconds);
        assert!((249..=250).contains(&read.millis), "{}", read.millis);
        assert_eq!(read.stratum, 1);
        assert_eq!(read.date().unwrap().to_string(), "2030-01-02 03:04:05");
    }

    #[test]
    fn a_known_moment_in_a_packet() {
        // 2026-12-10 12:34:56 UTC is 4005894896 seconds after 1900.
        let seconds = 1_796_906_096i64;
        assert_eq!(field_of(seconds, 0), [0xEE, 0xC5, 0x1A, 0xF0, 0, 0, 0, 0]);
        assert_eq!(moment(&[0xEE, 0xC5, 0x1A, 0xF0, 0x80, 0, 0, 0]), (seconds, 500));
    }

    #[test]
    fn the_count_begins_again_in_2036() {
        // The last second of the first count, and the first of the second.
        let last = Date {
            year: 2036,
            month: 2,
            day: 7,
            hour: 6,
            minute: 28,
            second: 15,
        }
        .to_seconds()
        .unwrap();
        assert_eq!(field_of(last, 0)[..4], [0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(field_of(last + 1, 0)[..4], [0, 0, 0, 0]);
        for seconds in [last - 1, last, last + 1, last + 86_400 * 365 * 30] {
            assert_eq!(moment(&field_of(seconds, 0)).0, seconds);
        }
    }

    #[test]
    fn what_is_no_answer() {
        let mark = 7;
        let good = answer(&request(mark), 1_796_906_096, 0).unwrap();
        assert!(read_answer(&good, mark).is_ok());
        assert_eq!(read_answer(&good[..47], mark), Err(AnswerError::Short));
        assert_eq!(read_answer(&good, mark + 1), Err(AnswerError::WrongMark));
        // The question itself, sent back.
        assert_eq!(read_answer(&request(mark), mark), Err(AnswerError::NotAnAnswer));
        // The server says it is not in step.
        let mut lost = good;
        lost[0] |= 0xC0;
        assert_eq!(read_answer(&lost, mark), Err(AnswerError::NoTime));
        // The server sends the client away ("kiss of death").
        let mut away = good;
        away[1] = 0;
        assert_eq!(read_answer(&away, mark), Err(AnswerError::NoTime));
        // No time in the answer.
        let mut empty = good;
        empty[40..].fill(0);
        assert_eq!(read_answer(&empty, mark), Err(AnswerError::NoTime));
        // A server does not answer what is no question.
        assert_eq!(answer(&good, 0, 0), None);
        assert_eq!(answer(&request(mark)[..40], 0, 0), None);
    }
}
