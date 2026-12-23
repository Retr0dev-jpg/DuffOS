// A laptop that nobody has built, put together from what the tables of real
// ones have: a battery behind the embedded controller that counts in ampere-
// hours, a touchpad on I2C, a link device, a screen, three ways to rest.
//
// laptop.aml is what the compiler of Intel makes of it: iasl laptop.asl
DefinitionBlock ("", "DSDT", 2, "DUFFOS", "LAPTOP", 1)
{
    Name (PICM, 0)
    Method (_PIC, 1) { PICM = Arg0 }
    Name (\_S5, Package () { 7, 7, 0, 0 })

    // Whether the embedded controller can be asked.
    Name (ECRD, 0)

    Scope (\_GPE)
    {
        Method (_L1D)
        {
            Notify (\_SB.PCI0.LPCB.EC0.LID0, 0x80)
            Notify (\_SB.PCI0.GFX0.LCD0, 0x86)
        }
    }

    Scope (\_SB)
    {
        PowerResource (PWR0, 3, 0)
        {
            Method (_STA) { Return (1) }
            Method (_ON) { }
            Method (_OFF) { }
        }

        Device (PCI0)
        {
            Name (_HID, EisaId ("PNP0A08"))
            Name (_CID, EisaId ("PNP0A03"))
            Name (_BBN, 0)
            Name (_CRS, ResourceTemplate ()
            {
                WordBusNumber (ResourceProducer, MinFixed, MaxFixed, PosDecode, 0, 0, 0xFE, 0, 0xFF)
            })

            Method (_PRT)
            {
                If (PICM)
                {
                    Return (Package ()
                    {
                        Package () { 0x001CFFFF, 0, 0, 16 },
                        Package () { 0x001CFFFF, 1, 0, 17 },
                        Package () { 0x001CFFFF, 2, 0, 18 },
                        Package () { 0x001CFFFF, 3, 0, 19 },
                        Package () { 0x001FFFFF, 0, LNKA, 0 }
                    })
                }
                Return (Package () { Package () { 0x001CFFFF, 0, LNKA, 0 } })
            }

            Method (_OSC, 4)
            {
                CreateDWordField (Arg3, 0, CDW1)
                CreateDWordField (Arg3, 8, CDW3)
                If (Arg0 == ToUUID ("33DB4D5B-1FF7-401C-9657-7441C03DD766"))
                {
                    CDW3 &= 0x15
                    Return (Arg3)
                }
                CDW1 |= 4
                Return (Arg3)
            }

            // A switch between the pins of the bus and the old interrupts.
            Device (LNKA)
            {
                Name (_HID, EisaId ("PNP0C0F"))
                Name (_PRS, ResourceTemplate ()
                {
                    StartDependentFn (0, 0)
                    {
                        IRQ (Level, ActiveLow, Shared) { 3, 4, 5, 6, 7, 10, 11, 12, 14, 15 }
                    }
                    EndDependentFn ()
                })
                Method (_STA)
                {
                    If (^^LPCB.PRQA & 0x80) { Return (0x09) }
                    Return (0x0B)
                }
                Method (_CRS, 0, Serialized)
                {
                    Name (BUFF, ResourceTemplate () { IRQ (Level, ActiveLow, Shared, LINE) { } })
                    CreateWordField (BUFF, LINE._INT, BITS)
                    BITS = 0
                    If (!(^^LPCB.PRQA & 0x80)) { BITS = 1 << (^^LPCB.PRQA & 0x0F) }
                    Return (BUFF)
                }
                Method (_SRS, 1)
                {
                    CreateWordField (Arg0, 1, BITS)
                    FindSetRightBit (BITS, Local0)
                    Local0--
                    ^^LPCB.PRQA = Local0
                }
                Method (_DIS) { ^^LPCB.PRQA |= 0x80 }
            }

            Device (RP01)
            {
                Name (_ADR, 0x001C0000)
                Device (PXSX) { Name (_ADR, 0) }
            }

            Device (GFX0)
            {
                Name (_ADR, 0x00020000)
                Device (LCD0)
                {
                    Name (_ADR, 0x0400)
                    Name (LEVL, 80)
                    Method (_BCL)
                    {
                        Return (Package () { 80, 40, 0, 5, 10, 20, 40, 60, 80, 100 })
                    }
                    Method (_BCM, 1) { LEVL = Arg0 }
                    Method (_BQC) { Return (LEVL) }
                }
            }

            Device (I2C1)
            {
                Name (_ADR, 0x00150001)
                Device (TPD0)
                {
                    Name (_HID, "ELAN0670")
                    Name (_CID, "PNP0C50")
                    Name (_CRS, ResourceTemplate ()
                    {
                        I2cSerialBusV2 (0x15, ControllerInitiated, 400000, AddressingMode7Bit, "\\_SB.PCI0.I2C1")
                        GpioInt (Level, ActiveLow, ExclusiveAndWake, PullDefault, 0, "\\_SB.GPI0") { 0x1B }
                    })
                    Method (_DSM, 4)
                    {
                        If (Arg0 == ToUUID ("3CDFF6F7-4267-4555-AD05-B30A3D8938DE"))
                        {
                            If (Arg2 == 0) { Return (Buffer () { 0x03 }) }
                            If (Arg2 == 1) { Return (0x20) }
                        }
                        Return (Buffer () { 0x00 })
                    }
                }
            }

            Device (LPCB)
            {
                Name (_ADR, 0x001F0000)
                OperationRegion (PIRQ, PCI_Config, 0x60, 4)
                Field (PIRQ, ByteAcc, NoLock, Preserve) { PRQA, 8 }

                Device (EC0)
                {
                    Name (_HID, EisaId ("PNP0C09"))
                    Name (_GPE, 0x17)
                    Name (_CRS, ResourceTemplate ()
                    {
                        IO (Decode16, 0x62, 0x62, 0, 1)
                        IO (Decode16, 0x66, 0x66, 0, 1)
                    })
                    OperationRegion (ERAM, EmbeddedControl, 0, 0xFF)
                    Field (ERAM, ByteAcc, Lock, Preserve)
                    {
                        Offset (0x10),
                        BSTA, 8,
                        BRAT, 16,
                        BREM, 16,
                        BVOL, 16,
                        BFUL, 16,
                        BDES, 16,
                        BDVO, 16,
                        BCYC, 16,
                        Offset (0x30),
                        TCPU, 8,
                        LIDS, 1,
                        ACIN, 1,
                        Offset (0x40),
                        BMDL, 64
                    }
                    Method (_REG, 2)
                    {
                        If (Arg0 == 3) { ECRD = Arg1 }
                    }

                    Device (BAT0)
                    {
                        Name (_HID, EisaId ("PNP0C0A"))
                        Method (_STA)
                        {
                            If (ECRD) { Return (0x1F) }
                            Return (0x0F)
                        }
                        Name (INFO, Package ()
                        {
                            0, 1, 0xFFFFFFFF, 0xFFFFFFFF, 1, 0xFFFFFFFF, 0, 0, 0, 95000,
                            0xFFFFFFFF, 0xFFFFFFFF, 1000, 500, 10, 10, "", "", "", "", 1
                        })
                        Method (_BIX, 0, Serialized)
                        {
                            INFO [2] = BDES
                            INFO [3] = BFUL
                            INFO [5] = BDVO
                            INFO [6] = BDES / 10
                            INFO [7] = BDES / 25
                            INFO [8] = BCYC
                            INFO [16] = ToString (BMDL, 8)
                            INFO [18] = "LION"
                            INFO [19] = "SMP"
                            Return (INFO)
                        }
                        Method (_BST, 0, Serialized)
                        {
                            Name (STAT, Package (4) { })
                            STAT [0] = BSTA
                            STAT [1] = BRAT
                            STAT [2] = BREM
                            STAT [3] = BVOL
                            Return (STAT)
                        }
                    }
                    Device (AC)
                    {
                        Name (_HID, "ACPI0003")
                        Method (_PSR) { Return (ACIN) }
                    }
                    Device (LID0)
                    {
                        Name (_HID, EisaId ("PNP0C0D"))
                        Method (_LID) { Return (LIDS) }
                        Name (_PRW, Package () { 0x1D, 3, PWR0 })
                    }
                }
            }
        }

        Device (GPI0)
        {
            Name (_HID, "INT34BB")
            Name (_CRS, ResourceTemplate () { Memory32Fixed (ReadWrite, 0xFD6A0000, 0x10000) })
        }

        Processor (PR00, 1, 0x1810, 6)
        {
            // What the system can do; without it there is only the first way.
            Name (ABLE, 0)
            Method (_PDC, 1)
            {
                CreateDWordField (Arg0, 8, BITS)
                ABLE = BITS
            }
            Method (_CST)
            {
                If (ABLE & 0x10)
                {
                    Return (Package ()
                    {
                        3,
                        Package () { ResourceTemplate () { Register (FFixedHW, 1, 2, 0x00, 1) }, 1, 1, 1000 },
                        Package () { ResourceTemplate () { Register (FFixedHW, 1, 2, 0x33, 3) }, 2, 150, 200 },
                        Package () { ResourceTemplate () { Register (FFixedHW, 1, 2, 0x60, 3) }, 3, 1034, 100 }
                    })
                }
                Return (Package ()
                {
                    1,
                    Package () { ResourceTemplate () { Register (FFixedHW, 1, 2, 0x00, 1) }, 1, 1, 1000 }
                })
            }
        }
    }

    Scope (\_TZ)
    {
        ThermalZone (TZ00)
        {
            Method (_TMP)
            {
                If (ECRD) { Return (2732 + \_SB.PCI0.LPCB.EC0.TCPU * 10) }
                Return (3010)
            }
            Method (_CRT) { Return (2732 + 1050) }
            Method (_PSV) { Return (2732 + 950) }
            Name (_TZP, 100)
        }
    }
}
