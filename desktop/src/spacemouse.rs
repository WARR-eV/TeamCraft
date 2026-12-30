//! A 3D mouse (6-axis controller) on Linux (#380): WebKitGTK has no WebHID, so
//! the app reads the device's hidraw node itself and passes the input reports
//! to the 3D viewer (event `space-mouse`; ui/js/space-mouse.js), which decodes
//! them like those of WebHID. On Windows the interface uses WebHID; on macOS
//! there is no reader yet. Sources: docs/src/research/3d-mouse.md. Not yet
//! tried with a real device.

use serde::Serialize;
use tauri::AppHandle;

/// The ids of a device, as ui/js/space-mouse.js and space-mouse.js name them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct Device {
    pub vendor_id: u16,
    pub product_id: u16,
}

/// The answer of [`space_mouse_start`].
#[derive(Debug, Serialize)]
pub struct Status {
    /// `connected`, `none`, `denied` (no right to read the device) or
    /// `unsupported` (this system).
    pub state: &'static str,
    pub device: Option<Device>,
    pub message: Option<String>,
}

/// The ids of 3D mice with a documented report layout (`DEVICES` in
/// shared/js/space-mouse.js).
#[cfg(any(target_os = "linux", test))]
const DEVICES: &[(u16, u16)] = &[
    (0x046d, 0xc625),
    (0x046d, 0xc626),
    (0x046d, 0xc627),
    (0x046d, 0xc629),
    (0x046d, 0xc62b),
    (0x256f, 0xc62e),
    (0x256f, 0xc632),
    (0x256f, 0xc633),
    (0x256f, 0xc635),
    (0x256f, 0xc638),
    (0x256f, 0xc63a),
    (0x256f, 0xc641),
    (0x256f, 0xc652),
];

/// The supported device a hidraw node belongs to, from the kernel's `uevent`
/// line `HID_ID=bus:vendor:product` (hexadecimal).
#[cfg(any(target_os = "linux", test))]
fn supported(uevent: &str) -> Option<Device> {
    let id = uevent.lines().find_map(|l| l.strip_prefix("HID_ID="))?;
    let mut parts = id
        .split(':')
        .map(|p| u32::from_str_radix(p.trim(), 16).ok());
    let _bus = parts.next()??;
    let vendor_id = u16::try_from(parts.next()??).ok()?;
    let product_id = u16::try_from(parts.next()??).ok()?;
    DEVICES
        .contains(&(vendor_id, product_id))
        .then_some(Device {
            vendor_id,
            product_id,
        })
}

/// Whether a HID report descriptor declares a multi-axis controller: Usage
/// Page Generic Desktop, Usage 8, Collection Application.
#[cfg(any(target_os = "linux", test))]
fn is_multi_axis(descriptor: &[u8]) -> bool {
    const MULTI_AXIS: [u8; 6] = [0x05, 0x01, 0x09, 0x08, 0xa1, 0x01];
    descriptor
        .windows(MULTI_AXIS.len())
        .any(|w| w == MULTI_AXIS)
}

/// Starts reading the first supported 3D mouse, or says why there is none.
/// Calling it again while one is read only names that device.
#[tauri::command]
pub async fn space_mouse_start(app: AppHandle) -> Status {
    #[cfg(target_os = "linux")]
    {
        linux::start(app)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        Status {
            state: "unsupported",
            device: None,
            message: None,
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        fs::{self, File},
        io::{ErrorKind, Read},
        path::Path,
        sync::{Mutex, PoisonError},
    };

    use serde::Serialize;
    use tauri::{AppHandle, Emitter};

    use super::{is_multi_axis, supported, Device, Status};

    /// The device a thread reads at the moment.
    static OPEN: Mutex<Option<Device>> = Mutex::new(None);

    /// One input report: its number and the data behind it.
    #[derive(Clone, Serialize)]
    struct Report {
        device: Device,
        id: u8,
        data: Vec<u8>,
    }

    fn status(state: &'static str, device: Option<Device>, message: Option<String>) -> Status {
        Status {
            state,
            device,
            message,
        }
    }

    pub(super) fn start(app: AppHandle) -> Status {
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(device) = *open {
            return status("connected", Some(device), None);
        }
        let mut denied = None;
        let Ok(nodes) = fs::read_dir("/sys/class/hidraw") else {
            return status("none", None, None);
        };
        for node in nodes.flatten() {
            let sys = node.path().join("device");
            let Ok(uevent) = fs::read_to_string(sys.join("uevent")) else {
                continue;
            };
            let Some(device) = supported(&uevent) else {
                continue;
            };
            let Ok(descriptor) = fs::read(sys.join("report_descriptor")) else {
                continue;
            };
            if !is_multi_axis(&descriptor) {
                continue;
            }
            let path = Path::new("/dev").join(node.file_name());
            match File::open(&path) {
                Ok(file) => {
                    let app = app.clone();
                    let started = std::thread::Builder::new()
                        .name("space-mouse".into())
                        .spawn(move || read(app, device, file));
                    if started.is_ok() {
                        *open = Some(device);
                        return status("connected", Some(device), None);
                    }
                }
                Err(e) if e.kind() == ErrorKind::PermissionDenied => {
                    denied = Some(format!(
                        "A 3D mouse is connected, but your user may not read {}. A udev rule \
                         grants it (see the TeamCraft Desktop guide).",
                        path.display()
                    ));
                }
                Err(_) => {}
            }
        }
        match denied {
            Some(message) => status("denied", None, Some(message)),
            None => status("none", None, None),
        }
    }

    /// Passes the reports on until the device is gone.
    fn read(app: AppHandle, device: Device, mut file: File) {
        // the first byte of a hidraw read is the report number
        let mut buffer = [0u8; 64];
        loop {
            match file.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    let _ = app.emit(
                        "space-mouse",
                        Report {
                            device,
                            id: buffer[0],
                            data: buffer[1..n].to_vec(),
                        },
                    );
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        *OPEN.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let _ = app.emit("space-mouse-gone", device);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_devices_are_taken_from_the_uevent() {
        let uevent = "DRIVER=hid-generic\nHID_ID=0003:0000046D:0000C626\nHID_NAME=x\n";
        assert_eq!(
            supported(uevent),
            Some(Device {
                vendor_id: 0x046d,
                product_id: 0xc626
            })
        );
        assert_eq!(supported("HID_ID=0003:0000046D:0000C52B\n"), None);
        assert_eq!(supported("HID_ID=nonsense\n"), None);
        assert_eq!(supported(""), None);
    }

    #[test]
    fn the_interface_knows_the_same_devices() {
        let script = include_str!("../../shared/js/space-mouse.js");
        for (vendor, product) in DEVICES {
            let entry = format!("[0x{vendor:04x}, 0x{product:04x}, \"");
            assert!(script.contains(&entry), "{entry}");
        }
        assert_eq!(script.matches("    [0x").count(), DEVICES.len());
    }

    #[test]
    fn a_multi_axis_controller_is_recognised_by_its_descriptor() {
        // the start of a descriptor as the HID specification writes one
        assert!(is_multi_axis(&[
            0x05, 0x01, 0x09, 0x08, 0xa1, 0x01, 0xa1, 0x00
        ]));
        // a mouse (usage 2)
        assert!(!is_multi_axis(&[0x05, 0x01, 0x09, 0x02, 0xa1, 0x01]));
        assert!(!is_multi_axis(&[]));
    }

    #[test]
    fn the_answer_names_the_ids_as_the_interface_reads_them() {
        let status = Status {
            state: "connected",
            device: Some(Device {
                vendor_id: 1,
                product_id: 2,
            }),
            message: None,
        };
        let json = serde_json::to_value(&status).expect("serializable");
        assert_eq!(json["device"]["vendorId"], 1);
        assert_eq!(json["device"]["productId"], 2);
    }
}
