# Unsafe code

`unsafe` is confined to the modules that talk to the CPU or to memory the
compiler knows nothing about: `arch/` (ports, control registers, descriptor
tables, interrupt entry, the records of the processors, the page in which a
processor begins, the registers of the programs), `mm/` (page tables, the heap
with its large pieces and its cushion, the memory for a password, MMIO and DMA
windows, the pages that go to swap), memory that can be refused (`room.rs`), `boot/` (UEFI calls), the
task switch, the lock primitives, the space for the settings of a PCI device,
the framebuffer writes (`crates/gfx/src/screen.rs`, whose rows the kernel names
once), the RAM disk (copying to and from the memory of the
live image), the address spaces of programs (`mm/user.rs` and `mm/user/`: their
page tables, and the copies between a program's memory and the kernel's), the entry into
ring 3, what the programs in the ACPI tables read and write (`acpi/host.rs`),
the registers that these tables name (`acpi/registers.rs`), the firmware while
the system runs (`firmware.rs`: the calls, and `mm/firmware.rs`: the page
tables they run with), the report of a panic (`crash.rs`: the memory that is
there for it), the ports of the real-time clock, and the heap allocator in
`crates/kcore`. Each block has a `SAFETY` comment, and each module offers a
safe interface: drivers such as AHCI, NVMe, xHCI or PS/2 are written against
`MmioRegion`, `DmaBuffer` and `Port` and contain almost no `unsafe` themselves.
The whole of the USB code, hubs included, has one `unsafe` block, the one that
maps the registers of a controller; the rings, the contexts and the data it
shares with the controller lie in `DmaBuffer`s. `crates/bootui` has two, for
the question whether the firmware has a console and for the files it reads
through it, and the boot manager has two, one of which hands the kernel its
options. The network has two: the one that maps the registers of the adapter,
for all three drivers, and the read of the one byte by which the timer sees
that a frame waits. The sound has five, all of them in the file of its
controller: mapping the registers, the handler of the interrupt finding its own
device again, and a register of the bus for the chipsets of Intel and of AMD.
The interrupts of devices and the random numbers have none outside `arch/`.
Assembly appears in twelve files of the kernel: `arch/port.rs` (port input and
output), `arch/cpu.rs` (flags, control registers, model-specific registers,
CPUID, halting), `arch/gdt.rs` (loading the GDT and the task register),
`arch/percpu.rs` (reading the task register, which says which processor this
is), `arch/fpu.rs` (saving and loading the registers for floating-point numbers
and vectors), `arch/interrupts.rs` (the interrupt entry stubs, the gate of the
system calls, the way into ring 3, loading the IDT), `arch/gate.rs` (the
careful way into the kernel and out of it), `arch/trampoline.rs` (the first
instructions of a further processor), `arch/speculation.rs` (filling the return
buffer, emptying the buffers before a processor halts), `task/switch.rs` (the
task switch), `panic.rs` (capturing the registers for the report) and
`user/selftest.rs` (the small program the kernel tests user space with); and
one instruction, the barrier `lfence`, is in `crates/kcore/src/speculation.rs`.
An instruction that changes what the CPU does with memory or with interrupts,
or that starts a device (`cli`, `sti`, `hlt`, a load of CR0, CR3 or CR4,
`invlpg`, `wrmsr`, `out`), must not say `options(nomem)`: that would allow the
compiler to move reads and writes of memory across it. Only the functions that
read a register may say it. No run shows such a mistake reliably, so a test of
the build tool (`xtask/tests/barriers.rs`) reads the source of the kernel and
holds it against a list of both kinds. It also reads the careful way into the
kernel, in which nothing may lead on by a register or by memory: that is where
a processor would guess. The registry, the program manager, the loader, the
users with the rights and the passwords, and the Installer's part of the kernel
contain no `unsafe` at all.

The programs and the SDK are a different matter: a program is ordinary safe
Rust, and the SDK's `unsafe` is in the system call itself (one `int 0x80` in
`sdk/src/sys.rs`) and the functions around it, the allocator, the entry
point, the question what the processor can do, the functions for copying
memory that the compiler expects to find (`sdk/src/support.rs`), and the
beginning of a thread and the locks between threads (`sdk/src/thread.rs`,
`sdk/src/sync.rs`).
