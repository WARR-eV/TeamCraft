# 3D mouse (6-axis controller) in the 3D viewer

Question (#380): how can the 3D viewer be moved with a 3D mouse, in the browser
and in the desktop app, without a vendor SDK?

**Status: built from public sources, not yet tried with a real device.**

## Sources

Read on 2026-12-30. Only facts were taken (ids, layout, directions, button
positions), no code.

| Fact | Source |
|---|---|
| Device ids, report numbers and byte positions, full deflection (350), button positions | [PySpaceMouse `devices.toml`](https://github.com/JakubAndrysek/PySpaceMouse/blob/master/pyspacemouse/devices.toml) (MIT) |
| Directions of a raw report: x right, y toward the user, z down, rotations right-handed | [PySpaceMouse, *axis conventions*](https://github.com/JakubAndrysek/PySpaceMouse/blob/master/docs/mouseApi/index.md) (MIT), which refers to the [HID Usage Tables](https://usb.org/document-library/hid-usage-tables-17), axis usages |
| Linux: a `hidraw` read begins with the report number on devices that number their reports | [Linux documentation, `hidraw`](https://docs.kernel.org/hid/hidraw.html) |
| Linux: `report_descriptor` and the `HID_ID=bus:vendor:product` line in `/sys/class/hidraw/*/device` | [Linux `drivers/hid/hid-core.c`](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-core.c) (read for these two interface names) |
| WebHID: permission by a click, `inputreport` events | [WebHID specification](https://wicg.github.io/webhid/) |

## Reports

All values are signed 16 bit, little endian, after the report number.

| Report | Contents |
|---|---|
| 1 | translation x, y, z; newer devices: the rotations follow in the same report (12 bytes) |
| 2 | rotation about x, y, z |
| 3 | one bit per button |

Devices are recognised by their ids only (table `DEVICES` in
`shared/js/space-mouse.js`): SpaceNavigator, SpaceExplorer, SpacePilot (Pro),
SpaceMouse Compact, Wireless, Pro (Wireless), Enterprise, the USB model without
buttons and the Universal Receiver. Other controllers are ignored.

## Assumptions to check with a device

* The **directions** of the rotations: the source says they are right-handed
  about the axes of the report; which physical twist gives which sign was not
  observed. The one table `VIEW_AXES` holds the signs, and every axis can be
  inverted in the settings.
* **Button 5 of the Pro models** is named *rear* there, while the same position
  is *right* for the Enterprise and *R* for the SpaceExplorer. It is taken as
  the right view.
* The **Universal Receiver** is listed with the Pro buttons; a two-button mouse
  behind it gives *iso* on the left and *fit* on the right button.
* Our own choices: on two-button devices the left button fits and the right one
  goes through iso, front, top and right; the Pro models have no *iso* button in
  the source, so *Menu* shows it.
* A dead zone of 8 % of full deflection around the rest position.

## How it is connected

* **Browser and Windows app:** WebHID, filtered to the listed ids and the
  multi-axis controller usage (page 1, usage 8). The server's
  `Permissions-Policy` does not restrict `hid` (default: own origin), and
  WebHID needs nothing from the Content Security Policy.
* **Linux app:** WebKitGTK has no WebHID. The app reads `/dev/hidraw*` of a
  listed device whose descriptor declares a multi-axis controller
  (`desktop/src/spacemouse.rs`). The user needs the right to read the node.
* **macOS app: missing.** WKWebView has no WebHID. A reader would need IOKit
  bindings (a new crate) or the vendor driver's client library loaded at run
  time; both need a Mac and a device to write and check.
* **Browser on macOS:** an installed vendor driver may hold the device, so that
  opening it fails. Not observed.

## Manual test list

Nothing below has been tried. For each system and browser that is at hand –
Chrome and Edge on Windows, Linux and macOS; the desktop app on Windows and
Linux:

1. Without a device: the viewer looks and behaves as before (the browser shows
   the button *Connect 3D mouse*).
2. Connect: allow the device (browser, Windows app), or have the udev rule
   (Linux app). Unplug and plug in again.
3. Push the cap right, lift it, pull it toward you: the model follows (right,
   up, nearer).
4. Tilt forward, twist, tilt sideways: the model turns the same way.
5. Invert one axis and change the speed; choose *model point in the middle* (a
   small ball marks it) and *stop zooming in at the model*.
6. Buttons: fit and the standard views as above.
7. A second model type (assembly, point cloud), and a wireless device over its
   receiver.

Note for each: device name, its ids, what moved the wrong way.
