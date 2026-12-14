//! Listing the host's output devices.

use cpal::traits::HostTrait;

use crate::error::Error;

/// One output device in the current host list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputDevice {
    /// The name the operating system shows for it. Device names are not guaranteed unique;
    /// selection by name takes the first match until stable device ids are exposed.
    pub name: String,
    /// Whether this is the host's current default output device.
    pub is_default: bool,
}

/// Enumerate the host's output devices.
///
/// This queries the operating system and may take a moment; call it on a control thread, not
/// on the audio callback and not in a paint loop.
///
/// # Errors
///
/// [`Error::DeviceQuery`] when the host cannot list its devices.
pub fn output_devices() -> Result<Vec<OutputDevice>, Error> {
    let host = cpal::default_host();
    let default_name = host.default_output_device().map(|device| device.to_string());
    let devices = host
        .output_devices()
        .map_err(|error| Error::DeviceQuery(error.to_string()))?;
    let mut list = Vec::new();
    for device in devices {
        let name = device.to_string();
        let is_default = default_name.as_deref() == Some(name.as_str());
        list.push(OutputDevice { name, is_default });
    }
    Ok(list)
}
