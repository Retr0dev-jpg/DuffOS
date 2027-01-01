# Unsafe code and assembly

**Code:** `kernel/src/arch/`, `kernel/src/mm/`, `kernel/src/util.rs`, `crates/kcore/src/speculation.rs`, `crates/gfx/src/screen.rs`, `sdk/src/sys.rs`, `sdk/src/rt.rs`, `xtask/tests/barriers.rs`

`unsafe` is allowed only in small modules that talk to the processor, or to memory the compiler knows nothing about.
Each offers a safe interface to the rest, and each block has a `// SAFETY:` comment that says why it holds.

## Before you write `unsafe`

Look for what is there already. Drivers are written against these and need very little `unsafe` themselves:

| You want to | Use |
|---|---|
| read and write registers of a device in memory | `MmioRegion` (`kernel/src/mm/mmio.rs`) |
| share memory with a device | `DmaBuffer` (`kernel/src/mm/dma.rs`) |
| read and write an I/O port | `inb`, `outb` and the like (`kernel/src/arch/port.rs`). They are `unsafe`: wrap them in safe methods for the ports your driver owns |
| copy from and to the memory of a program | `AddressSpace` (`kernel/src/mm/user.rs`) |
| paint on the screen | `Screen` (`crates/gfx/src/screen.rs`) |
| keep memory of a size somebody else has said | `room` (`kernel/src/room.rs`) |

## Where it is

| Place | For what |
|---|---|
| `kernel/src/arch/` | Ports, control registers, descriptor tables, interrupts, the entry into ring 3, registers of programs, further processors |
| `kernel/src/mm/` | Page tables, heap, large pieces, the address spaces of programs, swap, windows for devices |
| `kernel/src/boot/`, `kernel/src/firmware.rs` | Calls to the firmware |
| `kernel/src/task/`, `kernel/src/sync/` | The task switch and the locks |
| `kernel/src/acpi/` | What the programs in the ACPI tables read and write |
| `kernel/src/drivers/` | Above all mapping the registers of a device, the settings of PCI devices, ports, the RAM disk |
| `kernel/src/panic.rs`, `kernel/src/crash.rs` | The report of a panic |
| `crates/kcore/src/heap.rs` | The heap allocator |
| `crates/abi/`, `crates/tls/` | Structures seen as bytes, and the tables of the libraries that programs share |
| `crates/bootui/`, `bootmgr/` | The console and the files of the firmware |
| `sdk/` | The system call (`int 0x80` in `sdk/src/sys.rs`) and the functions around it, the allocator, the entry point, threads and locks |

Single blocks are in a few other files; `grep -rn unsafe` finds them. The registry, the program manager, the loader,
and the parts for users, rights, passwords and installing (`kernel/src/registry.rs`, `kernel/src/apps.rs`,
`kernel/src/user/loader.rs`, `kernel/src/users.rs`, `kernel/src/rights.rs`, `kernel/src/password.rs`,
`kernel/src/installer.rs`) have none, and it should stay that way.

`aml`, `audio`, `bluetooth`, `crypt`, `hid`, `media`, `player`, `print`, `secrets` and `uvc` forbid it
(`#![forbid(unsafe_code)]`). A new crate that reads what strangers send should do the same. Programs are ordinary safe Rust
on top of the SDK.

## Assembly

There is assembly in these files only:

* in `kernel/src/arch/`: `cpu.rs`, `fpu.rs`, `gate.rs`, `gdt.rs`, `idle.rs`, `interrupts.rs`, `percpu.rs`, `port.rs`,
  `speculation.rs`, `trampoline.rs`;
* elsewhere in the kernel: `kernel/src/task/switch.rs`, `kernel/src/panic.rs`, `kernel/src/user/selftest.rs`;
* in `crates/kcore/src/speculation.rs`: the barrier `lfence`;
* in the SDK: `sys.rs`, `rt.rs`, `thread.rs`, `support.rs`, `cpu.rs`.

**An instruction that changes what the processor does with memory or interrupts, or that starts a device, must not say
`options(nomem)`.** This goes for `cli`, `sti`, `hlt`, `mwait`, loads of CR0, CR3 and CR4, `invlpg`, `wrmsr` and `out`. With
it the compiler may move reads and writes of memory across the instruction. Only functions that just read a register
may say it.

No run shows such a mistake reliably, so the test `xtask/tests/barriers.rs` reads the source of the kernel. It fails
until a new function stands in the right one of its lists:

| List | What belongs there |
|---|---|
| `BARRIERS` | functions whose instructions change something |
| `READS` | functions that only read a register |
| `WAITS` | functions in which a number from a program becomes a place in memory: they have to call the barrier against speculation after the check |

It also checks that the careful way into the kernel (`kernel/src/arch/gate.rs`) has no jump by a register or by memory,
because that is where a processor would guess.
