//! Listing the host's output devices and choosing one.

use cpal::traits::{DeviceTrait, HostTrait};

use crate::error::Error;

/// How the control side chooses a device.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum DeviceSelection {
    /// The host's current default output device.
    #[default]
    Default,
    /// A display name from [`output_devices`] or [`input_devices`]. Names are not guaranteed
    /// unique; selection takes the first match.
    Name(String),
    /// A backend device identity from [`OutputDevice::id`]. Identity selection requires a
    /// backend that exposes one; a backend with no identity is selected by [`Name`](Self::Name)
    /// and the listing reports `id: None`.
    Id(String),
}

impl DeviceSelection {
    /// Select by display name.
    #[must_use]
    pub fn name(name: impl Into<String>) -> Self {
        Self::Name(name.into())
    }

    /// Select by backend identity.
    #[must_use]
    pub fn id(id: impl Into<String>) -> Self {
        Self::Id(id.into())
    }
}

impl From<Option<String>> for DeviceSelection {
    fn from(device: Option<String>) -> Self {
        device.map_or(Self::Default, Self::Name)
    }
}

/// The kind of audio device the backend describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeviceKind {
    /// A speaker or built-in output.
    Speaker,
    /// A microphone or line input.
    Microphone,
    /// Headphones with no microphone.
    Headphones,
    /// A headset with both playback and a microphone.
    Headset,
    /// A phone-style earpiece.
    Earpiece,
    /// A telephone-style handset.
    Handset,
    /// A hearing aid.
    HearingAid,
    /// A docking station.
    Dock,
    /// A radio or television tuner.
    Tuner,
    /// A virtual or loopback device.
    Virtual,
    /// A kind this layer does not name, or one the backend did not report.
    #[default]
    Other,
}

/// The connection or interface a device uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InterfaceKind {
    /// Built into the host.
    BuiltIn,
    /// USB.
    Usb,
    /// Bluetooth.
    Bluetooth,
    /// PCI or PCIe.
    Pci,
    /// FireWire.
    FireWire,
    /// Thunderbolt.
    Thunderbolt,
    /// HDMI.
    Hdmi,
    /// Line-level analog.
    Line,
    /// S/PDIF.
    Spdif,
    /// Network audio.
    Network,
    /// A virtual or software loopback connection.
    Virtual,
    /// DisplayPort audio.
    DisplayPort,
    /// An aggregate device.
    Aggregate,
    /// A connection this layer does not name, or one the backend did not report.
    #[default]
    Other,
}

/// One audio device in the current host list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// The name the operating system shows for it. It is not guaranteed unique.
    pub name: String,
    /// The backend's stable device identity, when the backend exposes one. Select by this value
    /// with [`DeviceSelection::Id`] rather than assuming the name is unique.
    pub id: Option<String>,
    /// The manufacturer or vendor, when the backend reports it.
    pub manufacturer: Option<String>,
    /// The driver name, when the backend reports it.
    pub driver: Option<String>,
    /// The device kind, or [`DeviceKind::Other`] when the backend does not report one.
    pub kind: DeviceKind,
    /// The connection or interface kind, or [`InterfaceKind::Other`] when unreported.
    pub interface: InterfaceKind,
    /// The physical address or connection identifier, when the backend reports it.
    pub address: Option<String>,
    /// Whether the device can capture audio.
    pub supports_input: bool,
    /// Whether the device can play audio.
    pub supports_output: bool,
    /// Whether this is the host's current default device for the list it came from.
    pub is_default: bool,
}

/// The former name of [`DeviceInfo`], kept for callers that list output devices.
pub type OutputDevice = DeviceInfo;

/// Enumerate the host's output devices.
///
/// This queries the operating system and may take a moment; call it on a control thread, not
/// on the audio callback and not in a paint loop. Identity and description fields are optional
/// because not every backend reports them.
///
/// # Errors
///
/// [`Error::DeviceQuery`] when the host cannot list its devices.
pub fn output_devices() -> Result<Vec<DeviceInfo>, Error> {
    let host = cpal::default_host();
    let default_device = host.default_output_device();
    let devices = host
        .output_devices()
        .map_err(|error| Error::DeviceQuery(error.to_string()))?;
    Ok(list_devices(devices, default_device))
}

/// Enumerate the host's input devices.
///
/// The same query caveats as [`output_devices`] apply. Each entry's `is_default` marks the
/// host's current default input device, not its default output device.
///
/// # Errors
///
/// [`Error::DeviceQuery`] when the host cannot list its devices.
pub fn input_devices() -> Result<Vec<DeviceInfo>, Error> {
    let host = cpal::default_host();
    let default_device = host.default_input_device();
    let devices = host
        .input_devices()
        .map_err(|error| Error::DeviceQuery(error.to_string()))?;
    Ok(list_devices(devices, default_device))
}

fn list_devices(
    devices: impl Iterator<Item = cpal::Device>,
    default_device: Option<cpal::Device>,
) -> Vec<DeviceInfo> {
    let default_id = default_device
        .as_ref()
        .and_then(|device| device.id().ok())
        .map(|id| id.to_string());
    let default_name = default_device.as_ref().map(std::string::ToString::to_string);
    let mut list = Vec::new();
    for device in devices {
        let name = device.to_string();
        let id = device.id().ok().map(|id| id.to_string());
        let description = device.description().ok();
        let supports_input = description.as_ref().map_or_else(
            || device.supports_input(),
            |description| description.supports_input(),
        );
        let supports_output = description.as_ref().map_or_else(
            || device.supports_output(),
            |description| description.supports_output(),
        );
        let is_default = is_default_device(
            id.as_deref(),
            &name,
            default_id.as_deref(),
            default_name.as_deref(),
        );
        list.push(DeviceInfo {
            name,
            id,
            manufacturer: description
                .as_ref()
                .and_then(|description| description.manufacturer())
                .map(str::to_owned),
            driver: description
                .as_ref()
                .and_then(|description| description.driver())
                .map(str::to_owned),
            kind: description.as_ref().map_or(DeviceKind::Other, |description| {
                map_device_kind(description.device_type())
            }),
            interface: description.as_ref().map_or(InterfaceKind::Other, |description| {
                map_interface(description.interface_type())
            }),
            address: description
                .as_ref()
                .and_then(|description| description.address())
                .map(str::to_owned),
            supports_input,
            supports_output,
            is_default,
        });
    }
    list
}

fn is_default_device(
    id: Option<&str>,
    name: &str,
    default_id: Option<&str>,
    default_name: Option<&str>,
) -> bool {
    match (id, default_id) {
        (Some(id), Some(default_id)) => id == default_id,
        _ => default_name == Some(name),
    }
}

fn map_device_kind(kind: cpal::DeviceType) -> DeviceKind {
    match kind {
        cpal::DeviceType::Speaker => DeviceKind::Speaker,
        cpal::DeviceType::Microphone => DeviceKind::Microphone,
        cpal::DeviceType::Headphones => DeviceKind::Headphones,
        cpal::DeviceType::Headset => DeviceKind::Headset,
        cpal::DeviceType::Earpiece => DeviceKind::Earpiece,
        cpal::DeviceType::Handset => DeviceKind::Handset,
        cpal::DeviceType::HearingAid => DeviceKind::HearingAid,
        cpal::DeviceType::Dock => DeviceKind::Dock,
        cpal::DeviceType::Tuner => DeviceKind::Tuner,
        cpal::DeviceType::Virtual => DeviceKind::Virtual,
        _ => DeviceKind::Other,
    }
}

fn map_interface(interface: cpal::InterfaceType) -> InterfaceKind {
    match interface {
        cpal::InterfaceType::BuiltIn => InterfaceKind::BuiltIn,
        cpal::InterfaceType::Usb => InterfaceKind::Usb,
        cpal::InterfaceType::Bluetooth => InterfaceKind::Bluetooth,
        cpal::InterfaceType::Pci => InterfaceKind::Pci,
        cpal::InterfaceType::FireWire => InterfaceKind::FireWire,
        cpal::InterfaceType::Thunderbolt => InterfaceKind::Thunderbolt,
        cpal::InterfaceType::Hdmi => InterfaceKind::Hdmi,
        cpal::InterfaceType::Line => InterfaceKind::Line,
        cpal::InterfaceType::Spdif => InterfaceKind::Spdif,
        cpal::InterfaceType::Network => InterfaceKind::Network,
        cpal::InterfaceType::Virtual => InterfaceKind::Virtual,
        cpal::InterfaceType::DisplayPort => InterfaceKind::DisplayPort,
        cpal::InterfaceType::Aggregate => InterfaceKind::Aggregate,
        _ => InterfaceKind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_wins_and_name_is_the_visible_fallback() {
        assert!(is_default_device(
            Some("id-a"),
            "speakers",
            Some("id-a"),
            Some("speakers")
        ));
        assert!(!is_default_device(
            Some("id-b"),
            "speakers",
            Some("id-a"),
            Some("speakers")
        ));
        assert!(is_default_device(None, "speakers", None, Some("speakers")));
        assert!(!is_default_device(None, "speakers", None, Some("headphones")));
        assert_eq!(DeviceSelection::default(), DeviceSelection::Default);
        assert_eq!(
            DeviceSelection::name("speakers"),
            DeviceSelection::Name("speakers".into())
        );
        assert_eq!(DeviceSelection::id("usb-1"), DeviceSelection::Id("usb-1".into()));
        assert_eq!(
            DeviceSelection::from(Some("speakers".into())),
            DeviceSelection::Name("speakers".into())
        );
        assert_eq!(DeviceSelection::from(None), DeviceSelection::Default);
    }

    #[test]
    fn cpal_kinds_map_to_typed_kinds_without_dropping_unknowns() {
        assert_eq!(map_device_kind(cpal::DeviceType::Speaker), DeviceKind::Speaker);
        assert_eq!(map_device_kind(cpal::DeviceType::Virtual), DeviceKind::Virtual);
        assert_eq!(map_device_kind(cpal::DeviceType::Unknown), DeviceKind::Other);
        assert_eq!(map_interface(cpal::InterfaceType::Usb), InterfaceKind::Usb);
        assert_eq!(
            map_interface(cpal::InterfaceType::DisplayPort),
            InterfaceKind::DisplayPort
        );
        assert_eq!(map_interface(cpal::InterfaceType::Unknown), InterfaceKind::Other);
    }
}
