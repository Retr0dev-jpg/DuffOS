# Adding something to the system

**Code:** `crates/abi/`, `kernel/src/user/syscall/`, `crates/registry/src/system/`, `crates/shell/src/commands/`, `crates/permits/`, `crates/gfx/src/theme.rs`, `crates/gfx/src/icons.rs`, `kernel/src/net/adapter.rs`, `kernel/src/drivers/usb/class.rs`, `xtask/src/script/`

What the system is most often asked to have one more of stands in a list, and each entry in a file of its own or of its
group. You write that file and add a line to the list; the comment at the head of the list says what belongs there. The
last column names what fails if you forget something. `<apps>` is the repository of the programs.

## System calls and the contract with programs

| One more | The file | The list | What notices a mistake |
|---|---|---|---|
| system call | number and arguments in `crates/abi/src/call.rs`; the answer `call::NAME =>` in the file of its group in `kernel/src/user/syscall/`; the function for programs in `sdk/src/` | the table in `crates/abi/src/contract.rs`, under the next version; for a new group also `dispatch` in `kernel/src/user/syscall/mod.rs` | `crates/abi/tests/frozen.rs` |
| error, number or structure of the contract | the file of its area in `crates/abi/src/` | the tables of `contract.rs` | the same test |
| library that programs share | a folder like `<apps>/tls/`; its table in `crates/abi/src/libraries.rs` (numbers and addresses only, new functions at the end); the call in the SDK, which has to do without a missing library | `programs.txt` with the path `/System/Libraries/<id>.dlib`; `contract.rs` | the build, and the same test |

**Versions.** What is new goes under the version after the present one (`ABI_VERSION` in `crates/abi/src/lib.rs`) and is
*planned* until that version is released: until then it may change, and no program may count on it. At the release:

1. Move what has not been built to the version after it.
2. Raise `ABI_VERSION`. The test fails and writes the text file of the new version into `target/tmp`.
3. Look that file through and put it beside the older ones in `crates/abi/tests/`. It is never changed again.

**Calls that need a right.** A path of a file goes through `rights::with_files`; work with the `files()` it gives you, which act
as the user and not as the system. A change that concerns everybody begins with `rights::administrator`. To
check: `faults.app reach <path>`, which tries every way to a file, and the scenarios `s5-two-homes` and
`s2-rights-users`. A kind of file that not everybody may see also needs its zone in `crates/guard/src/rules.rs`.

## Permissions, settings and commands

| One more | The file | The list | What notices a mistake |
|---|---|---|---|
| permission a program can ask for | `Word` in `crates/permits/src/asks.rs`; the rule that asks for it in `crates/guard/src/rules.rs` | `WORDS` in `asks.rs` | the tests of both crates |
| kind of rule of the firewall | `crates/permits/src/reach.rs`: how it is written and how precise it is | the order of precision there | the table of all pairs in `crates/permits/src/reach/tests.rs` |
| setting of the system | a `Setting` in the file of its group in `crates/registry/src/system/`; its field in `Settings` (`crates/kcore/src/settings.rs`) | `SETTINGS` of that file; a new group in `GROUPS` (`mod.rs`) | the test of the group, which has an example for each key |
| setting each user has for himself | the same; programs write it with `registry::settings_key` of the SDK, the kernel with `write_together` | also `PERSONAL` in `crates/registry/src/system/mod.rs` | the tests there; `s5-two-homes` |
| setting needed before there is a volume | the same, and a line in `StartSettings` (`crates/boot/src/settings.rs`): 512 bytes for all of them | none | the tests there; `s2-start-settings` |
| setting of the network | `crates/registry/src/network.rs` | the same file | its tests |
| command of the prompt | `crates/shell/src/commands/<name>.rs` with a `Command` | `commands!` in `commands/mod.rs`, where `help` is to list it | `help_lists_every_command` in `crates/shell/tests/commands.rs` |

## What the user sees

| One more | The file | The list | What notices a mistake |
|---|---|---|---|
| program of the system | its folder in `<apps>`, and a line in `programs.txt` | `SYSTEM` in `crates/registry/src/programs.rs`, if it is in the Menu, opens files or is started by name. A new row in the Menu moves the clicks of scenarios | the build, if the note of the program says something else; `p4-program-files` |
| page of Settings | `<apps>/settings/src/pages/<name>.rs` with the trait `Page` | `pages!` in `pages/mod.rs`, below the others | the compiler; the scenarios that step through the pages |
| page of the first start | `<apps>/welcome/src/pages/<name>.rs` with the trait `Page` | `all()` in `pages/mod.rs` | the scenarios `i7-first-start...` |
| sign of the taskbar | a type with the trait `TraySign` (`kernel/src/gui/desktop/tray.rs`) | `signs()` there, counted from the clock to the left; call `desktop::signs_changed()` when it changes | the scenarios of the taskbar |
| thing painted over the windows | a word in `What` (`kernel/src/gui/desktop/paint.rs`): its reach, what it hides, how it is drawn | `layers()` there; call `add_damage` when it changes | builds with the feature `check-painting`, such as `d8-painting-twice` |
| picture | `Icon` in `crates/gfx/src/icons.rs`, and its drawing | `ALL` and `NAMES`, at the end: programs name pictures by number | `crates/gfx/tests/frozen.rs` |
| colour | a role with its light and dark colour | `roles!` in `crates/gfx/src/theme.rs` | `crates/gfx/src/theme/tests.rs` (contrast), `crates/gfx/tests/palette.rs` |
| text | `tr`, `t!` or `tf!` of `crates/lang` around the English words, and a line in `languages/` ([how](../../languages/README.md)) | none | `cargo xtask words` lists what is missing |
| language | a folder in `languages/`, here and in `<apps>`, with a `language.txt` | for the texts before the desktop (`boot.txt`), `BUILT_IN` in `crates/bootui/src/words.rs` | the tests of the build tool; `cargo xtask words` |
| place for the clock | a line in `crates/net/src/places.rs`, whose first name never changes; new rules as a `Summer` in `crates/net/src/summer.rs` | `PLACES` | `crates/net/tests/summer.rs` |

## Keyboards and devices

| One more | The file | The list | What notices a mistake |
|---|---|---|---|
| layout of the keyboard | `crates/kcore/src/keyboard/layouts.rs` | the same file; its name in `layout_title` (`crates/registry/src/system/keyboard.rs`) | the tests beside it: all of ASCII can be typed |
| key that programs are told of | `Key` in `crates/kcore/src/keyboard/mod.rs`; its number in `crates/gfx/src/window.rs`, behind `KEY_SYSTEM` and not in `NAMED_KEYS` | `key_number` and `key_of` there | `crates/gfx/tests/frozen.rs` |
| network adapter | for a driver that is there, its numbers in `e1000.rs`, `igb.rs` or `realtek.rs` in `crates/kcore/src/`, as `untried` until somebody has run it; else a driver with a `Model` and an `Adapter` | `DRIVERS` in `kernel/src/net/adapter.rs` | the tests of the table; the log says that an adapter is untried |
| kind of USB device | a file in `kernel/src/drivers/usb/` with a `ClassDriver` and a `Function` | `CLASSES` in `class.rs` | the log says what each device is used for |
| device that plays | a type with the trait `Output` (`kernel/src/audio/output.rs`) | `start` in `kernel/src/audio/mod.rs`; one that comes later goes to `audio::add` | the scenarios `a9-sound-...`, which listen |
| device only ACPI knows | its `Role` in `crates/aml/src/power.rs`, by its ID; the driver uses `resources`, `power_on` and `dsm` | `find` in `kernel/src/acpi/devices/mod.rs` | the scenarios `e-acpi-...` and `b-i2c-...` |
| device that interrupts | its driver calls `irq::attach`. The handler can be called for another device on the same line, so it asks its own first | none | the scenarios `b-irq-...` |

## Inside the kernel, and for tests

| One more | The file | The list | What notices a mistake |
|---|---|---|---|
| lock held while others are taken | where you need it, with a name | `RULES` in `kernel/src/sync/mod.rs`, and the comment above it ([Locks](tasks.md#locks)) | every scenario with the feature `test-mirror` |
| memory whose size somebody else has said | `room::zeros`, `copy`, `list` or `text` in place of `vec!`, and an answer for when there is none | none | `k-memory-refused` |
| folder below `/System` for one version only | the folder, with a `version.txt` | `FOLDERS` in `crates/pack/src/versions.rs` | `crates/setup/tests/setup/versions.rs` |
| ACPI table for a scenario | `tests/acpi/<name>.asl`; `cargo xtask acpi-tables` makes the rest | none | `cargo xtask acpi-tables --check` |
| option or step of a scenario | a function in the file of its area in `xtask/src/script/`, described in the head comment | `AREA` of that file | a test of the runner |
