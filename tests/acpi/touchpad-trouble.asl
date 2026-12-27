// Touchpads that cannot be used, each for another reason, and one that works all the same.
//
// The first two controllers are not played: there is nothing where the one is said to be, and
// where the other is there is a device of another kind, whose registers read as all ones there.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TPTR", 1)
{
    External (\_SB.PCI0, DeviceObj)

    Scope (\_SB)
    {
        OperationRegion (LABB, SystemIO, 0xE0, 4)
        Field (LABB, ByteAcc, NoLock, Preserve)
        {
            LON0, 1,
            LON1, 1
        }

        // What all of the devices answer when they are asked where their descriptor is.
        Method (HIDD, 3, Serialized)
        {
            If (Arg0 == ToUUID ("3CDFF6F7-4267-4555-AD05-B30A3D8938DE"))
            {
                If (Arg2 == 0) { Return (Buffer () { 0x03 }) }
                If (Arg2 == 1) { Return (0x20) }
            }
            Return (Buffer () { 0x00 })
        }

        Scope (PCI0)
        {
            Device (I2C9)
            {
                Name (_ADR, 0x00190002)
            }
            Device (I2C8)
            {
                Name (_ADR, 0x00150000)
            }
        }

        // One that is another kind of controller.
        Device (I2C1)
        {
            Name (_HID, "TEST0060")
            Name (_CRS, ResourceTemplate () { Memory32Fixed (ReadWrite, 0xFD6C1000, 0x00001000) })
            Name (PLAY, Package () { 64, 64, 0, 1 })
            Method (_PS0) { LON0 = 1 }
        }

        // One whose bus somebody holds.
        Device (I2C2)
        {
            Name (_HID, "TEST0060")
            Name (_CRS, ResourceTemplate () { Memory32Fixed (ReadWrite, 0xFD6C2000, 0x00001000) })
            Name (PLAY, Package () { 64, 64, 0, 2, Package () { 0x2C, 0, 0 } })
            Method (_PS0) { LON0 = 1 }
        }

        // One that works, with devices that do not, and one that stays a mouse. It has short queues
        // and no interrupt.
        Device (I2C3)
        {
            Name (_HID, "TEST0060")
            Name (_CRS, ResourceTemplate () { Memory32Fixed (ReadWrite, 0xFD6C3000, 0x00001000) })
            Name (PLAY, Package ()
            {
                16, 16, 0, 0,
                Package () { 0x2C, 0, 1 },
                Package () { 0x2D, 0, 2 },
                Package () { 0x2E, 0, 4 },
                Package () { 0x2F, 0, 3 }
            })
            Method (_PS0)
            {
                LON0 = 1
                LON1 = 1
            }
        }

        Device (TPD0)
        {
            Name (_HID, "TEST0080")
            Name (_CID, "PNP0C50")
            Name (_CRS, ResourceTemplate () { I2cSerialBusV2 (0x2C, ControllerInitiated, 400000, AddressingMode7Bit, "\\_SB.PCI0.I2C9") })
            Method (_DSM, 4) { Return (HIDD (Arg0, Arg1, Arg2)) }
        }
        Device (TPD1)
        {
            Name (_HID, "TEST0081")
            Name (_CID, "PNP0C50")
            Name (_CRS, ResourceTemplate () { I2cSerialBusV2 (0x2C, ControllerInitiated, 400000, AddressingMode7Bit, "\\_SB.PCI0.I2C8") })
            Method (_DSM, 4) { Return (HIDD (Arg0, Arg1, Arg2)) }
        }
        Device (TPD2)
        {
            Name (_HID, "TEST0082")
            Name (_CID, "PNP0C50")
            Name (_CRS, ResourceTemplate () { I2cSerialBusV2 (0x2C, ControllerInitiated, 400000, AddressingMode7Bit, "\\_SB.I2C1") })
            Method (_DSM, 4) { Return (HIDD (Arg0, Arg1, Arg2)) }
        }
        Device (TPD3)
        {
            Name (_HID, "TEST0083")
            Name (_CID, "PNP0C50")
            Name (_CRS, ResourceTemplate () { I2cSerialBusV2 (0x2C, ControllerInitiated, 400000, AddressingMode7Bit, "\\_SB.I2C2") })
            Method (_DSM, 4) { Return (HIDD (Arg0, Arg1, Arg2)) }
        }
        // This one is not there, and the method that is to switch it on fails.
        Device (TPD4)
        {
            Method (_PS0)
            {
                Local0 = 0
                LON1 = 1 / Local0
            }
            Name (_HID, "TEST0084")
            Name (_CID, "PNP0C50")
            Name (_CRS, ResourceTemplate () { I2cSerialBusV2 (0x2C, ControllerInitiated, 400000, AddressingMode7Bit, "\\_SB.I2C3") })
            Method (_DSM, 4) { Return (HIDD (Arg0, Arg1, Arg2)) }
        }
        Device (TPD5)
        {
            Name (_HID, "TEST0085")
            Name (_CID, "PNP0C50")
            Name (_CRS, ResourceTemplate () { I2cSerialBusV2 (0x2D, ControllerInitiated, 400000, AddressingMode7Bit, "\\_SB.I2C3") })
            Method (_DSM, 4) { Return (HIDD (Arg0, Arg1, Arg2)) }
        }
        // This one becomes a mouse.
        Device (TPD6)
        {
            Name (_HID, "TEST0086")
            Name (_CID, "PNP0C50")
            Name (_CRS, ResourceTemplate () { I2cSerialBusV2 (0x2E, ControllerInitiated, 100000, AddressingMode7Bit, "\\_SB.I2C3") })
            Method (_DSM, 4) { Return (HIDD (Arg0, Arg1, Arg2)) }
        }
        // And this one answers nonsense for ever.
        Device (TPD7)
        {
            Name (_HID, "TEST0087")
            Name (_CID, "ACPI0C50")
            Name (_CRS, ResourceTemplate () { I2cSerialBusV2 (0x2F, ControllerInitiated, 400000, AddressingMode7Bit, "\\_SB.I2C3") })
            Method (_DSM, 4) { Return (HIDD (Arg0, Arg1, Arg2)) }
        }
        // More than anybody uses: the ninth.
        Device (TPD8)
        {
            Name (_HID, "TEST0088")
            Name (_CID, "PNP0C50")
        }
    }
}
