//! What ffmpeg writes is read here, and has to be heard as ffmpeg itself plays it; and
//! what this folder's own writer makes has to be right in the eyes of ffmpeg. Different
//! sounds for every number it begins with. If ffmpeg is not here, or another version of it,
//! all of it is passed over; the sounds in samples/ are read everywhere.

#![cfg(target_os = "linux")]

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use duffos_audio::convert::{Layout, Sample};
use duffos_media::{Frame, open};

use crate::{Random, difference, flac, heard, rest, vorbis};

/// How the version begins that the tests are held against. Where it is wrong itself they
/// make room for that, and another one is wrong in other places.
const VERSION: &str = "ffmpeg version 6.1";
/// What it has to be built with. Many are built without the one or the other.
const PARTS: [&str; 3] = ["--enable-libmp3lame", "--enable-libshine", "--enable-libvorbis"];

/// A folder of its own for each test, gone at its end. `None` if ffmpeg is not here.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Option<Self> {
        match Command::new("ffmpeg").arg("-version").output() {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                println!("ffmpeg is not here");
                return None;
            }
            found => {
                let said = String::from_utf8_lossy(&found.unwrap().stdout).into_owned();
                if !said.starts_with(VERSION) || !PARTS.iter().all(|part| said.contains(part)) {
                    println!("this ffmpeg is another one: {}", said.lines().next().unwrap_or_default());
                    return None;
                }
            }
        }
        let path = std::env::temp_dir().join(format!("duffos-media-{}-{name}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Some(Self(path))
    }

    /// Has ffmpeg make one file out of another. If it cannot, this is what it says.
    fn try_convert(&self, input: &[&str], options: &[String], output: &str) -> Result<Vec<u8>, String> {
        let mut command = Command::new("ffmpeg");
        command.current_dir(&self.0).args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y"]).args(input).args(options).arg(output);
        let done = command.output().unwrap();
        if !done.status.success() {
            return Err(format!("{command:?}: {}", String::from_utf8_lossy(&done.stderr)));
        }
        Ok(fs::read(self.0.join(output)).unwrap())
    }

    fn convert(&self, input: &[&str], options: &[String], output: &str) -> Vec<u8> {
        self.try_convert(input, options, output).unwrap_or_else(|error| panic!("{error}"))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|&word| word.to_owned()).collect()
}

/// A sound as samples of four bytes, written into a file.
fn write_raw(random: &mut Random, path: &Path, channels: usize, count: usize) {
    let channels: Vec<Vec<i64>> = (0..channels).map(|_| flac::channel(random, count, 24)).collect();
    let bytes: Vec<u8> = (0..count).flat_map(|at| channels.iter().flat_map(move |channel| ((channel[at] << 8) as i32).to_le_bytes())).collect();
    fs::write(path, bytes).unwrap();
}

/// What ffmpeg gives as samples, made into what is heard.
fn mixed(bytes: &[u8], sample: Sample, channels: usize) -> Vec<Frame> {
    let mut frames = Vec::new();
    Layout::new(sample, channels as u8).unwrap().read(bytes, &mut frames);
    frames
}

/// Files that lose nothing: every sample has to be the same.
fn compare_exact(seed: u64, count: usize) {
    let Some(folder) = Folder::new(&format!("exact-{seed}")) else {
        return;
    };
    let mut random = Random::new(seed);
    for _ in 0..count {
        let channels = if random.is_one_in(2) { 2 } else { 1 + random.below(8) };
        let rate = [8000, 11_025, 22_050, 44_100, 48_000, 96_000, 192_000][random.below(7)].to_string();
        let moments = 1 + random.below(50_000);
        write_raw(&mut random, &folder.path("in.raw"), channels, moments);
        let (mut options, name, sample) = if random.is_one_in(2) {
            let forms = [("u8", Sample::I32), ("s16le", Sample::I32), ("s24le", Sample::I32), ("s32le", Sample::I32), ("f32le", Sample::F32), ("f64le", Sample::F32)];
            let (form, sample) = forms[random.below(forms.len())];
            (words(&["-c:a", &format!("pcm_{form}")]), "out.wav", sample)
        } else {
            let level = random.below(13);
            let mut options = words(&["-c:a", "flac", "-sample_fmt", ["s16", "s32"][random.below(2)], "-compression_level", &level.to_string()]);
            if random.is_one_in(2) {
                options.extend(words(&["-frame_size", &(16 + random.below(8000)).to_string()]));
            }
            if random.is_one_in(2) {
                // Below level 3 ffmpeg writes frames for the other two that it cannot read
                // itself ("invalid subframe padding").
                let ways = if level < 3 { 2 } else { 4 };
                options.extend(words(&["-lpc_type", ["none", "fixed", "levinson", "cholesky"][random.below(ways)]]));
            }
            if random.is_one_in(2) {
                options.extend(words(&["-ch_mode", ["indep", "left_side", "right_side", "mid_side"][random.below(4)]]));
            }
            (options, "out.flac", Sample::I32)
        };
        options.extend(words(&["-metadata", "title=A title"]));
        let channel_count = channels.to_string();
        let bytes = folder.convert(&["-f", "s32le", "-ar", &rate, "-ac", &channel_count, "-i", "in.raw"], &options, name);
        let form = if sample == Sample::F32 { "f32le" } else { "s32le" };
        let mut theirs = folder.convert(&["-i", name], &words(&["-f", form]), "out.raw");
        if theirs.is_empty() && name == "out.flac" {
            // Once in a thousand times it does not find the frames it has written, if they are
            // very large. Then what it was given has to come out.
            let kept: i32 = if options.contains(&"s16".to_owned()) { !0xFFFF } else { !0 };
            let given = fs::read(folder.path("in.raw")).unwrap();
            theirs = given.as_chunks::<4>().0.iter().flat_map(|&sample| (i32::from_le_bytes(sample) & kept).to_le_bytes()).collect();
        }
        let expected = mixed(&theirs, sample, channels);

        let (info, frames) = heard(&bytes).unwrap_or_else(|error| panic!("{options:?}: {error}"));
        assert_eq!((info.frames, info.rate.to_string(), info.channels as usize), (Some(moments as u64), rate, channels), "{options:?}");
        assert_eq!(info.tags.title.as_deref(), Some("A title"));
        assert!(frames == expected, "{options:?}");
        let mut source = open(Box::new(bytes)).unwrap();
        let place = random.below(moments);
        source.seek(place as u64).unwrap();
        assert!(rest(&mut *source).unwrap() == expected[place..], "{options:?}, from {place} on");
    }
    println!("{count} files, all the same");
}

/// A sound that can be made smaller: tones that come and go, some hiss, and once in a while
/// a blow. In all channels something else.
fn write_music(random: &mut Random, path: &Path, channels: usize, count: usize) {
    let mut tones: Vec<[f64; 3]> = (0..channels).map(|_| [0.01 + random.below(1000) as f64 / 700.0, 0.0, 0.3]).collect();
    let mut bytes = Vec::new();
    for _ in 0..count {
        for tone in &mut tones {
            if random.is_one_in(3000) {
                *tone = [0.01 + random.below(1000) as f64 / 700.0, tone[1], 0.6 / (1 + random.below(20)) as f64];
            }
            tone[1] += tone[0];
            let blow = if random.is_one_in(5000) { 0.3 } else { 0.0 };
            let sample = tone[1].sin() * tone[2] + blow + random.below(100) as f64 / 10_000.0;
            bytes.extend(((sample * 32767.0) as i16).to_le_bytes());
        }
    }
    fs::write(path, bytes).unwrap();
}

/// Files that are smaller than their sound: as long as what went in where the file says how
/// long that was, and never more than a step or two beside what ffmpeg hears.
fn compare_smaller(seed: u64, count: usize) {
    let Some(folder) = Folder::new(&format!("smaller-{seed}")) else {
        return;
    };
    let mut random = Random::new(seed);
    let (mut refused, mut beside) = (0, 0);
    for _ in 0..count {
        let moments = 3000 + random.below(50_000);
        let is_mp3 = random.is_one_in(2);
        let (channels, rate, mut options) = if is_mp3 {
            let channels = 1 + random.below(2);
            // The rate of the sound, and how many thousand bits a second may have.
            let (rate, bits): (u32, &[u32]) = match random.below(9) {
                0 => (8000, &[8, 24, 64]),
                1 => (11_025, &[16, 32, 64]),
                2 => (12_000, &[16, 48, 64]),
                3 => (16_000, &[8, 64, 160]),
                4 => (22_050, &[32, 80, 160]),
                5 => (24_000, &[40, 112, 160]),
                6 => (32_000, &[64, 192, 320]),
                7 => (44_100, &[64, 128, 320]),
                _ => (48_000, &[96, 224, 320]),
            };
            // The second one refuses many of the small ones.
            let encoder = if rate >= 32_000 && random.is_one_in(2) { "libshine" } else { "libmp3lame" };
            let mut options = words(&["-c:a", encoder]);
            if encoder == "libmp3lame" && random.is_one_in(2) {
                options.extend(words(&["-q:a", &random.below(10).to_string()]));
            } else {
                options.extend(words(&["-b:a", &format!("{}k", bits[random.below(3)])]));
            }
            if encoder == "libmp3lame" {
                options.extend(words(&["-joint_stereo", &random.below(2).to_string(), "-reservoir", &random.below(2).to_string()]));
            }
            options.extend(words(&["-id3v2_version", &[0, 3, 4][random.below(3)].to_string(), "-write_id3v1", &random.below(2).to_string()]));
            (channels, rate, options)
        } else if random.is_one_in(4) {
            (2, 44_100, words(&["-c:a", "vorbis", "-strict", "-2", "-b:a", &format!("{}k", 32 + random.below(200))]))
        } else {
            let channels = if random.is_one_in(2) { 2 } else { 1 + random.below(8) };
            let rate = [8000, 11_025, 16_000, 22_050, 32_000, 44_100, 48_000, 96_000][random.below(8)];
            let quality = (random.below(12) as f64 - 1.0).to_string();
            (channels, rate, words(&["-c:a", "libvorbis", "-q:a", &quality, "-page_duration", &(20_000 + random.below(2_000_000)).to_string()]))
        };
        options.extend(words(&["-metadata", "title=A title"]));
        write_music(&mut random, &folder.path("in.raw"), channels, moments);
        let name = if is_mp3 { "out.mp3" } else { "out.ogg" };
        let bytes = match folder.try_convert(&["-f", "s16le", "-ar", &rate.to_string(), "-ac", &channels.to_string(), "-i", "in.raw"], &options, name) {
            Ok(bytes) => bytes,
            // Shine writes a frame now and then that ffmpeg takes for one of another kind.
            Err(error) if error.contains("free format output") => {
                refused += 1;
                continue;
            }
            Err(error) => panic!("{error}"),
        };
        let decoder = if is_mp3 { &["-c:a", "mp3float"] } else { &REFERENCE };
        let mut theirs = folder.convert(&[&decoder[..], &["-i", name]].concat(), &words(&["-f", "s16le"]), "out.raw");
        if !is_mp3 {
            theirs = in_order(&theirs, channels);
        }
        let mut expected = mixed(&theirs, Sample::I16, channels);

        let (info, mut frames) = heard(&bytes).unwrap_or_else(|error| panic!("{options:?}: {error}"));
        assert_eq!((info.frames, info.rate, usize::from(info.channels)), (Some(frames.len() as u64), rate, channels), "{options:?}");
        // Without the block in front ffmpeg does not write the one at the end either.
        assert_eq!(info.tags.title.is_some(), !options.join(" ").contains("-id3v2_version 0"), "{options:?}");
        let mut source = open(Box::new(bytes)).unwrap();
        let place = random.below(frames.len());
        source.seek(place as u64).unwrap();
        assert!(rest(&mut *source).unwrap() == frames[place..], "{options:?}, from {place} on");

        // Of Ogg the last packet, and where the sound ends in it, are seen by ffmpeg in
        // another way. In some MP3 of LAME it cuts nothing off at the end, though the file
        // says how much is too much; and it does not write more than a frame and 529 there,
        // where up to 46 more may be right. The other two encoders do not say how long it was.
        let (longer, allowed) = match options[1].as_str() {
            "libmp3lame" => (Some(46), 1152),
            "libvorbis" => (Some(0), 4096),
            "libshine" => (None, 0),
            _ => (None, 4096),
        };
        assert!(frames.len().abs_diff(expected.len()) <= allowed, "{options:?}: {}, {}", frames.len(), expected.len());
        assert!(longer.is_none_or(|longer| (moments..=moments + longer).contains(&frames.len())), "{options:?}: {}, {moments}", frames.len());
        let both = frames.len().min(expected.len());
        frames.truncate(both);
        expected.truncate(both);
        let difference = difference(&frames, &expected);
        if difference > 2 && is_mp3 {
            // The numbers of a frame come in groups of four at its end, and one that needs more
            // bits than there are does not count. If it is the last one that has a place at
            // all, ffmpeg takes it for sound: a very high tone, a hundredth of a second long.
            println!("{options:?}: {difference}");
            beside += 1;
        } else {
            assert!(difference <= 2, "{options:?}: {difference}");
        }
    }
    println!("{count} files that are smaller than their sound, {refused} refused, {beside} not the same");
    assert!(20 * refused <= count && 200 * beside <= count);
}

/// The files made by chance in flac.rs are right.
fn compare_made(seed: u64, count: usize) {
    let Some(folder) = Folder::new(&format!("made-{seed}")) else {
        return;
    };
    let mut random = Random::new(seed);
    let mut misread = 0;
    for _ in 0..count {
        let made = flac::make(&mut random, true);
        assert!(heard(&made.bytes).unwrap().1 == made.expected());
        fs::write(folder.path("in.flac"), &made.bytes).unwrap();
        let theirs = folder.convert(&["-i", "in.flac"], &words(&["-f", "s32le"]), "out.raw");
        // Noise in a frame may look like the head of another one, whose checksum has only
        // eight bits. ffmpeg begins to read there, and plays what that gives.
        misread += usize::from(mixed(&theirs, Sample::I32, made.samples.len()) != made.expected());
    }
    println!("{count} files made here, {misread} of them misread there");
    assert!(200 * misread <= count);
}

/// The decoder of ffmpeg that is the one of the people who have made Vorbis. Its own one
/// does not read all that its own encoder writes.
const REFERENCE: [&str; 2] = ["-c:a", "libvorbis"];

/// It leaves the channels in the order of Vorbis, though it says that it is that of WAV.
fn in_order(bytes: &[u8], channels: usize) -> Vec<u8> {
    let order: &[usize] = match channels {
        3 => &[0, 2, 1],
        5 => &[0, 2, 1, 3, 4],
        6 => &[0, 2, 1, 5, 3, 4],
        7 => &[0, 2, 1, 6, 5, 3, 4],
        8 => &[0, 2, 1, 7, 5, 6, 3, 4],
        _ => return bytes.to_vec(),
    };
    bytes.chunks_exact(2 * channels).flat_map(|frame| order.iter().flat_map(|&channel| [frame[2 * channel], frame[2 * channel + 1]])).collect()
}

/// The files made by chance in vorbis.rs sound the same there.
fn compare_vorbis(seed: u64, count: usize) {
    let Some(folder) = Folder::new(&format!("vorbis-{seed}")) else {
        return;
    };
    let mut random = Random::new(seed);
    let mut most = 0;
    for index in 0..count {
        let made = vorbis::make(&mut random, &[]);
        let bytes = made.bytes();
        fs::write(folder.path("in.ogg"), &bytes).unwrap();
        let theirs = folder.convert(&[&REFERENCE[..], &["-i", "in.ogg"]].concat(), &words(&["-f", "s16le"]), "out.raw");
        let mut expected = mixed(&in_order(&theirs, made.channels), Sample::I16, made.channels);
        // It does not see that the sound ends in the middle of a packet, and sometimes it
        // leaves the last one out.
        assert!(expected.len().abs_diff(made.frames) < 4096, "{index}: {}, {}", made.frames, expected.len());
        let mut frames = heard(&bytes).unwrap().1;
        assert_eq!(frames.len(), made.frames);
        let both = expected.len().min(frames.len());
        expected.truncate(both);
        frames.truncate(both);
        let difference = difference(&frames, &expected);
        assert!(difference <= 2, "{index}: {difference}");
        most = most.max(difference);
    }
    println!("{count} files, the largest difference is {most}");
}

#[test]
fn vorbis_made_here_sounds_the_same_there() {
    compare_vorbis(3, 40);
}

#[test]
fn files_that_lose_nothing() {
    compare_exact(1, 40);
}

#[test]
fn what_is_made_here_is_right() {
    compare_made(1, 40);
}

#[test]
fn files_that_are_smaller() {
    compare_smaller(4, 40);
}

#[test]
#[ignore = "takes some minutes"]
fn many_files() {
    compare_smaller(2, 1000);
    compare_vorbis(2, 1000);
    compare_exact(2, 1000);
    compare_made(2, 1000);
}
