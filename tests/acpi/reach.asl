// A table that reaches for what belongs to the kernel, for a machine of the kind
// q35. Each device does one such thing in its `_INI`, and nothing behind it: what
// is written would do harm, so a kernel that lets one through does not come far.
// The last two do what a table may.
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
    }
}
