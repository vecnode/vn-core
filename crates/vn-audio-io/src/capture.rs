//! A capture-only stream with a bounded recording surface.
//!
//! The input callback converts the device's interleaved samples to `f64` and pushes whole
//! frames into a preallocated SPSC ring. The control side drains that ring with [`CaptureHandle`],
//! which is the recording surface for a loopback measurement or a file adapter. The callback
//! never allocates, locks, logs or waits; a full ring drops the newest frame and counts it.

use std::fmt;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, Device, Stream};
use rtrb::{Consumer, RingBuffer};

use crate::device::DeviceSelection;
use crate::duplex::{open_input_stream, select_input_config};
use crate::error::{Error, StreamFailure};
use crate::status::OutputStatus;

/// The device, rate, channel count and ring size for one capture stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureRequest {
    /// How to choose an input device.
    pub device: DeviceSelection,
    /// The capture sample rate.
    pub sample_rate: u32,
    /// The number of interleaved input channels.
    pub channels: usize,
    /// A fixed callback buffer size, or `None` for the host's default.
    pub buffer_frames: Option<u32>,
    /// Frames per channel the recording ring holds. `None` holds one second.
    pub ring_frames: Option<u32>,
}

/// The negotiated capture format and recording capacity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureInfo {
    /// The device that was opened.
    pub device: String,
    /// The requested sample rate.
    pub sample_rate: u32,
    /// The number of interleaved input channels.
    pub channels: usize,
    /// The cpal sample format the device accepted for capture.
    pub sample_format: String,
    /// The backend's current estimate of frames per capture callback, when it can report one.
    pub buffer_frames: Option<u32>,
    /// The recording ring capacity in frames per channel.
    pub ring_frames: usize,
}

/// A control-side handle to a running capture stream and its recording ring.
///
/// [`read`](Self::read) drains interleaved samples from the ring; the control side owns that
/// read. The audio callback only writes into the ring and updates the atomics on
/// [`OutputStatus`]. The input counters and timing observations are the capture's observation
/// window; the output fields of the shared status stay zero.
#[derive(Clone)]
pub struct CaptureHandle {
    consumer: Arc<Mutex<Consumer<f64>>>,
    status: Arc<OutputStatus>,
    info: CaptureInfo,
}

impl fmt::Debug for CaptureHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CaptureHandle")
            .field("info", &self.info)
            .field("status", &self.status)
            .finish()
    }
}

impl CaptureHandle {
    /// Drain up to `destination.len()` interleaved samples from the recording ring.
    ///
    /// Returns the number of samples written. A short result means the ring is empty; the
    /// control side decides whether to wait and try again. This is a control-side operation and
    /// takes the control-side ring lock, never the audio callback.
    #[must_use]
    pub fn read(&self, destination: &mut [f64]) -> usize {
        let Ok(mut consumer) = self.consumer.lock() else {
            return 0;
        };
        let mut count = 0_usize;
        for slot in destination.iter_mut() {
            match consumer.pop() {
                Ok(sample) => {
                    *slot = sample;
                    count += 1;
                }
                Err(_) => break,
            }
        }
        count
    }

    /// Samples currently waiting in the recording ring.
    #[must_use]
    pub fn pending(&self) -> usize {
        self.consumer.lock().map_or(0, |consumer| consumer.slots())
    }

    /// The live input counters and timing observations.
    #[must_use]
    pub fn status(&self) -> &OutputStatus {
        &self.status
    }

    /// The negotiated capture format and recording capacity.
    #[must_use]
    pub fn info(&self) -> &CaptureInfo {
        &self.info
    }

    /// The most recent classified stream error, if any.
    #[must_use]
    pub fn last_error(&self) -> Option<StreamFailure> {
        self.status.last_error()
    }

    /// A typed stream error that suggests a control-side stop and rebuild.
    #[must_use]
    pub fn recovery_needed(&self) -> Option<StreamFailure> {
        self.status.recovery_needed()
    }
}

/// A running capture-only stream. Dropping it stops the device callback.
///
/// The stream is created on a control thread and stays on that thread; the handle is what goes
/// anywhere else. `Capture` has no engine, so [`restart`](Self::restart) needs only the control
/// side. A full recording ring drops the newest frame and counts it.
pub struct Capture {
    _stream: Stream,
    handle: CaptureHandle,
    request: CaptureRequest,
}

impl fmt::Debug for Capture {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Capture")
            .field("info", self.handle.info())
            .field("status", self.handle.status())
            .finish()
    }
}

impl Capture {
    /// Open a capture stream and start recording into its ring.
    ///
    /// The device, sample rate, channel count and ring size are checked before any device
    /// opens. The ring defaults to one second of frames per channel. The callback records the
    /// input timing and overload counters on [`OutputStatus`].
    ///
    /// # Errors
    ///
    /// A missing input device, an unsupported input config, an unhandled sample format, a
    /// refused stream and invalid shape or ring values are typed [`Error`] variants.
    pub fn start(request: CaptureRequest) -> Result<Self, Error> {
        if request.sample_rate == 0 {
            return Err(Error::InvalidSampleRate(0));
        }
        if let Some(0) = request.buffer_frames {
            return Err(Error::InvalidBufferFrames(0));
        }
        if request.channels == 0 || u16::try_from(request.channels).is_err() {
            return Err(Error::InvalidInputChannelCount(request.channels));
        }
        let ring_frames = match request.ring_frames {
            Some(0) => {
                return Err(Error::InvalidInputRingFrames {
                    frames: 0,
                    minimum: 1,
                });
            }
            Some(frames) => usize::try_from(frames).unwrap_or(usize::MAX),
            None => usize::try_from(request.sample_rate).unwrap_or(usize::MAX),
        };
        let ring_samples = ring_frames
            .checked_mul(request.channels)
            .ok_or(Error::InputRingOverflow {
                frames: ring_frames,
                channels: request.channels,
            })?;

        let host = cpal::default_host();
        let device = select_input_device(&host, &request.device)?;
        let selected = select_input_config(&device, request.channels, request.sample_rate)?;
        let format = selected.sample_format();
        let mut config = selected.config();
        config.buffer_size = match request.buffer_frames {
            Some(frames) => BufferSize::Fixed(frames),
            None => BufferSize::Default,
        };

        let (producer, consumer) = RingBuffer::<f64>::new(ring_samples);
        let status = Arc::new(OutputStatus::default());
        let stream = open_input_stream(
            format,
            &device,
            config,
            producer,
            request.channels,
            Arc::clone(&status),
        )?;
        stream
            .play()
            .map_err(|error| Error::StartInputStream(error.to_string()))?;
        let info = CaptureInfo {
            device: device.to_string(),
            sample_rate: request.sample_rate,
            channels: request.channels,
            sample_format: format!("{format}"),
            buffer_frames: stream.buffer_size().ok(),
            ring_frames,
        };
        let handle = CaptureHandle {
            consumer: Arc::new(Mutex::new(consumer)),
            status,
            info: info.clone(),
        };
        Ok(Self {
            _stream: stream,
            handle,
            request,
        })
    }

    /// Stop this stream and open a replacement from the control side.
    ///
    /// The old stream is dropped before the replacement opens. A control side that sees
    /// [`CaptureHandle::recovery_needed`] uses this on its own thread.
    ///
    /// # Errors
    ///
    /// Returns the same typed errors as [`Capture::start`] if the replacement cannot open.
    pub fn restart(self) -> Result<Self, Error> {
        let request = self.request.clone();
        drop(self);
        Self::start(request)
    }

    /// A cloneable control handle for the running stream and its recording ring.
    #[must_use]
    pub fn handle(&self) -> CaptureHandle {
        self.handle.clone()
    }

    /// The negotiated capture format and recording capacity.
    #[must_use]
    pub fn info(&self) -> &CaptureInfo {
        self.handle.info()
    }
}

fn select_input_device(host: &cpal::Host, wanted: &DeviceSelection) -> Result<Device, Error> {
    match wanted {
        DeviceSelection::Default => host.default_input_device().ok_or(Error::NoInputDevice),
        DeviceSelection::Name(name) => {
            let devices = host
                .input_devices()
                .map_err(|error| Error::DeviceQuery(error.to_string()))?;
            for device in devices {
                if device.to_string() == name.as_str() {
                    return Ok(device);
                }
            }
            Err(Error::UnknownInputDevice(name.clone()))
        }
        DeviceSelection::Id(id) => {
            let devices = host
                .input_devices()
                .map_err(|error| Error::DeviceQuery(error.to_string()))?;
            for device in devices {
                if device
                    .id()
                    .ok()
                    .is_some_and(|candidate| candidate.to_string() == id.as_str())
                {
                    return Ok(device);
                }
            }
            Err(Error::UnknownInputDeviceId(id.clone()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> CaptureInfo {
        CaptureInfo {
            device: String::new(),
            sample_rate: 48_000,
            channels: 2,
            sample_format: String::new(),
            buffer_frames: None,
            ring_frames: 4,
        }
    }

    #[test]
    fn the_recording_surface_drains_interleaved_samples_in_order() {
        let (mut producer, consumer) = RingBuffer::<f64>::new(8);
        let status = Arc::new(OutputStatus::default());
        for sample in 0..8 {
            let _ = producer.push(sample as f64);
        }
        let handle = CaptureHandle {
            consumer: Arc::new(Mutex::new(consumer)),
            status,
            info: info(),
        };
        assert_eq!(handle.pending(), 8);
        let mut destination = [0.0; 8];
        assert_eq!(handle.read(&mut destination), 8);
        for (index, sample) in destination.iter().enumerate() {
            assert_eq!(*sample, index as f64);
        }
        assert_eq!(handle.pending(), 0);
        assert_eq!(handle.read(&mut destination), 0);
    }

    #[test]
    fn capture_shape_and_ring_are_checked_before_device_work() {
        let base = CaptureRequest {
            device: DeviceSelection::Default,
            sample_rate: 48_000,
            channels: 1,
            buffer_frames: None,
            ring_frames: None,
        };
        let mut request = base.clone();
        request.sample_rate = 0;
        assert_eq!(Capture::start(request).unwrap_err(), Error::InvalidSampleRate(0));

        let mut request = base.clone();
        request.channels = 0;
        assert_eq!(
            Capture::start(request).unwrap_err(),
            Error::InvalidInputChannelCount(0)
        );

        let mut request = base.clone();
        request.buffer_frames = Some(0);
        assert_eq!(
            Capture::start(request).unwrap_err(),
            Error::InvalidBufferFrames(0)
        );

        let mut request = base;
        request.ring_frames = Some(0);
        assert_eq!(
            Capture::start(request).unwrap_err(),
            Error::InvalidInputRingFrames {
                frames: 0,
                minimum: 1
            }
        );
    }
}
