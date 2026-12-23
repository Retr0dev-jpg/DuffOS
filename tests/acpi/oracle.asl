// A computer that nobody has built, for asking two interpreters the same: the
// one of DuffOS (crates/aml) and ACPICA, which other systems have. What ACPICA
// answered is in oracle.txt, along with the questions.
//
// oracle.aml is this table with numbers of 64 bits. oracle-32.aml is the same one
// with a 1 as its revision, as QEMU's own table has it: numbers have 32 bits then.
DefinitionBlock ("", "DSDT", 2, "DUFFOS", "TORACLE", 1)
{
    // ------------------------------------------------------------------
    // One operation each, with whatever is given to it
    // ------------------------------------------------------------------

    Method (PLUS, 2) { Return (Arg0 + Arg1) }
    Method (LESS, 2) { Return (Arg0 - Arg1) }
    Method (TIMS, 2) { Return (Arg0 * Arg1) }
    Method (OVER, 2) { Return (Arg0 / Arg1) }
    Method (REST, 2) { Return (Arg0 % Arg1) }
    // What two or three values are, together.
    Method (TWOV, 2)
    {
        Local0 = Package (2) { }
        Local0 [0] = Arg0
        Local0 [1] = Arg1
        Return (Local0)
    }
    Method (THRE, 3)
    {
        Local0 = Package (3) { }
        Local0 [0] = Arg0
        Local0 [1] = Arg1
        Local0 [2] = Arg2
        Return (Local0)
    }
    // Both answers of one division.
    Method (BOTH, 2) { Divide (Arg0, Arg1, Local0, Local1) Return (TWOV (Local0, Local1)) }
    Method (LEFT, 2) { Return (Arg0 << Arg1) }
    Method (RIGH, 2) { Return (Arg0 >> Arg1) }
    Method (BAND, 2) { Return (Arg0 & Arg1) }
    Method (BNAN, 2) { Return (NAnd (Arg0, Arg1)) }
    Method (BIOR, 2) { Return (Arg0 | Arg1) }
    Method (BNOR, 2) { Return (NOr (Arg0, Arg1)) }
    Method (BXOR, 2) { Return (Arg0 ^ Arg1) }
    Method (BNOT, 1) { Return (~Arg0) }
    Method (LOWB, 1) { Return (FindSetRightBit (Arg0)) }
    Method (HIGB, 1) { Return (FindSetLeftBit (Arg0)) }
    Method (MORE, 1) { Arg0++ Return (Arg0) }
    Method (FEWR, 1) { Arg0-- Return (Arg0) }

    Method (SAME, 2) { Return (Arg0 == Arg1) }
    Method (ABOV, 2) { Return (Arg0 > Arg1) }
    Method (BELO, 2) { Return (Arg0 < Arg1) }
    Method (ALSO, 2) { Return (Arg0 && Arg1) }
    Method (EITH, 2) { Return (Arg0 || Arg1) }
    Method (NONE, 1) { Return (!Arg0) }

    Method (NUMB, 1) { Return (ToInteger (Arg0)) }
    Method (HEXS, 1) { Return (ToHexString (Arg0)) }
    Method (DECS, 1) { Return (ToDecimalString (Arg0)) }
    Method (BYTS, 1) { Return (ToBuffer (Arg0)) }
    Method (TEXT, 2) { Return (ToString (Arg0, Arg1)) }
    Method (UBCD, 1) { Return (FromBCD (Arg0)) }
    Method (TBCD, 1) { Return (ToBCD (Arg0)) }
    Method (JOIN, 2) { Return (Concatenate (Arg0, Arg1)) }
    Method (LIST, 2) { Return (ConcatenateResTemplate (Arg0, Arg1)) }
    Method (PART, 3) { Return (Mid (Arg0, Arg1, Arg2)) }
    Method (SIZE, 1) { Return (SizeOf (Arg0)) }
    Method (KIND, 1) { Return (ObjectType (Arg0)) }
    Method (ITEM, 2) { Return (DerefOf (Arg0 [Arg1])) }
    // The first element that is Arg1 or more and below Arg2.
    Method (SEEK, 4) { Return (Match (Arg0, MGE, Arg1, MLT, Arg2, Arg3)) }

    // ------------------------------------------------------------------
    // What becomes of a value that is put into something of another kind
    // ------------------------------------------------------------------

    Name (NUMV, 0x4321)
    Name (TXTV, "hello")
    Name (BUFV, Buffer () { 0x10, 0x20, 0x30, 0x40, 0x50, 0x60 })
    Name (PKGV, Package () { 7, "seven", Package () { 8, 9 }, Buffer () { 1, 2 } })

    Method (INTN, 1) { NUMV = 0x4321 NUMV = Arg0 Return (NUMV) }
    Method (INTT, 1) { TXTV = "hello" TXTV = Arg0 Return (TXTV) }
    Method (INTB, 1)
    {
        BUFV = Buffer () { 0x10, 0x20, 0x30, 0x40, 0x50, 0x60 }
        BUFV = Arg0
        Return (BUFV)
    }
    // A local takes over the kind; CopyObject gives it to a name, too.
    Method (INTL, 1) { Local0 = "local" Local0 = Arg0 Return (Local0) }
    Method (COPY, 1)
    {
        Name (THIS, 5)
        CopyObject (Arg0, THIS)
        Return (THIS)
    }
    // Into an element of a package, of a buffer and of a text.
    Method (INTE, 1) { PKGV [1] = Arg0 Return (PKGV) }
    Method (INTY, 2)
    {
        Local0 = Buffer () { 1, 2, 3, 4 }
        Local0 [Arg0] = Arg1
        Return (Local0)
    }
    Method (INTC, 2) { Local0 = "abcd" Local0 [Arg0] = Arg1 Return (Local0) }

    // ------------------------------------------------------------------
    // Fields in buffers
    // ------------------------------------------------------------------

    Name (ROOM, Buffer (16) { 0xF0, 0xE1, 0xD2, 0xC3, 0xB4, 0xA5, 0x96, 0x87 })
    CreateBitField (ROOM, 3, FBIT)
    CreateByteField (ROOM, 1, FBYT)
    CreateWordField (ROOM, 2, FWRD)
    CreateDWordField (ROOM, 3, FDWD)
    CreateQWordField (ROOM, 5, FQWD)
    CreateField (ROOM, 5, 11, FODD)
    CreateField (ROOM, 12, 70, FWID)
    Method (SHOW) { Return (THRE (THRE (FBIT, FBYT, FWRD), THRE (FDWD, FQWD, FODD), FWID)) }
    Method (PUTF, 1) { FODD = Arg0 FBIT = Arg0 Return (ROOM) }
    Method (PUTW, 1) { FWID = Arg0 Return (ROOM) }

    // ------------------------------------------------------------------
    // Fields of the hardware; ACPICA and the test have memory in its place
    // ------------------------------------------------------------------

    OperationRegion (MEMR, SystemMemory, 0x100000, 0x30)
    Field (MEMR, ByteAcc, NoLock, Preserve) { MRAW, 384 }
    Field (MEMR, ByteAcc, NoLock, Preserve) { , 4, MNIB, 4, MODD, 13, , 3, MTHR, 24 }
    Field (MEMR, DWordAcc, NoLock, Preserve) { Offset (8), , 30, MACR, 5, MLON, 40 }
    Field (MEMR, WordAcc, NoLock, WriteAsOnes) { Offset (24), , 3, MONE, 6 }
    Field (MEMR, WordAcc, NoLock, WriteAsZeros) { Offset (28), , 3, MZER, 6 }
    Field (MEMR, AnyAcc, NoLock, Preserve) { Offset (32), IDXR, 8, DATR, 8 }
    IndexField (IDXR, DATR, ByteAcc, NoLock, Preserve) { Offset (0x12), IDXA, 8, , 2, IDXB, 9 }
    Field (MEMR, ByteAcc, NoLock, Preserve) { Offset (40), BSEL, 8 }
    BankField (MEMR, BSEL, 3, ByteAcc, NoLock, Preserve) { Offset (44), BNKA, 12 }

    Method (WIPE) { MRAW = 0 Return (MRAW) }
    Method (FILL)
    {
        Local0 = Buffer (48) { }
        Local1 = 0
        While (Local1 < 48)
        {
            Local0 [Local1] = 0xFF
            Local1++
        }
        MRAW = Local0
        Return (MRAW)
    }
    // Everything there is, after one of the fields was written.
    Method (WRIT, 2)
    {
        Local0 = "?"
        Switch (ToInteger (Arg0))
        {
            Case (0) { MNIB = Arg1 Local0 = MNIB }
            Case (1) { MODD = Arg1 Local0 = MODD }
            Case (2) { MTHR = Arg1 Local0 = MTHR }
            Case (3) { MACR = Arg1 Local0 = MACR }
            Case (4) { MLON = Arg1 Local0 = MLON }
            Case (5) { MONE = Arg1 Local0 = MONE }
            Case (6) { MZER = Arg1 Local0 = MZER }
            Case (7) { IDXA = Arg1 Local0 = IDXA }
            Case (8) { IDXB = Arg1 Local0 = IDXB }
            Case (9) { BNKA = Arg1 Local0 = BNKA }
        }
        Return (TWOV (Local0, MRAW))
    }

    // The state of the laptop, for the questions about both tables: its first
    // byte, the per cent and the degrees.
    External (\_SB.CLSD, FieldUnitObj)
    External (\_SB.UNPL, FieldUnitObj)
    External (\_SB.NOBA, FieldUnitObj)
    External (\_SB.BSTA, FieldUnitObj)
    External (\_SB.BPCT, FieldUnitObj)
    External (\_SB.TEMP, FieldUnitObj)
    Method (SETS, 3)
    {
        \_SB.CLSD = Arg0
        \_SB.UNPL = Arg0 >> 1
        \_SB.NOBA = Arg0 >> 2
        \_SB.BSTA = Arg0 >> 4
        \_SB.BPCT = Arg1
        \_SB.TEMP = Arg2
        Return (Arg0)
    }

    // ------------------------------------------------------------------
    // The way through a method
    // ------------------------------------------------------------------

    // Counts to Arg0, leaves out every third, and stops at Arg1.
    Method (LOOP, 2)
    {
        Local0 = 0
        Local1 = 0
        While (Local0 < Arg0)
        {
            Local0++
            If (Local0 % 3 == 0) { Continue }
            If (Local0 > Arg1) { Break }
            Local1 += Local0
        }
        Return (Local1)
    }
    Method (WHAT, 1)
    {
        If (Arg0 == 1) { Return ("one") }
        ElseIf (Arg0 == 2) { Return ("two") }
        Else { If (Arg0) { Return ("many") } }
        Return ("none")
    }
    Method (FACT, 1)
    {
        If (Arg0 <= 1) { Return (1) }
        Return (Arg0 * FACT (Arg0 - 1))
    }
    // Neither has a Return.
    Method (LAST, 1) { Local0 = Arg0 + 1 }
    Method (VOID) { }
    // A local that is not set on this way.
    Method (UNST, 1) { If (Arg0) { Local3 = 1 } Return (Local3 + 5) }
    // What a method does to what was given to it.
    Method (CHAN, 2) { Arg0 [0] = 0x55 Arg1 = 0x66 Return (Arg1) }
    Method (GIVN)
    {
        Local0 = Buffer () { 1, 2, 3 }
        Local1 = 4
        Local2 = CHAN (Local0, Local1)
        Return (THRE (Local0, Local1, Local2))
    }
    Method (REFS)
    {
        Local0 = 3
        Local1 = RefOf (Local0)
        Local2 = DerefOf (Local1)
        Local1 = 9
        Return (THRE (Local0, Local1, Local2))
    }
    Method (THER)
    {
        Local1 = CondRefOf (NUMV, Local0)
        Return (THRE (CondRefOf (\PLUS), Local1, DerefOf (Local0)))
    }
    // A name that is only there while the method runs, and a mutex.
    Mutex (MUTX, 0)
    Method (OWNN, 1, Serialized)
    {
        Name (MINE, 1)
        MINE += Arg0
        If (Acquire (MUTX, 100)) { Return ("busy") }
        MINE *= 2
        Release (MUTX)
        Return (MINE)
    }
    Method (SYST, 1) { Return (_OSI (Arg0)) }
    Method (SELF) { Return (THRE (_REV, _OS, Timer () > 0)) }

    // ------------------------------------------------------------------
    // What happens while the table is read
    // ------------------------------------------------------------------

    Name (EARL, 1)
    If (_OSI ("Windows 2009")) { Name (WINY, 1) } Else { Name (WINN, 1) }
    If (EARL == 2) { Name (NEVR, 1) }
    Alias (NUMV, ALIA)
    Alias (PLUS, ALIM)
    Name (NAMS, Package () { \_SB.PCI0, NUMV, "text", 0x12 })
    Name (HOLE, Package (4) { 1, "b" })
    Name (CLSS, EisaId ("PNP0A08"))
    Name (UUID, ToUUID ("33DB4D5B-1FF7-401C-9657-7441C03DD766"))

    // ------------------------------------------------------------------
    // A few devices
    // ------------------------------------------------------------------

    Name (PICM, 0)
    Method (_PIC, 1) { PICM = Arg0 }
    Name (\_S5, Package () { 5, 5, 0, 0 })

    Scope (\_SB)
    {
        Device (PCI0)
        {
            Name (_HID, EisaId ("PNP0A08"))
            Name (_CID, EisaId ("PNP0A03"))
            Name (_BBN, 0)
            Name (REDY, 0)
            Method (_INI) { REDY = 0x1234 }

            // The caller's own buffer is what is changed.
            Method (_OSC, 4)
            {
                CreateDWordField (Arg3, 0, CDW1)
                CreateDWordField (Arg3, 4, CDW2)
                CreateDWordField (Arg3, 8, CDW3)
                If (Arg0 == ToUUID ("33DB4D5B-1FF7-401C-9657-7441C03DD766"))
                {
                    CDW3 &= 0x1D
                    If (Arg1 != 1) { CDW1 |= 8 }
                    Return (Arg3)
                }
                CDW1 |= 4
                Return (Arg3)
            }
            Method (ASKO, 3)
            {
                Local0 = Buffer (12) { }
                CreateDWordField (Local0, 4, SUPP)
                CreateDWordField (Local0, 8, CTRL)
                SUPP = Arg1
                CTRL = Arg2
                If (Arg0) { Local1 = ToUUID ("33DB4D5B-1FF7-401C-9657-7441C03DD766") }
                Else { Local1 = ToUUID ("33DB4D5B-1FF7-401C-9657-7441C03DD767") }
                Return (TWOV (_OSC (Local1, 1, 3, Local0), Local0))
            }

            Method (_PRT)
            {
                If (PICM)
                {
                    Return (Package ()
                    {
                        Package () { 0x001FFFFF, 0, 0, 16 },
                        Package () { 0x001FFFFF, 1, 0, 17 }
                    })
                }
                Return (Package () { Package () { 0x001FFFFF, 0, ^LPCB.LNKA, 0 } })
            }

            Device (LPCB)
            {
                Name (_ADR, 0x001F0000)
                OperationRegion (PIRQ, PCI_Config, 0x60, 4)
                Field (PIRQ, ByteAcc, NoLock, Preserve) { PRQA, 8 }

                // A switch between the pins of the bus and the old interrupts:
                // which one it is stands in a register of the chipset.
                Device (LNKA)
                {
                    Name (_HID, EisaId ("PNP0C0F"))
                    Name (_PRS, ResourceTemplate () { Interrupt (, Level, ActiveHigh, Shared) { 5, 10, 11 } })
                    Method (_STA)
                    {
                        If (PRQA & 0x80) { Return (0x09) }
                        Return (0x0B)
                    }
                    Method (_CRS, 0, Serialized)
                    {
                        Name (BUFF, ResourceTemplate () { Interrupt (, Level, ActiveHigh, Shared, , , LINE) { 0 } })
                        CreateDWordField (BUFF, LINE._INT, NUMB)
                        NUMB = PRQA & 0x0F
                        Return (BUFF)
                    }
                    Method (_SRS, 1)
                    {
                        CreateDWordField (Arg0, 5, NUMB)
                        PRQA = NUMB
                    }
                    Method (_DIS) { PRQA |= 0x80 }
                }
            }
        }
    }
}
