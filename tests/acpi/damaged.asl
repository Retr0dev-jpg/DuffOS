// A table that ends in the middle. `cargo xtask acpi-tables` cuts off what
// stands behind the name `CUT0` and puts the length and the checksum right
// again, so that nothing but reading the table shows that a part is missing.
// What stands in front of it is whole and has to be there afterwards.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TDAMAGED", 1)
{
    Name (\DAMA, 0x1234)
    Method (\DAMB, 1) { Return (Arg0 + DAMA) }

    Scope (\_SB)
    {
        Device (DAM0)
        {
            Name (_HID, "TEST0002")
            Name (DAMC, Package () { "whole", 1, 2 })
            Name (CUT0, "not there any more")
            Name (DAMD, 1)
        }
    }
    Name (\DAME, 1)
}
