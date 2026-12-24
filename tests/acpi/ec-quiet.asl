// An embedded controller that raises its event and has nothing to say, as a real one does
// whenever it has taken a byte. Its event is the one that QEMU raises when a processor is
// put in, so it comes by way of the register and the interrupt. The status is played by
// `-device isa-debugcon,iobase=0x66,readback=...` as in ec.asl.
//
// The lid of this laptop is closed from the start, and does not say that it could wake the
// computer. Event 0x18 says that it has moved.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TECQUIET", 1)
{
    External (\_SB.PCI0, DeviceObj)

    Scope (\_SB.PCI0)
    {
        Device (EC3)
        {
            Name (_HID, EisaId ("PNP0C09"))
            Name (_GPE, 0x02)
            Name (_CRS, ResourceTemplate ()
            {
                IO (Decode16, 0x00E0, 0x00E0, 0, 1)
                IO (Decode16, 0x0066, 0x0066, 0, 1)
            })
        }
        Device (LID1)
        {
            Name (_HID, EisaId ("PNP0C0D"))
            Name (_LID, 0)
        }
    }

    Scope (\_GPE)
    {
        Method (_L18) { Notify (\_SB.PCI0.LID1, 0x80) }
    }
}
