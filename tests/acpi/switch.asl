// Two devices with one supply, and a method for when the computer is switched off.
// What is on stands in the bytes of QEMU's pc-testdev:
//
//   0xe0  the supply: 1 on, 0 off
//   0xe1  the first device: 1 on, 0 off, 2 it was switched on without its supply
//   0xe2  the second one in the same way
//   0xe3  the state that the computer was said to go to
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TSWITCH", 1)
{
    OperationRegion (TEST, SystemIO, 0xE0, 4)
    Field (TEST, ByteAcc, NoLock, Preserve) { SUPP, 8, ONEA, 8, ONEB, 8, GOTO, 8 }

    Scope (\_SB)
    {
        PowerResource (SUP0, 0, 0)
        {
            Method (_STA) { Return (SUPP) }
            Method (_ON) { SUPP = 1 }
            Method (_OFF) { SUPP = 0 }
        }
        Device (SWIA)
        {
            Name (_HID, "TEST0030")
            Name (_PR0, Package () { SUP0 })
            Method (_PS0) { If (SUPP) { ONEA = 1 } Else { ONEA = 2 } }
            Method (_PS3) { ONEA = 0 }
        }
        Device (SWIB)
        {
            Name (_HID, "TEST0031")
            Name (_PR0, Package () { SUP0 })
            Method (_PS0) { If (SUPP) { ONEB = 1 } Else { ONEB = 2 } }
            Method (_PS3) { ONEB = 0 }
        }
        // Another board of the same maker has this one.
        Device (SWIC)
        {
            Name (_HID, "TEST0031")
            Name (_STA, 0)
            Method (_PS0) { ONEB = 3 }
        }
    }
    Method (\_PTS, 1) { GOTO = Arg0 }
}
