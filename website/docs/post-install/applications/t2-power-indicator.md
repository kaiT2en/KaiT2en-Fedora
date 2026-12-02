# T2 Power Indicator

GNOME Shell extension that shows the total system power in the top bar. It
reads the SMC key `PSTR` every 2 seconds and adds almost no load of its own,
so idle measurements stay accurate and come straight from the hardware. Next
to a USB-C power meter it shows the same values.

It is installed and enabled together with
[KaiT2en Vornehm](../kait2en-vornehm.md) and removed with
`install-vornehm.sh --remove`.
