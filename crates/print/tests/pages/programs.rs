//! What is written here, read by other programs of this computer, and the readers of the
//! tests with documents of others. If a program is not here, what needs it is passed over
//! with a word about it.

use std::io::Write as _;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs, process};

use duffos_print::ipp::{Asker, Message, Printer, PrinterState, Ticket};
use duffos_print::page::{Back, Colours, DPI, Paper, Shape};
use duffos_print::trouble::Trouble;
use duffos_print::{Language, pdf};

use crate::{BOTH, Printed, TITLE, all_sorts, letter, pcl, ps, urf, write};

/// A folder of its own for each test, gone at its end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = env::temp_dir().join(format!("duffos-print-{}-{name}", process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Has something done by programs.py, and gives what it has said. `None` if a program is
/// not here.
fn ask(arguments: &[&str], input: &str) -> Option<String> {
    // Windows has something by this name that starts and only says where to get it.
    if !Command::new("python3").arg("--version").output().is_ok_and(|output| output.status.success()) {
        println!("python3 is not here");
        return None;
    }
    let mut python = Command::new("python3")
        .args(["-I", "-c", include_str!("programs.py")])
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // If it has ended before it has read all this, it says itself why.
    let _ = python.stdin.take().unwrap().write_all(input.as_bytes());
    let output = python.wait_with_output().unwrap();
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(said.contains("is not here"), "{said}");
        println!("{said}");
        return None;
    }
    Some(String::from_utf8(output.stdout).unwrap())
}

/// Has a document read: what was said about it, and the dots of all its pages.
fn dots(folder: &Folder, how: &str, document: &[u8], more: &[&str]) -> Option<(String, Vec<u8>)> {
    let path = |name: &str| folder.0.join(name).to_str().unwrap().to_owned();
    let (file, out) = (path("document"), path(how));
    fs::write(&file, document).unwrap();
    let said = ask(&[&[how, &file[..], &out[..]], more].concat(), "")?;
    Some((said, fs::read(&out).unwrap()))
}

/// The library of CUPS reads both rasters: every field of the heads, and every dot.
#[test]
fn cups_reads_the_rasters() {
    let folder = Folder::new("cups");
    for colours in BOTH {
        for paper in [Paper::A4, Paper::A5] {
            let pages = all_sorts(paper, colours);
            let all: Vec<&Printed> = pages.iter().map(|(_, page)| page).collect();
            for both_sides in [None, Some(Back::Rotated)] {
                let (width, height) = paper.size_in(DPI);
                let (points, bytes) = (paper.size_in(72), colours.bytes() as u32);
                let (count, sides) = (all.len(), u32::from(both_sides.is_some()));
                let wanted = all.concat_dots();

                let Some((said, read)) = dots(&folder, "raster", &write(Language::Pwg, &all, both_sides, 256), &[]) else { return };
                for (page, line) in said.lines().enumerate() {
                    let direction = if sides == 1 && page % 2 == 1 { u32::MAX } else { 1 };
                    let space = if colours == Colours::Grey { 18 } else { 19 };
                    let expected = format!(
                        "PwgRaster {} 300 300 {sides} 0 {} {} {width} {height} 8 {} {} 0 {space} {bytes} {count} {direction} {direction}",
                        paper.standard_name(),
                        points.0,
                        points.1,
                        8 * bytes,
                        width * bytes
                    );
                    assert_eq!(line, expected);
                }
                assert_eq!(said.lines().count(), count);
                assert!(read == wanted, "{colours:?} {paper:?}");

                let (said, read) = dots(&folder, "raster", &write(Language::Urf, &all, both_sides, 256), &[]).unwrap();
                for line in said.lines() {
                    let fields: Vec<&str> = line.split(' ').collect();
                    // CUPS calls grey, and colours, as in PWG raster, and works out the points
                    // from the dots.
                    let space = if colours == Colours::Grey { "18" } else { "19" };
                    assert_eq!(fields[2..6], ["300", "300", &sides.to_string(), "0"]);
                    assert_eq!(fields[8..10], [width.to_string(), height.to_string()]);
                    assert_eq!((fields[11], fields[14]), (&(8 * bytes).to_string()[..], space));
                }
                assert_eq!(said.lines().count(), count);
                assert!(read == wanted, "{colours:?} {paper:?}");
            }
        }
    }
}

trait ConcatDots {
    fn concat_dots(&self) -> Vec<u8>;
}

impl ConcatDots for Vec<&Printed> {
    fn concat_dots(&self) -> Vec<u8> {
        self.iter().flat_map(|page| &page.dots).copied().collect()
    }
}

/// Small pages of every width, with whatever is on them, in every language that is read
/// here, and by CUPS. (Those of PWG raster only by CUPS: what reads it here takes no page
/// that is not as large as its paper. Its own tests have such pages.)
fn random_pages(name: &str, count: usize) {
    let folder = Folder::new(name);
    let mut state = 0x1357_9BDFu32;
    let mut below = |most: u32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state >> 7) % most
    };
    let pages: Vec<Printed> = (0..count)
        .map(|at| {
            let shape = Shape { width: 1 + below(400), height: 1 + below(12), dpi: DPI, colours: BOTH[at % 2], paper: Paper::A5 };
            let (colours, longest) = (1 + below(5), 1 + below(300));
            let mut dots: Vec<u8> = Vec::new();
            while dots.len() < shape.line_bytes() * shape.height as usize {
                if dots.len() >= shape.line_bytes() && below(4) == 0 {
                    // The line above once more, from wherever this is.
                    dots.extend_from_within(dots.len() - shape.line_bytes()..);
                }
                let dot: Vec<u8> = (0..shape.colours.bytes()).map(|_| below(colours) as u8 * 50).collect();
                dots.extend(dot.repeat(1 + below(longest) as usize));
            }
            dots.truncate(shape.line_bytes() * shape.height as usize);
            Printed { shape, dots }
        })
        .collect();
    let all: Vec<&Printed> = pages.iter().collect();
    let same = |read: Vec<Vec<u8>>, language: &str| {
        assert_eq!(read.len(), count);
        read.iter().zip(&all).for_each(|(dots, page)| assert!(*dots == page.dots, "{language}, {:?}", page.shape));
    };
    let [pwg, urf, postscript, pdf] = [Language::Pwg, Language::Urf, Language::PostScript, Language::Pdf].map(|language| write(language, &all, None, 5));
    same(urf::read(&urf).1.into_iter().map(|page| page.dots).collect(), "URF");
    same(pdf::pages(&pdf).unwrap().into_iter().map(|page| page.dots).collect(), "PDF");
    same(ps::print(&postscript, false).into_iter().map(|sheet| sheet.pictures.into_iter().flat_map(|picture| picture.dots).collect()).collect(), "PostScript");
    for document in [pwg, urf] {
        let Some((_, read)) = dots(&folder, "raster", &document, &[]) else { return };
        assert!(read == all.concat_dots());
    }
}

#[test]
fn random_pages_come_out_as_they_went_in() {
    random_pages("random", 1000);
}

#[test]
#[ignore = "takes ten seconds"]
fn many_random_pages_come_out_as_they_went_in() {
    random_pages("many", 60_000);
}

/// Programs for PDF draw the pages with as many dots as the pictures have, and every dot is
/// the one that was written.
#[test]
fn others_read_the_pdf() {
    let folder = Folder::new("pdf");
    for colours in BOTH {
        let pages = all_sorts(Paper::A4, colours);
        let all: Vec<&Printed> = pages.iter().map(|(_, page)| page).collect();
        let document = write(Language::Pdf, &all, None, 256);
        let wanted = all.concat_dots();
        let (width, height) = Paper::A4.size_in(DPI);
        let more = [colours.bytes().to_string(), width.to_string(), height.to_string()];
        for how in ["pypdf", "poppler", "pdfium"] {
            let Some((said, read)) = dots(&folder, how, &document, &more.each_ref().map(|text| &text[..])) else { continue };
            if how == "pypdf" {
                let space = if colours == Colours::Grey { "DeviceGray" } else { "DeviceRGB" };
                let page = format!("0 0 595.28 841.89 {width} {height} /{space}");
                let mut lines = said.lines();
                assert_eq!(lines.next(), Some(TITLE));
                assert!(lines.eq(vec![&page[..]; all.len()]), "{said}");
            }
            assert_eq!(read.len(), wanted.len(), "{how}");
            let different = read.iter().zip(&wanted).filter(|(one, other)| one != other).count();
            assert_eq!(different, 0, "{how} {colours:?}");
        }
    }
}

/// CUPS reads what a printer is asked, and says it in the words of the standard.
#[test]
fn cups_reads_the_messages() {
    let Some(answer) = ask(&["answer"], "") else { return };
    let digits: Vec<u8> = answer.trim().bytes().map(|digit| char::from(digit).to_digit(16).unwrap() as u8).collect();
    let bytes: Vec<u8> = digits.as_chunks::<2>().0.iter().map(|[high, low]| high * 16 + low).collect();

    // What CUPS has written is read here, and written again to the byte.
    let (message, length) = Message::read(&bytes).unwrap();
    let mut again = Vec::new();
    message.write(&mut again);
    assert_eq!((length, message.number), (bytes.len(), 7));
    assert_eq!(again, bytes);
    let printer = Printer::read(&message).unwrap();
    assert_eq!((&printer.name[..], &printer.model[..]), ("Stampante al secondo piano, città", "EPSON ET-2750 Series"));
    assert_eq!((printer.state, printer.trouble()), (PrinterState::Stopped, Some(Trouble::NoPaper)));
    assert_eq!(printer.papers, [Paper::A4, Paper::A5, Paper::Legal]);
    let way = printer.way(Colours::Rgb).unwrap();
    assert_eq!((way.language, way.dpi, way.colours, way.back), (Language::Pwg, 360, Colours::Rgb, Back::Flipped));

    let mut asker = Asker::new("ipp://192.168.1.20/ipp/print", "marta");
    let ticket = Ticket { title: TITLE, way: &way, paper: Paper::A4, copies: 3, both_sides: false };
    let messages = [asker.about(), asker.print(&printer, &ticket), asker.job(12), asker.cancel(12)];
    let digits: String = messages
        .iter()
        .map(|message| {
            let mut bytes = Vec::new();
            message.write(&mut bytes);
            bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>() + "\n"
        })
        .collect();
    let said = ask(&["messages"], &digits).unwrap();
    let front = "1 charset attributes-charset utf-8\n1 naturalLanguage attributes-natural-language en\n1 uri printer-uri ipp://192.168.1.20/ipp/print\n";
    let user = "1 nameWithoutLanguage requesting-user-name marta\n";
    let about = "printer-info,printer-name,printer-make-and-model,printer-state,printer-state-reasons,printer-is-accepting-jobs,\
                 document-format-supported,color-supported,copies-supported,media-supported,print-color-mode-supported,sides-supported,\
                 pwg-raster-document-resolution-supported,pwg-raster-document-sheet-back,pwg-raster-document-type-supported,urf-supported";
    let job = "1 integer job-id 12\n";
    // CUPS puts a sign more before this one.
    let title = TITLE.replace('\\', "\\\\");
    // 11, 2, 9 and 8 are the numbers of the operations.
    let wanted = [
        &format!("2.0 11 1\n{front}{user}1 keyword requested-attributes {about}\n")[..],
        &format!("2.0 2 2\n{front}{user}1 nameWithoutLanguage job-name {title}\n1 mimeMediaType document-format image/pwg-raster\n"),
        "2 integer copies 3\n2 keyword media iso_a4_210x297mm\n2 keyword sides one-sided\n2 keyword print-color-mode color\n",
        &format!("2.0 9 3\n{front}{job}{user}1 keyword requested-attributes job-id,job-state,job-state-reasons,job-impressions-completed\n"),
        &format!("2.0 8 4\n{front}{job}{user}"),
    ];
    assert_eq!(said, wanted.concat());
}

/// The readers of the tests read PostScript and PCL that ImageMagick has written. So they
/// are right about the languages, and not only about the documents from here.
#[test]
fn the_printers_of_the_tests_read_what_others_write() {
    others_write("samples", 1..2);
}

#[test]
#[ignore = "takes ten minutes, nearly all of them in ImageMagick"]
fn the_printers_of_the_tests_read_much_that_others_write() {
    others_write("many-samples", 1000..1100);
}

fn others_write(name: &str, seeds: Range<u32>) {
    let folder = Folder::new(name);
    for seed in seeds {
        let Some(_) = ask(&["samples", folder.0.to_str().unwrap(), &seed.to_string()], "") else { return };
        let (mut read, files) = (0, fs::read_dir(&folder.0).unwrap().map(|entry| entry.unwrap().path()));
        for file in files.collect::<Vec<_>>() {
            let name = file.file_name().unwrap().to_str().unwrap();
            let numbers = name.split('.').next().unwrap();
            let [_, width, height] = numbers.split('-').map(|number| number.parse::<usize>().unwrap()).collect::<Vec<_>>()[..] else { panic!() };
            let beside = |ending: &str| fs::read(Path::new(&folder.0).join(format!("{numbers}.{ending}"))).unwrap();
            let document = fs::read(&file).unwrap();
            if name.ends_with(".ps") {
                let sheets = ps::print(&document, true);
                let [picture] = &sheets[0].pictures[..] else { panic!("{name}") };
                assert_eq!((sheets.len(), picture.width, picture.height), (1, width, height));
                let rgb = beside("rgb");
                // A picture that has no colours is written in grey.
                let same = picture.dots == rgb || rgb.chunks(3).zip(&picture.dots).all(|(rgb, &grey)| rgb == [grey; 3]);
                assert!(same, "{name}, seed {seed}");
                read += 1;
            } else if name.ends_with(".pcl") {
                let sheets = pcl::print(&document, 26);
                assert_eq!(sheets.len(), 1);
                let black = beside("black");
                for (at, &grey) in black.iter().enumerate() {
                    let dot = sheets[0].dots[at / width * sheets[0].width + 71 + at % width];
                    assert_eq!(dot == 1, grey == 0, "{name}, seed {seed}: {at}");
                }
                let all: usize = sheets[0].dots.iter().map(|&dot| usize::from(dot)).sum();
                assert_eq!(all, black.iter().filter(|&&grey| grey == 0).count());
                read += 1;
            }
        }
        assert!(read >= 60, "{read}");
        for entry in fs::read_dir(&folder.0).unwrap() {
            fs::remove_file(entry.unwrap().path()).unwrap();
        }
    }
}

/// How long pages take, and how much they are, to be seen with `--nocapture`. With a folder
/// in `KEEP` the documents are left there to be looked at.
#[test]
#[ignore = "only says how fast it is"]
fn how_long_a_page_takes() {
    for colours in BOTH {
        let page = letter(Paper::A4, colours);
        for language in Language::ALL {
            let begun = std::time::Instant::now();
            let document = write(language, &[&page], None, 256);
            println!("{colours:?} {language:?}: {} KiB, {:?}", document.len() / 1024, begun.elapsed());
            if let Some(folder) = env::var_os("KEEP") {
                fs::write(Path::new(&folder).join(format!("{colours:?}.{}", language.word())), &document).unwrap();
            }
        }
        for dpi in [360, 600] {
            let begun = std::time::Instant::now();
            let fitted = page.fitted(dpi, colours);
            println!("{colours:?} with {dpi} dots: {} KiB, {:?}", fitted.dots.len() / 1024, begun.elapsed());
        }
    }
}
