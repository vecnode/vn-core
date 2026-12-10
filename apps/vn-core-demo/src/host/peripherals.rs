//! The connected peripherals.
//!
//! The platform's own device lister does the enumeration — `pnputil` on Windows, `lsusb`
//! on Linux — and [`vn_sys::devices`] turns its text into typed rows. Reading PnP directly
//! would mean the SetupAPI through FFI, which this workspace forbids; there is no script, no
//! container and no driver.

use vn_sys::devices::{self, Device};

/// The devices connected to this machine.
///
/// # Errors
///
/// The platform's lister is not installed or does not answer.
pub fn check() -> anyhow::Result<Vec<Device>> {
    devices::inventory().map_err(|error| anyhow::anyhow!("{error}"))
}
