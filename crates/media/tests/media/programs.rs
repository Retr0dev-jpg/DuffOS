//! What ffmpeg writes is read here, and has to be heard as ffmpeg itself plays it; and
//! what this folder's own writer makes has to be right in the eyes of ffmpeg. Different
//! sounds for every number it begins with. If ffmpeg is not here, all of it is passed
//! over; the sounds in samples/ are read everywhere.

#![cfg(target_os = "linux")]

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use duffos_audio::convert::{Layout, Sample};
use duffos_media::{Frame, open};

use crate::{Random, flac, heard, rest};

/// A folder of its own for each test, gone at its end. `None` if ffmpeg is not here.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Option<Self> {
        match Command::new("ffmpeg").arg("-version").output() {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                println!("ffmpeg is not here");
                return None;
            }
            found => assert!(found.unwrap().status.success()),
        }
        let path = std::env::temp_dir().join(format!("duffos-media-{}-{name}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Some(Self(path))
    }

    /// Has ffmpeg make one file out of another.
    fn convert(&self, input: &[&str], options: &[String], output: &str) -> Vec<u8> {
        let mut command = Command::new("ffmpeg");
        command.current_dir(&self.0).args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y"]).args(input).args(options).arg(output);
        let done = command.output().unwrap();
        assert!(done.status.success(), "{command:?}: {}", String::from_utf8_lossy(&done.stderr));
        fs::read(self.0.join(output)).unwrap()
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

/// The files made by chance in flac.rs are right.
fn compare_made(seed: u64, count: usize) {
    let Some(folder) = Folder::new(&format!("made-{seed}")) else {
        return;
    };
    let mut random = Random::new(seed);
    for _ in 0..count {
        let made = flac::make(&mut random, true);
        fs::write(folder.path("in.flac"), &made.bytes).unwrap();
        let theirs = folder.convert(&["-i", "in.flac"], &words(&["-f", "s32le"]), "out.raw");
        assert!(mixed(&theirs, Sample::I32, made.samples.len()) == made.expected());
        assert_eq!(theirs.len(), 4 * made.samples.len() * made.samples[0].len());
        assert!(heard(&made.bytes).unwrap().1 == made.expected());
    }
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
#[ignore = "takes some minutes"]
fn many_files() {
    compare_exact(2, 1000);
    compare_made(2, 1000);
}
