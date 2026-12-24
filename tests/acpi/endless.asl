// Methods that never end: one that keeps the processor busy, when the devices are
// got ready, and one that sleeps, when the computer is switched off. What comes
// behind the first one has its turn all the same, and writes 0x33 to the port 0xe0
// of QEMU's pc-testdev.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TENDLESS", 1)
{
    OperationRegion (TEST, SystemIO, 0xE0, 4)
    Field (TEST, ByteAcc, NoLock, Preserve) { DONE, 8 }

    Scope (\_SB)
    {
        Device (LOOP)
        {
            Name (_HID, "TEST0020")
            Method (_INI) { Local0 = 0  While (One) { Local0++ } }
        }
        Device (NEXT)
        {
            Name (_HID, "TEST0021")
            Method (_INI) { DONE = 0x33 }
        }
    }
    Method (\_PTS, 1) { While (One) { Sleep (100) } }
}
