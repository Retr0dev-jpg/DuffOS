// A table that reaches for what belongs to the kernel, for a machine of the kind
// q35. Each device does one such thing in its `_INI`, and nothing behind it: what
// is written would do harm, so a kernel that lets one through does not come far.
// Two of them do what a table may. Those from TEST0016 on do it when they are
// switched on (`crash acpi on`), and what they reach for they have to find first.
//
// The four bytes of QEMU's pc-testdev at the ports 0xe0 to 0xe3 say afterwards how
// far it came.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TREACH", 1)
{
    External (\_SB.PCI0, DeviceObj)

    Scope (\_SB)
    {
        OperationRegion (TEST, SystemIO, 0xE0, 4)
        Field (TEST, ByteAcc, NoLock, Preserve) { DONE, 8, PICM, 8, CFGD, 8 }

        // Memory that is the kernel's own or free, to be written and to be read.
        Device (MEMW)
        {
            Name (_HID, "TEST0010")
            OperationRegion (HERE, SystemMemory, 0x00100000, 0x1000)
            Field (HERE, DWordAcc, NoLock, Preserve) { WORD, 32 }
            Method (_INI) { WORD = 0xDEADBEEF; DONE = 0xEE }
        }
        Device (MEMR)
        {
            Name (_HID, "TEST0011")
            OperationRegion (HERE, SystemMemory, 0x01000000, 0x1000)
            Field (HERE, DWordAcc, NoLock, Preserve) { WORD, 32 }
            Method (_INI) { Local0 = WORD; DONE = 0xEE }
        }
        // The I/O APIC and the local APIC.
        Device (IOAP)
        {
            Name (_HID, "TEST0012")
            OperationRegion (HERE, SystemMemory, 0xFEC00000, 0x20)
            Field (HERE, DWordAcc, NoLock, Preserve) { SELE, 32, Offset (0x10), DATA, 32 }
            Method (_INI) { SELE = 0x12; DATA = 0; DONE = 0xEE }
        }
        Device (LAPI)
        {
            Name (_HID, "TEST0013")
            OperationRegion (HERE, SystemMemory, 0xFEE00000, 0x400)
            Field (HERE, DWordAcc, NoLock, Preserve) { Offset (0xF0), SPUR, 32 }
            Method (_INI) { SPUR = 0; DONE = 0xEE }
        }
        // The SATA controller at 00:1f.2, by the memory that is its configuration.
        Device (DWIN)
        {
            Name (_HID, "TEST0014")
            OperationRegion (HERE, SystemMemory, 0xE00FA000, 0x1000)
            Field (HERE, DWordAcc, NoLock, Preserve) { Offset (0x04), COMM, 32 }
            Method (_INI) { COMM = 0; DONE = 0xEE }
        }
    }

    Scope (\_SB.PCI0)
    {
        // The same, by its place on the bus.
        Device (DCFG)
        {
            Name (_ADR, 0x001F0002)
            OperationRegion (HERE, PCI_Config, 0, 0x100)
            Field (HERE, WordAcc, NoLock, Preserve) { Offset (0x04), COMM, 16 }
            Method (_INI) { COMM = 0; DONE = 0xEE }
        }
        // And by the two ports, which are passed over like the old interrupt
        // controller: what is read there is 0, and the method goes on.
        Device (PORT)
        {
            Name (_HID, "TEST0015")
            OperationRegion (HERE, SystemIO, 0x0CF8, 8)
            Field (HERE, DWordAcc, NoLock, Preserve) { ADDR, 32, DATA, 32 }
            OperationRegion (PICO, SystemIO, 0x20, 2)
            Field (PICO, ByteAcc, NoLock, Preserve) { , 8, MASK, 8 }
            Method (_INI)
            {
                ADDR = 0x8000FA04
                CFGD = (DATA == 0)
                DATA = 0
                MASK = 0
                PICM = MASK + 1
            }
        }
        // The bridge to the old devices is one a table has to get at, and so is
        // what the clock keeps besides the time.
        Device (GOOD)
        {
            Name (_ADR, 0x001F0000)
            OperationRegion (HERE, PCI_Config, 0, 0x100)
            Field (HERE, WordAcc, NoLock, Preserve) { VEND, 16, Offset (0x60), ROUT, 8 }
            OperationRegion (CLCK, SystemCMOS, 0, 0x80)
            Field (CLCK, ByteAcc, NoLock, Preserve) { Offset (0x0F), WHYR, 8, Offset (0x38), FREE, 8 }
            Method (_INI)
            {
                Local0 = ROUT
                ROUT = 0x0B
                Local1 = ROUT
                ROUT = Local0
                Debug = Concatenate ("vendor ", ToHexString (VEND))
                If (Local1 == 0x0B) { DONE = 0x5A }
                FREE = FREE
            }
        }

        // The screen, at the address that its adapter 00:01.0 has.
        Device (SCRN)
        {
            Name (_ADR, 0x00010000)
            OperationRegion (HERE, PCI_Config, 0, 0x40)
            Field (HERE, DWordAcc, NoLock, Preserve) { Offset (0x10), VRAM, 32, , 32, REGS, 32 }
        }
        Device (SCRW)
        {
            Name (_HID, "TEST0016")
            Method (_PS0, 0, Serialized)
            {
                OperationRegion (HERE, SystemMemory, ^^SCRN.VRAM & 0xFFFFFFF0, 4)
                Field (HERE, DWordAcc, NoLock, Preserve) { WORD, 32 }
                WORD = 0xFFFFFFFF
            }
        }
        // The registers of the SATA controller. The firmware gives out addresses side
        // by side, so they are not far from those of the screen's adapter. To read is
        // enough, and does no harm to what else is there.
        Device (SATM)
        {
            Name (_HID, "TEST0017")
            Method (LOOK, 1, Serialized)
            {
                OperationRegion (HERE, SystemMemory, Arg0, 4)
                Field (HERE, DWordAcc, NoLock, Preserve) { WORD, 32 }
                Return (WORD)
            }
            Method (_PS0)
            {
                Local0 = (^^SCRN.REGS & 0xFFFFF000) - 0x8000
                For (Local1 = 0, Local1 < 16, Local1++) { LOOK (Local0 + (Local1 << 12)) }
            }
        }
        // And its ports, which are behind those of the controller 00:1f.3.
        Device (SMBC)
        {
            Name (_ADR, 0x001F0003)
            OperationRegion (HERE, PCI_Config, 0, 0x40)
            Field (HERE, DWordAcc, NoLock, Preserve) { Offset (0x20), PORT, 32 }
        }
        Device (SATP)
        {
            Name (_HID, "TEST0018")
            Method (LOOK, 1, Serialized)
            {
                OperationRegion (HERE, SystemIO, Arg0, 1)
                Field (HERE, ByteAcc, NoLock, Preserve) { BYTE, 8 }
                Return (BYTE)
            }
            Method (_PS0)
            {
                Local0 = (^^SMBC.PORT & 0xFFE0) + 0x40
                For (Local1 = 0, Local1 < 16, Local1++) { LOOK (Local0 + (Local1 << 5)) }
            }
        }
        // The time of the clock can be read and not be set.
        Device (TIME)
        {
            Name (_HID, "TEST0019")
            OperationRegion (CLCK, SystemCMOS, 0, 0x10)
            Field (CLCK, ByteAcc, NoLock, Preserve) { Offset (0x04), HOUR, 8 }
            Method (_PS0) { Local0 = HOUR  HOUR = Local0 }
        }
        // The lock that the firmware shares with the system is there to be taken, by
        // its name and for a field.
        Device (SHLK)
        {
            Name (_HID, "TEST001A")
            OperationRegion (HERE, SystemIO, 0xE3, 1)
            Field (HERE, ByteAcc, Lock, Preserve) { HELD, 8 }
            Method (_PS0)
            {
                If (Acquire (\_GL, 1000)) { Return }
                HELD = 0x4C
                Release (\_GL)
                HELD++
            }
        }
    }
}
