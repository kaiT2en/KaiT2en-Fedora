# T2 Power Indicator

GNOME Shell extension that shows the total system power in the top bar. It
reads the SMC key `PSTR` every 2 seconds and adds almost no load of its own,
so idle measurements stay accurate and come straight from the hardware. Next
to a USB-C power meter it shows the same values.

## Build and install

The KaiT2en installer builds and enables it together with KaiT2en Vornehm,
`install-vornehm.sh --remove` takes it out again. By hand, with Node.js and
npm for the TypeScript build:

```
make
sudo make install     # /usr/local/share/gnome-shell/extensions
make install-user     # ~/.local/share/gnome-shell/extensions
gnome-extensions enable t2-power-indicator@kait2en
```
