//! `cargo xtask acpi-tables`: the ACPI tables of the tests, in `tests/acpi`.
//!
//! The firmware of QEMU describes neither a battery nor a lid. Tables of our own
//! add them: a scenario gives them to its machine with `option acpi-table`.
//! They are written in ASL (`laptop.asl`), and what the compiler of ACPICA,
//! `iasl`, makes of them stands beside it (`laptop.aml`). So nobody needs the
//! compiler who only runs the tests. This command makes them anew.
//!
//! `oracle.txt` has questions about these tables, and what `acpiexec` answered,
//! the interpreter of ACPICA. A test of `crates/aml` asks our own interpreter the
//! same. A line in it is one of these:
//!
//! ```text
//! # a remark, which stays as it is
//! [oracle laptop]              the tables the next questions are about; the first one
//!                              is the DSDT. They are asked one after the other, and
//!                              what one of them changes the next one finds changed
//! \PLUS 5 "abc" => 0xac1       a name and what is given to it, and the answer
//! ```
//!
//! Values look the same in questions and in answers: `0x1f` or `31`, `"text"`, `(01
//! ff)` for a buffer and `[1 "two" (03)]` for a package. In answers there are also
//! `<LNKA>`, an object with this name, `nothing`, an element that was never filled,
//! and `fails AE_NOT_FOUND`. A question that has no answer yet is a line without `=>`;
//! the command puts the answer there.

use std::collections::BTreeMap;
use std::env;
use std::fmt::Write;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use duffos_kcore::acpi::{SDT_HEADER_LEN, checksum_ok, parse_sdt_header};

use crate::{Paths, Result, qemu};

/// Where the tables are, in the repository.
const FOLDER: &str = "tests/acpi";
/// The questions, in the same folder.
const QUESTIONS: &str = "oracle.txt";
/// Between a question and its answer.
const ANSWERS: &str = " => ";

/// The file of a table, for a machine that is to have it.
pub fn table(name: &str) -> Result<PathBuf> {
    let folder = crate::paths().root.join(FOLDER);
    let file = folder.join(format!("{name}.aml"));
    if file.is_file() {
        return Ok(file);
    }
    let there_are: Vec<String> = with_ending(&folder, "aml")?.into_keys().collect();
    Err(format!("there is no table {name:?} in {FOLDER}, but {}", there_are.join(", ")).into())
}

/// Makes the tables and the answers anew, or, with `check`, looks whether they
/// are what they would be.
pub fn run(paths: &Paths, check: bool) -> Result<()> {
    let folder = paths.root.join(FOLDER);
    let work = paths.build.join("acpi");
    fs::create_dir_all(&work)?;
    let compiler = find("IASL", "iasl", "compiles the tables");
    let interpreter = find("ACPIEXEC", "acpiexec", "answers the questions");
    if check {
        let count = check_what_is_there(&folder)?;
        println!("{count} tables are whole, and every question has an answer.");
    }
    for missing in [&compiler, &interpreter].into_iter().filter_map(|tool| tool.as_ref().err()) {
        if !check {
            return Err(missing.clone().into());
        }
        println!("Not looked at: {missing}.");
    }

    let mut wrong = Vec::new();
    if let Ok(compiler) = compiler {
        for (name, source) in with_ending(&folder, "asl")? {
            for (name, table) in tables_of(&name, compile(&compiler, &source, &work)?)? {
                let file = folder.join(format!("{name}.aml"));
                let old = fs::read(&file).unwrap_or_default();
                if same_but_for_the_compiler(&old, &table) {
                    println!("{name}: as it was ({} bytes)", old.len());
                } else if check {
                    wrong.push(format!("{} is not what the compiler makes of its source", file.display()));
                } else {
                    fs::write(&file, &table)?;
                    println!("{name}: made ({} bytes)", table.len());
                }
            }
        }
    }
    if let Ok(interpreter) = interpreter {
        let file = folder.join(QUESTIONS);
        let text = fs::read_to_string(&file)?;
        let answered = answer_all(&text, |tables, questions| ask(&interpreter, &folder, &work, tables, questions))?;
        let differs = text.lines().zip(answered.lines()).filter(|(old, new)| old != new);
        let count = differs.clone().count();
        if !check {
            fs::write(&file, &answered)?;
            println!("{QUESTIONS}: {count} answers are new");
        } else if let Some((old, new)) = differs.clone().next() {
            wrong.push(format!("{count} answers in {} are others now; {old} is {new}", file.display()));
        } else {
            println!("{QUESTIONS}: the answers are the same");
        }
    }
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("\n").into()),
    }
}

/// Finds a program: where the variable says, else in the folders of `PATH`.
/// The error says what is missing, what it is for and where it comes from.
fn find(variable: &str, name: &str, does: &str) -> std::result::Result<PathBuf, String> {
    env::var_os(variable)
        .map(PathBuf::from)
        .or_else(|| qemu::in_path(&format!("{name}{}", env::consts::EXE_SUFFIX)))
        .ok_or_else(|| {
            format!("{name}, which {does}, is not here (a part of ACPICA, acpica-tools in Debian; {variable} can name it)")
        })
}

/// The files of a folder with this ending, by their names without it.
fn with_ending(folder: &Path, ending: &str) -> Result<BTreeMap<String, PathBuf>> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(folder).map_err(|error| format!("cannot read {}: {error}", folder.display()))? {
        let path = entry?.path();
        if path.extension().is_some_and(|other| other == ending)
            && let Some(name) = path.file_stem()
        {
            found.insert(name.to_string_lossy().into_owned(), path);
        }
    }
    Ok(found)
}

// ---------------------------------------------------------------------------
// The tables
// ---------------------------------------------------------------------------

/// Compiles one table.
fn compile(compiler: &Path, source: &Path, work: &Path) -> Result<Vec<u8>> {
    let result = work.join("table");
    // Constants are not worked out beforehand (`-of`): that is for the interpreter
    // to do. Remarks and warnings are left out (`-ve`), because some of the tables
    // do on purpose what the compiler advises against.
    let output = Command::new(compiler).args(["-of", "-ve", "-p"]).arg(&result).arg(source).output()?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stdout);
        return Err(format!("{} does not compile:\n{said}", source.display()).into());
    }
    Ok(fs::read(result.with_extension("aml"))?)
}

/// The tables that come out of one source, by their names: mostly one, as the
/// compiler has made it.
fn tables_of(name: &str, compiled: Vec<u8>) -> Result<Vec<(String, Vec<u8>)>> {
    Ok(match name {
        "oracle" => vec![("oracle-32".into(), with_short_numbers(&compiled)), (name.into(), compiled)],
        "damaged" => vec![(name.into(), cut_off(&compiled, b"CUT0")?)],
        _ => vec![(name.into(), compiled)],
    })
}

/// The same table for numbers of 32 bits. The revision in the header says which
/// it is, for all tables if this is the DSDT.
fn with_short_numbers(table: &[u8]) -> Vec<u8> {
    let mut table = table.to_vec();
    table[8] = 1;
    put_right(table)
}

/// The table up to the end of `Name (<name>`, whose value is missing then.
fn cut_off(table: &[u8], name: &[u8; 4]) -> Result<Vec<u8>> {
    let is_it = |bytes: &[u8]| bytes[0] == 0x08 && bytes[1..] == name[..];
    let at = table.windows(5).position(is_it).ok_or("the table does not have the name where it is to end")?;
    Ok(put_right(table[..at + 5].to_vec()))
}

/// Puts the length and the checksum into the header.
fn put_right(mut table: Vec<u8>) -> Vec<u8> {
    let length = table.len() as u32;
    table[4..8].copy_from_slice(&length.to_le_bytes());
    table[9] = 0;
    table[9] = table.iter().fold(0u8, |sum, byte| sum.wrapping_sub(*byte));
    table
}

/// Whether two tables differ at most in what the header says about the compiler:
/// who made it, and which version it is.
fn same_but_for_the_compiler(one: &[u8], other: &[u8]) -> bool {
    let without = |table: &[u8]| {
        let mut table = table.to_vec();
        if table.len() >= SDT_HEADER_LEN {
            table[9] = 0;
            table[28..SDT_HEADER_LEN].fill(0);
        }
        table
    };
    without(one) == without(other)
}

/// Whether every source has its tables, all of them are whole, and all questions
/// are about tables that are there and have an answer. For this nothing has to
/// be installed. Returns how many tables there are.
fn check_what_is_there(folder: &Path) -> Result<usize> {
    let tables = with_ending(folder, "aml")?;
    let sources = with_ending(folder, "asl")?;
    if let Some(name) = sources.keys().find(|name| !tables.contains_key(*name)) {
        return Err(format!("{name}.asl has not been compiled").into());
    }
    for (name, file) in &tables {
        let table = fs::read(file)?;
        let length = parse_sdt_header(&table).map(|header| header.length as usize);
        if length != Some(table.len()) || !checksum_ok(&table) {
            return Err(format!("{name}.aml is no table: its length or its checksum is wrong").into());
        }
    }
    for (number, line) in fs::read_to_string(folder.join(QUESTIONS))?.lines().enumerate() {
        let wrong = match Line::read(line) {
            Line::Remark => None,
            Line::Tables(names) => {
                names.iter().find(|name| !tables.contains_key(**name)).map(|name| format!("there is no table {name}"))
            }
            Line::Question { answer: Some(_), .. } => None,
            Line::Question { answer: None, .. } => Some("the question has no answer".into()),
        };
        if let Some(wrong) = wrong {
            return Err(format!("{QUESTIONS}:{}: {wrong}", number + 1).into());
        }
    }
    Ok(tables.len())
}

// ---------------------------------------------------------------------------
// The questions
// ---------------------------------------------------------------------------

/// A line of the file with the questions.
#[derive(Debug, PartialEq, Eq)]
enum Line<'a> {
    /// A remark, or nothing.
    Remark,
    Tables(Vec<&'a str>),
    Question { question: &'a str, answer: Option<&'a str> },
}

impl<'a> Line<'a> {
    fn read(line: &'a str) -> Self {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            return Line::Remark;
        }
        if let Some(names) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
            return Line::Tables(names.split_whitespace().collect());
        }
        match line.split_once(ANSWERS) {
            Some((question, answer)) => Line::Question { question: question.trim(), answer: Some(answer.trim()) },
            None => Line::Question { question: line, answer: None },
        }
    }
}

/// The text of the file with the answers that `ask` gives: it gets the names of
/// the tables and all questions about them.
fn answer_all(text: &str, ask: impl Fn(&[&str], &[&str]) -> Result<Vec<String>>) -> Result<String> {
    let mut groups: Vec<(Vec<&str>, Vec<&str>)> = Vec::new();
    for line in text.lines() {
        match Line::read(line) {
            Line::Remark => {}
            Line::Tables(names) => groups.push((names, Vec::new())),
            Line::Question { question, .. } => {
                groups.last_mut().ok_or("a question comes before the first tables")?.1.push(question);
            }
        }
    }
    let mut answers = Vec::new();
    for (tables, questions) in &groups {
        let of_these = ask(tables, questions)?;
        if of_these.len() != questions.len() {
            return Err(format!("{} questions about {tables:?} have {} answers", questions.len(), of_these.len()).into());
        }
        answers.extend(of_these);
    }
    let mut answers = answers.into_iter();
    let mut answered = String::new();
    for line in text.lines() {
        match Line::read(line) {
            Line::Question { question, .. } => {
                writeln!(answered, "{question}{ANSWERS}{}", answers.next().unwrap_or_default())?;
            }
            _ => writeln!(answered, "{line}")?,
        }
    }
    Ok(answered)
}

/// What the interpreter of ACPICA may take for the questions of one group, and
/// how much it may say. Both end it when it has lost its way.
const PATIENCE: Duration = Duration::from_secs(60);
const LONGEST_OUTPUT: u64 = 16 << 20;

/// Asks `acpiexec`.
fn ask(interpreter: &Path, folder: &Path, work: &Path, tables: &[&str], questions: &[&str]) -> Result<Vec<String>> {
    let (commands, output) = (work.join("questions.txt"), work.join("answers.txt"));
    let mut text = String::new();
    for question in questions {
        writeln!(text, "evaluate {question}")?;
    }
    fs::write(&commands, text)?;
    // Slack mode (`-es`), because Linux has it and firmware counts on it; and
    // without what ACPICA makes out of a wrong answer (`-dr`), because that is done
    // by whoever asks, and here the interpreters are held against each other.
    let mut child = Command::new(interpreter)
        .args(["-es", "-dr"])
        .args(tables.iter().map(|name| folder.join(format!("{name}.aml"))))
        .stdin(File::open(&commands)?)
        .stdout(File::create(&output)?)
        .stderr(Stdio::null())
        .spawn()?;
    let begun = Instant::now();
    while child.try_wait()?.is_none() {
        if begun.elapsed() > PATIENCE || fs::metadata(&output)?.len() > LONGEST_OUTPUT {
            child.kill()?;
            child.wait()?;
            return Err(format!("{} came to no end with {tables:?}, see {}", interpreter.display(), output.display()).into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let said = String::from_utf8_lossy(&fs::read(&output)?).into_owned();
    // What it says about each question begins with this line.
    let blocks: Vec<&str> = said.split("\nEvaluating ").skip(1).collect();
    if blocks.len() != questions.len() {
        let last = questions.get(blocks.len().saturating_sub(1)).unwrap_or(&"the tables");
        return Err(format!("acpiexec said nothing any more after {last}, see {}", output.display()).into());
    }
    let answers = blocks.iter().zip(questions);
    answers
        .map(|(block, question)| answer_in(block).ok_or_else(|| format!("no answer to {question} in: {block}").into()))
        .collect()
}

/// The answer in what `acpiexec` says about one question.
fn answer_in(block: &str) -> Option<String> {
    if let Some((_, rest)) = block.split_once("failed with status ") {
        let end = rest.find(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_').unwrap_or(rest.len());
        return Some(format!("fails {}", &rest[..end]));
    }
    let (_, rest) = block.split_once("returned object")?;
    let mut lines = rest.lines().skip(1).peekable();
    value_in(&mut lines)
}

/// One value, which may be a package with others behind it.
fn value_in<'a>(lines: &mut std::iter::Peekable<impl Iterator<Item = &'a str>>) -> Option<String> {
    let line = lines.next()?.trim();
    if let Some(digits) = line.strip_prefix("[Integer] = ") {
        return Some(format!("{:#x}", u64::from_str_radix(digits, 16).ok()?));
    }
    if line.starts_with("[String] ") {
        return Some(text_in(&line[line.find('"')? + 1..line.rfind('"')?]));
    }
    if let Some(rest) = line.strip_prefix("[Buffer] Length ") {
        // 16 bytes to a line, the first of them on this one if there are no more.
        let (length, first) = rest.split_once('=')?;
        let length = usize::from_str_radix(length.trim(), 16).ok()?;
        let mut bytes = Vec::new();
        let mut row = first;
        while bytes.len() < length {
            if row.trim().is_empty() {
                row = lines.next()?;
            }
            let digits = row.split_once(':')?.1.split("//").next()?;
            bytes.extend(digits.split_whitespace());
            row = "";
        }
        return Some(format!("({})", bytes.join(" ").to_lowercase()));
    }
    if let Some(rest) = line.strip_prefix("[Package] Contains ") {
        let count = rest.split(' ').next()?.parse().ok()?;
        let values = (0..count).map(|_| value_in(lines)).collect::<Option<Vec<_>>>()?;
        return Some(format!("[{}]", values.join(" ")));
    }
    if line.starts_with("[Null Object]") {
        return Some("nothing".into());
    }
    // `[Object Reference] = 0x5581.. <Node>   Name PCI0 Device`
    let (_, name) = line.strip_prefix("[Object Reference]")?.split_once(" Name ")?;
    Some(format!("<{}>", name.split(' ').next()?))
}

/// A text as `acpiexec` prints it, with only two characters behind a backslash:
/// `"` and the backslash itself. What cannot be printed is `\x` and two digits.
fn text_in(printed: &str) -> String {
    let mut text = String::from("\"");
    let mut chars = printed.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            text.push(ch);
            continue;
        }
        let control = match chars.next() {
            Some('a') => 0x07,
            Some('b') => 0x08,
            Some('t') => 0x09,
            Some('n') => 0x0a,
            Some('f') => 0x0c,
            Some('r') => 0x0d,
            Some('\'') => {
                text.push('\'');
                continue;
            }
            // The digits of the others follow, or it stands for itself.
            Some(other) => {
                text.push('\\');
                text.push(other);
                continue;
            }
            None => break,
        };
        let _ = write!(text, "\\x{control:02X}");
    }
    text.push('"');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_of_the_tests_are_whole_and_every_question_has_an_answer() {
        let count = check_what_is_there(&crate::paths().root.join(FOLDER)).unwrap();
        assert!(count >= 6, "{count}");
    }

    #[test]
    fn a_scenario_can_only_have_a_table_that_is_there() {
        assert!(table("laptop").unwrap().ends_with("tests/acpi/laptop.aml"));
        let error = table("fridge").unwrap_err().to_string();
        assert!(error.starts_with("there is no table \"fridge\" in tests/acpi, but batteries, controller, damaged, ec, ec-quiet, ec-stray, ecdt, endless, events, i2c, laptop"), "{error}");
    }

    #[test]
    fn a_damaged_table_ends_behind_a_name() {
        let table = fs::read(table("damaged").unwrap()).unwrap();
        assert!(table.ends_with(b"\x08CUT0"));
        assert!(checksum_ok(&table));
        assert!(cut_off(&table, b"CUT1").is_err());
        assert_eq!(cut_off(&[&table[..], b"\x01\x02"].concat(), b"CUT0").unwrap(), table);
    }

    #[test]
    fn the_other_width_is_only_another_revision() {
        let [long, short] = ["oracle", "oracle-32"].map(|name| fs::read(table(name).unwrap()).unwrap());
        assert_eq!((long[8], short[8]), (2, 1));
        assert_eq!(with_short_numbers(&long), short);
        assert!(!same_but_for_the_compiler(&long, &short));
        let mut elsewhere = long.clone();
        elsewhere[32..36].copy_from_slice(&0x2025_0101u32.to_le_bytes());
        assert!(same_but_for_the_compiler(&long, &put_right(elsewhere)));
        assert!(!same_but_for_the_compiler(&long, &[]));
    }

    #[test]
    fn answers_go_behind_their_questions() {
        let text = "# Remark => stays\n\n[one two]\n\\A 1\n\\B => 0x7\n[three]\n  \\C \"x\" => old\n";
        let ask = |tables: &[&str], questions: &[&str]| -> Result<Vec<String>> {
            Ok(questions.iter().map(|question| format!("{}-{}", tables.len(), question.len())).collect())
        };
        let answered = "# Remark => stays\n\n[one two]\n\\A 1 => 2-4\n\\B => 2-2\n[three]\n\\C \"x\" => 1-6\n";
        assert_eq!(answer_all(text, ask).unwrap(), answered);
        assert_eq!(answer_all(answered, ask).unwrap(), answered);
        assert!(answer_all("\\A 1\n", ask).is_err());
        assert!(answer_all(text, |_, _| Ok(vec![])).is_err());
    }

    #[test]
    fn what_acpiexec_says_is_understood() {
        let block = "\\PKG
Evaluation of \\PKG returned object 0x55fe3d456d60, external buffer length A0
  [Package] Contains 5 Elements:
    [Integer] = 00000000000000FF
    [String] Length 06 = \"a\\\"\\\\\\n\\'\\x7F\"
    [Object Reference] = 0x55fe3d45d3d0 <Node>            Name PCI0 Device
    [Package] Contains 2 Elements:
      [Buffer] Length 03 =     0000: 01 02 FF                                         // ...
      [Null Object] (Type=0)
    [Buffer] Length 11 = 
    0000: 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00  // ................
    0010: AA                                               // .

- evaluate \\NEXT";
        assert_eq!(
            answer_in(block).unwrap(),
            r#"[0xff "a\"\\\x0A'\x7F" <PCI0> [(01 02 ff) nothing] (01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 aa)]"#
        );
        let failed = "\\OVER\nACPI Error: Divide by zero\nEvaluation of \\OVER failed with status AE_AML_DIVIDE_BY_ZERO\n- ";
        assert_eq!(answer_in(failed).unwrap(), "fails AE_AML_DIVIDE_BY_ZERO");
        assert_eq!(answer_in("\\OVER\nand then it crashed"), None);
        assert_eq!(answer_in("\\X returned object 0x1\n  [Package] Contains 2 Elements:\n    [Integer] = 1\n"), None);
    }
}
