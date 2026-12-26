// The ways to rest of the processors of a laptop. The firmware names the good ones only to a
// system that has said that it knows `mwait`. One of them needs a port instead.
//
// Event 0x0D plugs the computer in, and out again: plugged in, only the one with the port
// is left.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TRESTS", 1)
{
    External (\_SB.CPUS.C000, DeviceObj)

    Scope (\_SB.CPUS.C000)
    {
        Name (KNOW, Zero)
        Name (PLUG, Zero)

        Method (_OSC, 4)
        {
            CreateDWordField (Arg3, 0, STAT)
            CreateDWordField (Arg3, 4, ABLE)
            KNOW = ABLE
            STAT = Zero
            Return (Arg3)
        }

        Method (_CST)
        {
            If (PLUG)
            {
                Return (Package ()
                {
                    1,
                    Package () { ResourceTemplate () { Register (SystemIO, 8, 0, 0x0415, 1) }, 3, 400, 250 }
                })
            }
            // `mwait` for C1 and for the others, and each processor by itself.
            If ((KNOW & 0x0318) != 0x0318)
            {
                Return (Package ()
                {
                    1,
                    Package () { ResourceTemplate () { Register (FFixedHW, 0, 0, 0, 0) }, 1, 1, 1000 }
                })
            }
            Return (Package ()
            {
                4,
                Package () { ResourceTemplate () { Register (FFixedHW, 1, 2, 0x00, 1) }, 1, 1, 1000 },
                Package () { ResourceTemplate () { Register (FFixedHW, 1, 2, 0x21, 1) }, 2, 150, 500 },
                Package () { ResourceTemplate () { Register (SystemIO, 8, 0, 0x0415, 1) }, 3, 400, 250 },
                Package () { ResourceTemplate () { Register (FFixedHW, 1, 2, 0x60, 1) }, 3, 1034, 200 }
            })
        }
    }

    Scope (\_GPE)
    {
        Method (_E0D)
        {
            \_SB.CPUS.C000.PLUG = 1 - \_SB.CPUS.C000.PLUG
            Notify (\_SB.CPUS.C000, 0x81)
        }
    }
}
