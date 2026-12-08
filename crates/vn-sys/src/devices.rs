//! The devices a machine has connected, read from the platform's own lister.
//!
//! Reading PnP directly would mean the SetupAPI through FFI, and reading USB directly would
//! mean libusb — neither is allowed in a suite with `unsafe_code = "forbid"` and no C
//! binding. So the door is the tool the operating system already ships: `pnputil
//! /enum-devices /connected` on Windows and `lsusb` on Linux. This module runs it and turns
//! its text into typed rows.
//!
//! The parsers are separate from the run, and total: a line the tool did not mean to print
//! is skipped, never a panic, because the text is a versioned tool's output rather than a
//! format. A class GUID is matched rather than a class name, because the name is localised
//! and the GUID is not.

use std::fmt;

/// The kinds this inventory reports, in the order a person reads them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A display.
    Monitor,
    /// A pointing device.
    Mouse,
    /// A typing device.
    Keyboard,
    /// A camera or scanner.
    Camera,
    /// An audio endpoint.
    Audio,
    /// A printer or scanner queue.
    Printer,
    /// A Bluetooth radio.
    Bluetooth,
    /// A disk.
    Storage,
    /// A USB device the platform tool described but did not classify.
    Usb,
}

impl Kind {
    /// The word a page prints.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Monitor => "Monitor",
            Self::Mouse => "Rato",
            Self::Keyboard => "Teclado",
            Self::Camera => "Câmara",
            Self::Audio => "Áudio",
            Self::Printer => "Impressora",
            Self::Bluetooth => "Bluetooth",
            Self::Storage => "Armazenamento",
            Self::Usb => "USB",
        }
    }
}

/// One connected device.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Device {
    /// What it is.
    pub kind: Kind,
    /// The name the driver gives it.
    pub name: String,
}

/// Why an inventory could not be taken.
#[derive(Debug)]
pub enum DeviceError {
    /// The platform's lister could not be run.
    Tool {
        /// The program that was asked.
        tool: &'static str,
        /// The runner's sentence.
        message: String,
    },
    /// This operating system has no lister this crate knows.
    Unsupported,
}

impl fmt::Display for DeviceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tool { tool, message } => write!(formatter, "{tool}: {message}"),
            Self::Unsupported => formatter.write_str("this operating system has no device lister here"),
        }
    }
}

impl std::error::Error for DeviceError {}

/// List the connected devices.
///
/// # Errors
///
/// The platform's lister is not installed or could not be run, or the operating system has
/// none this crate knows.
#[cfg(target_os = "windows")]
pub fn inventory() -> Result<Vec<Device>, DeviceError> {
    let text =
        vn_platform::runner::capture("pnputil", &["/enum-devices".to_owned(), "/connected".to_owned()])
            .map_err(|error| DeviceError::Tool {
                tool: "pnputil",
                message: error.to_string(),
            })?;
    Ok(parse_pnputil(&text))
}

/// List the connected devices.
///
/// Linux enumerates its USB bus with `lsusb`, which is the one listing that is always there
/// when a person has a USB device to ask about.
///
/// # Errors
///
/// `lsusb` is not installed, or this operating system has no lister.
#[cfg(target_os = "linux")]
pub fn inventory() -> Result<Vec<Device>, DeviceError> {
    let text = vn_platform::runner::capture("lsusb", &[]).map_err(|error| DeviceError::Tool {
        tool: "lsusb",
        message: error.to_string(),
    })?;
    Ok(parse_lsusb(&text))
}

/// List the connected devices.
///
/// # Errors
///
/// This operating system has no lister in this crate.
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub fn inventory() -> Result<Vec<Device>, DeviceError> {
    Err(DeviceError::Unsupported)
}

/// Parse `pnputil /enum-devices /connected`.
///
/// A record is a run of `Key: value` lines separated by a blank line. The class is read
/// from the class GUID rather than from its name, because the name is localised and the
/// GUID is not.
#[must_use]
pub fn parse_pnputil(text: &str) -> Vec<Device> {
    let mut devices = Vec::new();
    let mut description: Option<&str> = None;
    let mut kind: Option<Kind> = None;
    for line in text.lines().chain(std::iter::once("")) {
        let line = line.trim();
        if line.is_empty() {
            if let (Some(name), Some(kind)) = (description.take(), kind.take()) {
                let name = name.trim();
                if !name.is_empty() {
                    devices.push(Device {
                        kind,
                        name: name.to_owned(),
                    });
                }
            }
            description = None;
            kind = None;
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Device Description" => description = Some(value),
            "Class GUID" => kind = kind_for_guid(value),
            _ => {}
        }
    }
    deduped(devices)
}

/// Parse `lsusb`.
///
/// `Bus 001 Device 002: ID 046d:c52b Logitech, Inc. Unifying Receiver` keeps the words
/// after the identifier; a line without one says nothing a person can read.
#[must_use]
pub fn parse_lsusb(text: &str) -> Vec<Device> {
    let mut devices = Vec::new();
    for line in text.lines() {
        let Some((_, after)) = line.split_once("ID ") else {
            continue;
        };
        let Some((_, description)) = after.trim().split_once(' ') else {
            continue;
        };
        let description = description.trim();
        if description.is_empty() {
            continue;
        }
        devices.push(Device {
            kind: Kind::Usb,
            name: description.to_owned(),
        });
    }
    deduped(devices)
}

/// Group devices by kind, in reading order, each list sorted.
#[must_use]
pub fn grouped(devices: &[Device]) -> Vec<(Kind, Vec<String>)> {
    let mut kinds: Vec<Kind> = devices.iter().map(|device| device.kind).collect();
    kinds.sort();
    kinds.dedup();
    kinds
        .into_iter()
        .map(|kind| {
            let mut names: Vec<String> = devices
                .iter()
                .filter(|device| device.kind == kind)
                .map(|device| device.name.clone())
                .collect();
            names.sort();
            (kind, names)
        })
        .collect()
}

/// The class a GUID names, or nothing when it is a class this inventory does not draw.
fn kind_for_guid(guid: &str) -> Option<Kind> {
    let guid = guid
        .trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .to_ascii_lowercase();
    match guid.as_str() {
        "4d36e96e-e325-11ce-bfc1-08002be10318" => Some(Kind::Monitor),
        "4d36e96f-e325-11ce-bfc1-08002be10318" => Some(Kind::Mouse),
        "4d36e96b-e325-11ce-bfc1-08002be10318" => Some(Kind::Keyboard),
        "6bdd1fc6-810f-11d0-bec7-08002be2092f" | "ca3e7ab9-b4c3-4ae6-8251-579ef933890f" => Some(Kind::Camera),
        "c166523c-fe0c-4a94-a586-f1a80cfbbf3e" => Some(Kind::Audio),
        "4d36e979-e325-11ce-bfc1-08002be10318" => Some(Kind::Printer),
        "e0cbf06c-cd8b-4647-bb8a-263b43f0f974" => Some(Kind::Bluetooth),
        "4d36e967-e325-11ce-bfc1-08002be10318" => Some(Kind::Storage),
        _ => None,
    }
}

/// Sort and drop repeats, so two records for one device read as one.
fn deduped(mut devices: Vec<Device>) -> Vec<Device> {
    devices.sort();
    devices.dedup();
    devices
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNPUTIL: &str = "\
Microsoft PnP Utility

Instance ID:                SWD\\MMDEVAPI\\{0.0.0.00000000}.{20611ee9}
Device Description:         Digital Audio (S/PDIF) (High Definition Audio Device)
Class Name:                 AudioEndpoint
Class GUID:                 {c166523c-fe0c-4a94-a586-f1a80cfbbf3e}
Status:                     Started

Instance ID:                HID\\VID_046D&PID_C52B\\6&2a0e
Device Description:         USB Optical Mouse
Class Name:                 Mouse
Class GUID:                 {4d36e96f-e325-11ce-bfc1-08002be10318}
Status:                     Started

Instance ID:                USB\\VID_046D&PID_C52B\\6&2a0e
Device Description:         USB Optical Mouse
Class Name:                 Mouse
Class GUID:                 {4d36e96f-e325-11ce-bfc1-08002be10318}
Status:                     Started

Instance ID:                DISPLAY\\DELA1CE\\5&1f0
Device Description:         DELL U2720Q
Class Name:                 Monitor
Class GUID:                 {4d36e96e-e325-11ce-bfc1-08002be10318}
Status:                     Started

Instance ID:                ACPI\\PNP0C02\\1
Device Description:         Motherboard resources
Class Name:                 System
Class GUID:                 {4d36e97d-e325-11ce-bfc1-08002be10318}
Status:                     Started
";

    #[test]
    fn pnputil_records_become_typed_devices() {
        let devices = parse_pnputil(PNPUTIL);
        assert_eq!(devices.len(), 3);
        assert!(devices.contains(&Device {
            kind: Kind::Monitor,
            name: "DELL U2720Q".to_owned()
        }));
        assert!(devices.contains(&Device {
            kind: Kind::Audio,
            name: "Digital Audio (S/PDIF) (High Definition Audio Device)".to_owned()
        }));
        assert_eq!(
            devices.iter().filter(|device| device.kind == Kind::Mouse).count(),
            1
        );
    }

    #[test]
    fn a_class_the_page_does_not_draw_is_left_out() {
        assert!(
            parse_pnputil(PNPUTIL)
                .iter()
                .all(|device| device.name != "Motherboard resources")
        );
    }

    #[test]
    fn lsusb_lines_keep_the_words_after_the_identifier() {
        let text = "\
Bus 001 Device 001: ID 1d6b:0002 Linux Foundation 2.0 root hub
Bus 001 Device 002: ID 046d:c52b Logitech, Inc. Unifying Receiver
Bus 001 Device 003: ID 0bda:5634 Realtek Semiconductor Corp. Integrated Camera
";
        let devices = parse_lsusb(text);
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0].kind, Kind::Usb);
        assert!(
            devices
                .iter()
                .any(|device| device.name.contains("Integrated Camera"))
        );
    }

    #[test]
    fn grouping_is_ordered_and_sorted() {
        let devices = vec![
            Device {
                kind: Kind::Mouse,
                name: "B mouse".to_owned(),
            },
            Device {
                kind: Kind::Monitor,
                name: "M".to_owned(),
            },
            Device {
                kind: Kind::Mouse,
                name: "A mouse".to_owned(),
            },
        ];
        let groups = grouped(&devices);
        assert_eq!(groups[0].0, Kind::Monitor);
        assert_eq!(groups[1].0, Kind::Mouse);
        assert_eq!(groups[1].1, vec!["A mouse".to_owned(), "B mouse".to_owned()]);
    }
}
