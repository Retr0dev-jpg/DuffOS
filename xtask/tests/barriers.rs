//! Reads the source of the kernel and checks what it tells the compiler about
//! its assembly.
//!
//! `options(nomem)` on an `asm!` block says that it has nothing to do with
//! memory, and the compiler may then move reads and writes of memory across
//! it or drop them. On `cli`, `sti` or a load of CR3 that is a promise the
//! instruction does not keep: a write that belongs between `cli` and `sti`
//! may end up after `sti`, and an entry of a page table behind the
//! instruction that makes the CPU look at it. No test that runs can be
//! relied on to show it, because it depends on what the compiler does with
//! the code around the instruction on that day. So the source itself is
//! looked at.

use std::fs;
use std::path::{Path, PathBuf};

/// The functions whose instructions change what the CPU does with memory or
/// with interrupts, or start a device. Nothing may be moved across them.
const BARRIERS: [(&str, &str); 23] = [
    ("arch/cpu.rs", "disable_interrupts"),
    ("arch/cpu.rs", "enable_interrupts"),
    ("arch/cpu.rs", "wait_for_interrupt"),
    ("arch/cpu.rs", "halt"),
    ("arch/cpu.rs", "write_back_caches"),
    ("arch/cpu.rs", "wrmsr"),
    ("arch/cpu.rs", "fence_before_msr"),
    ("arch/cpu.rs", "write_cr0"),
    ("arch/cpu.rs", "write_cr3"),
    ("arch/cpu.rs", "write_cr4"),
    ("arch/cpu.rs", "invalidate_page"),
    ("arch/fpu.rs", "choose_parts"),
    ("arch/fpu.rs", "save"),
    ("arch/fpu.rs", "load"),
    ("arch/fpu.rs", "spoil"),
    ("arch/idle.rs", "wait_in"),
    ("arch/port.rs", "outb"),
    ("arch/port.rs", "outw"),
    ("arch/port.rs", "outl"),
    ("arch/interrupts.rs", "self_test"),
    ("arch/speculation.rs", "fill_returns"),
    ("arch/speculation.rs", "before_halt"),
    (SPECULATION, "barrier"),
];

/// The one block that the kernel uses and that is not in its folder: programs and
/// the crates that read files of programs have it too.
const SPECULATION: &str = "crates/kcore/src/speculation.rs";

/// The only functions of the kernel that may say `nomem`: all they do is to
/// read a register. A new one belongs here only if that is true of it too.
const READS: [(&str, &str); 12] = [
    ("arch/cpu.rs", "rflags"),
    ("arch/cpu.rs", "rdtsc"),
    ("arch/cpu.rs", "cpuid"),
    ("arch/cpu.rs", "rdmsr"),
    ("arch/cpu.rs", "read_cr0"),
    ("arch/cpu.rs", "read_cr2"),
    ("arch/cpu.rs", "read_cr3"),
    ("arch/cpu.rs", "read_cr4"),
    ("arch/percpu.rs", "index"),
    ("arch/port.rs", "inb"),
    ("arch/port.rs", "inw"),
    ("arch/port.rs", "inl"),
];

/// Where a number that a program has chosen becomes a place in memory, and the
/// processor has to wait for the check of it. No test that runs can show that it
/// does: an emulator does not guess.
const WAITS: [(&str, &str); 16] = [
    ("kernel/src/user/syscall/mod.rs", "dispatch"),
    ("kernel/src/user/syscall/programs.rs", "child_of"),
    ("kernel/src/user/windows.rs", "named"),
    ("crates/kcore/src/threads.rs", "place"),
    ("crates/kcore/src/stackplaces.rs", "who_is_full"),
    ("kernel/src/mm/user.rs", "read"),
    ("kernel/src/mm/user.rs", "read_number"),
    ("kernel/src/mm/user.rs", "store"),
    ("kernel/src/net/sockets.rs", "place"),
    ("kernel/src/gui/window.rs", "take_over"),
    ("crates/fs/src/fat32/mod.rs", "read_at"),
    ("crates/exe/src/elf.rs", "read"),
    ("crates/exe/src/elf.rs", "bytes"),
    ("crates/exe/src/elf.rs", "note_in"),
    ("crates/exe/src/relocate.rs", "place"),
    ("crates/gfx/src/menu.rs", "take"),
];

/// The options that let the compiler move or drop accesses to memory.
const LOOSE: [&str; 3] = ["nomem", "readonly", "pure"];

/// An `asm!` block: the function it is in and its options.
#[derive(Debug, PartialEq, Eq)]
struct Block {
    function: String,
    options: Vec<String>,
}

impl Block {
    fn says(&self, option: &str) -> bool {
        self.options.iter().any(|said| said == option)
    }
}

/// The source with every comment and the inside of every text and character
/// replaced by blanks, so that what is left can be searched for code.
fn only_code(source: &str) -> String {
    let source: Vec<char> = source.chars().collect();
    let at = |index: usize| source.get(index).copied().unwrap_or('\0');
    let mut code = String::with_capacity(source.len());
    let mut index = 0;
    while index < source.len() {
        let end = if at(index) == '/' && at(index + 1) == '/' {
            (index..source.len()).find(|&end| at(end) == '\n').unwrap_or(source.len())
        } else if at(index) == '/' && at(index + 1) == '*' {
            let end = (index + 2..source.len()).find(|&end| at(end) == '*' && at(end + 1) == '/');
            end.map_or(source.len(), |end| end + 2)
        } else if at(index) == 'r' && (at(index + 1) == '"' || at(index + 1) == '#') {
            // A raw text ends with a quote and as many `#` as it began with.
            let marks = (index + 1..source.len()).take_while(|&mark| at(mark) == '#').count();
            if at(index + 1 + marks) == '"' {
                let closed = |end: usize| at(end) == '"' && (1..=marks).all(|mark| at(end + mark) == '#');
                let end = (index + 2 + marks..source.len()).find(|&end| closed(end));
                end.map_or(source.len(), |end| end + 1 + marks)
            } else {
                index
            }
        } else if at(index) == '"' || (at(index) == '\'' && (at(index + 1) == '\\' || at(index + 2) == '\'')) {
            // The other single quotes belong to lifetimes and labels.
            let quote = at(index);
            let mut end = index + 1;
            while end < source.len() && at(end) != quote {
                end += if at(end) == '\\' { 2 } else { 1 };
            }
            (end + 1).min(source.len())
        } else {
            index
        };
        if end == index {
            code.push(at(index));
            index += 1;
        } else {
            code.extend((index..end).map(|_| ' '));
            index = end;
        }
    }
    code
}

/// What lies between the parenthesis at the start of `text` and the one that
/// closes it.
fn in_parentheses(text: &str) -> &str {
    let mut depth = 0;
    for (index, ch) in text.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return &text[1..index];
        }
    }
    panic!("a parenthesis is not closed");
}

/// The name of the last function that begins in `code`.
fn last_function(code: &str) -> Option<String> {
    code.rmatch_indices("fn ").find_map(|(index, _)| {
        let name: String = code[index + 3..].chars().take_while(|ch| ch.is_alphanumeric() || *ch == '_').collect();
        let whole_word = !code[..index].ends_with(|ch: char| ch.is_alphanumeric() || ch == '_');
        (whole_word && !name.is_empty()).then_some(name)
    })
}

/// All `asm!` blocks of a source file; `global_asm!` has no such options.
fn blocks(source: &str) -> Vec<Block> {
    let code = only_code(source);
    let mut found = Vec::new();
    for (index, name) in code.match_indices("asm!") {
        if code[..index].ends_with('_') {
            continue;
        }
        let operands = in_parentheses(&code[index + name.len()..]);
        let options = operands
            .match_indices("options(")
            .flat_map(|(at, name)| in_parentheses(&operands[at + name.len() - 1..]).split(','))
            .map(|option| option.trim().to_string())
            .filter(|option| !option.is_empty())
            .collect();
        found.push(Block {
            function: last_function(&code[..index]).expect("an asm! block outside of a function"),
            options,
        });
    }
    found
}

/// All source files below `folder`.
fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// Every `asm!` block of the kernel with the path of its file.
fn blocks_of_the_kernel() -> Vec<(String, Block)> {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let root = project.join("kernel/src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    let shared = blocks(&fs::read_to_string(project.join(SPECULATION)).unwrap());
    let mut all: Vec<(String, Block)> = shared.into_iter().map(|block| (SPECULATION.to_string(), block)).collect();
    for file in files {
        let name = file.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        let source = fs::read_to_string(&file).unwrap();
        all.extend(blocks(&source).into_iter().map(|block| (name.clone(), block)));
    }
    all
}

#[test]
fn nothing_may_be_moved_across_the_instructions_that_change_something() {
    let all = blocks_of_the_kernel();
    for (file, function) in BARRIERS {
        let mut here = all.iter().filter(|(name, block)| name == file && block.function == function).peekable();
        assert!(here.peek().is_some(), "{file} has no function {function} with assembly; the list here is out of date");
        for (_, block) in here {
            for option in LOOSE {
                assert!(!block.says(option), "{function} in {file} must not say `{option}`: it is a barrier");
            }
        }
    }
}

#[test]
fn only_reads_of_registers_say_that_they_have_nothing_to_do_with_memory() {
    let all = blocks_of_the_kernel();
    let loose: Vec<(&str, &str)> = all
        .iter()
        .filter(|(_, block)| block.says("nomem"))
        .map(|(file, block)| (file.as_str(), block.function.as_str()))
        .collect();
    for (file, function) in &loose {
        assert!(
            READS.contains(&(*file, *function)),
            "{function} in {file} says `nomem`; if all it does is to read a register, enter it in the list here"
        );
    }
    for entry in READS {
        assert!(loose.contains(&entry), "{} in {} does not say `nomem`; the list here is out of date", entry.1, entry.0);
    }
}

#[test]
fn the_kernel_waits_wherever_a_program_has_named_a_place() {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for (file, function) in WAITS {
        let code = only_code(&fs::read_to_string(project.join(file)).unwrap());
        let waits = code.match_indices("barrier();").any(|(at, _)| last_function(&code[..at]).as_deref() == Some(function));
        assert!(waits, "{function} in {file} does not wait between the check of a number and its first use");
    }
}

/// On the careful way into the kernel a processor must not go anywhere by what it has learned from
/// a program, before it is told not to, or after it is told that it may again. Where an instruction
/// says itself where it leads, there is nothing to guess.
#[test]
fn the_careful_way_into_the_kernel_goes_nowhere_by_a_register_or_by_memory() {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let source = fs::read_to_string(project.join("kernel/src/arch/gate.rs")).unwrap();
    let (_, code) = source.split_once(".section .gate").unwrap();
    let (code, _) = code.split_once(".org duffos_gate_code").unwrap();
    let mut ways_to_programs = 0;
    for line in code.lines().map(str::trim).filter(|line| !line.starts_with("//")) {
        let (instruction, target) = line.split_once(' ').unwrap_or((line, ""));
        let leads_on = instruction.starts_with('j') || instruction == "call";
        let is_a_place = target.starts_with("duffos_gate_") || target.starts_with(|digit: char| digit.is_ascii_digit());
        assert!(!leads_on || is_a_place, "`{line}` goes where a processor may guess");
        assert!(!instruction.starts_with("ret"), "`{line}` goes where a processor may guess");
        ways_to_programs += usize::from(instruction == "verw");
    }
    // One before a program goes on, and one before what an NMI has interrupted does.
    assert_eq!(ways_to_programs, 2);
}

#[test]
fn the_blocks_of_a_source_are_found_with_their_options() {
    let source = r##"
        // asm!("cli", options(nomem))
        /* fn hidden() { asm!("cli", options(nomem)) } */
        global_asm!(r#" fn not_this: asm!("x", options(nomem)) "# , options(raw));
        pub fn first<'a>(text: &'a str) -> char {
            let sign = ')';
            let text = "options(nomem) \" fn wrong(";
            unsafe { asm!("cli", options(nomem, nostack)) }
            sign
        }
        unsafe fn second(value: u64) {
            asm!(
                "mov cr3, {}", // options(nomem)
                in(reg) (value + (1)),
                options(nostack),
                options(preserves_flags),
            );
            asm!("nop (");
        }
    "##;
    let block = |function: &str, options: &[&str]| Block {
        function: function.to_string(),
        options: options.iter().map(|option| option.to_string()).collect(),
    };
    assert_eq!(
        blocks(source),
        [
            block("first", &["nomem", "nostack"]),
            block("second", &["nostack", "preserves_flags"]),
            block("second", &[])
        ]
    );
}
