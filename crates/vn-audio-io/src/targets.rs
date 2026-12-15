//! The lossless target rail between a control surface and the engine.
//!
//! The scheduled-event queue is best effort. This table is not: each declared parameter has a
//! value and a generation, and the audio callback takes the latest value once per block. A
//! rejected write never reaches a slot; an accepted write is never dropped by queue pressure.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use vn_audio::{Engine, NodeKey, ParameterId, ParameterTarget};

struct TargetSlot {
    node: NodeKey,
    parameter: ParameterId,
    value: AtomicU64,
    generation: AtomicU64,
}

impl TargetSlot {
    fn new(node: NodeKey, parameter: ParameterId) -> Self {
        Self {
            node,
            parameter,
            value: AtomicU64::new(0),
            generation: AtomicU64::new(0),
        }
    }
}

struct TargetSlots {
    slots: Vec<TargetSlot>,
}

impl TargetSlots {
    fn index(&self, node: NodeKey, parameter: ParameterId) -> Option<usize> {
        self.slots
            .binary_search_by_key(&(node, parameter), |slot| (slot.node, slot.parameter))
            .ok()
    }
}

/// The control-side handle for the target table.
#[derive(Clone)]
pub(crate) struct ParameterHandle {
    slots: Arc<TargetSlots>,
    writer: Arc<Mutex<()>>,
}

impl ParameterHandle {
    /// Build one target slot for every parameter in the engine.
    pub(crate) fn from_engine(engine: &Engine) -> Self {
        let slots = engine
            .parameters()
            .iter()
            .map(|info| TargetSlot::new(info.node, info.parameter()))
            .collect();
        Self {
            slots: Arc::new(TargetSlots { slots }),
            writer: Arc::new(Mutex::new(())),
        }
    }

    /// A reader for the audio callback. It starts from no observations and sees every slot
    /// whose generation is already non-zero when it first reads.
    pub(crate) fn reader(&self) -> TargetReader {
        let count = self.slots.slots.len();
        TargetReader {
            slots: Arc::clone(&self.slots),
            last_seen: vec![0; count],
            targets: Vec::with_capacity(count),
        }
    }

    /// Publish a desired value. Returns `false` for an unknown address or a non-finite value.
    ///
    /// The audio callback never calls this method and never takes its lock.
    pub(crate) fn set(&self, node: NodeKey, parameter: ParameterId, value: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        let Some(index) = self.slots.index(node, parameter) else {
            return false;
        };
        let _writer = match self.writer.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let Some(slot) = self.slots.slots.get(index) else {
            return false;
        };
        slot.value.store(value.to_bits(), Ordering::Relaxed);
        slot.generation.fetch_add(1, Ordering::Release);
        true
    }
}

/// The audio-side reader of the target table.
///
/// It is created before the stream starts and owns its last-seen counters and output list.
/// Calling [`prepare`](Self::prepare) never allocates after that construction.
pub(crate) struct TargetReader {
    slots: Arc<TargetSlots>,
    last_seen: Vec<u64>,
    targets: Vec<ParameterTarget>,
}

impl TargetReader {
    /// Collect the parameters whose target changed since the previous call.
    ///
    /// A burst that changed the same slot more than once produces one target with the latest
    /// value. The returned list is ordered by node and then parameter, and its length is at
    /// most the number of parameter slots.
    pub(crate) fn prepare(&mut self) -> &[ParameterTarget] {
        self.targets.clear();
        for (index, slot) in self.slots.slots.iter().enumerate() {
            let generation = slot.generation.load(Ordering::Acquire);
            if generation != self.last_seen[index] {
                let value = f64::from_bits(slot.value.load(Ordering::Relaxed));
                self.last_seen[index] = generation;
                self.targets
                    .push(ParameterTarget::new(slot.node, slot.parameter, value));
            }
        }
        &self.targets
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_audio::{EngineBuilder, GAIN, Gain, NodeKey, Sine, Source};

    fn fixture() -> (ParameterHandle, TargetReader, NodeKey, NodeKey) {
        let mut builder = EngineBuilder::new(48_000.0, 64, 0, 1).unwrap();
        let sine_key = NodeKey::new(1);
        let gain_key = NodeKey::new(2);
        let sine = builder.add(sine_key, Box::new(Sine::new(1, 440.0)));
        let gain = builder.add(gain_key, Box::new(Gain::new(1, 0.5)));
        builder.connect(gain, 0, Source::node(sine, 0)).unwrap();
        builder.connect_output(0, Source::node(gain, 0)).unwrap();
        let engine = builder.build().unwrap();
        let handle = ParameterHandle::from_engine(&engine);
        let reader = handle.reader();
        (handle, reader, sine_key, gain_key)
    }

    #[test]
    fn a_change_is_seen_once_and_a_rewrite_is_seen_again() {
        let (handle, mut reader, _sine, gain) = fixture();
        assert!(reader.prepare().is_empty());

        assert!(handle.set(gain, GAIN, 0.25));
        assert_eq!(reader.prepare(), &[ParameterTarget::new(gain, GAIN, 0.25)]);
        assert!(reader.prepare().is_empty());

        assert!(handle.set(gain, GAIN, 0.25));
        assert_eq!(
            reader.prepare(),
            &[ParameterTarget::new(gain, GAIN, 0.25)],
            "the generation must distinguish a rewrite of the same value"
        );
    }

    #[test]
    fn a_burst_coalesces_to_the_final_target() {
        let (handle, mut reader, _sine, gain) = fixture();

        assert!(handle.set(gain, GAIN, 0.125));
        assert!(handle.set(gain, GAIN, 0.375));
        assert!(handle.set(gain, GAIN, 0.75));

        assert_eq!(reader.prepare(), &[ParameterTarget::new(gain, GAIN, 0.75)]);
    }

    #[test]
    fn unknown_addresses_and_non_finite_values_are_rejected() {
        let (handle, mut reader, sine, gain) = fixture();

        assert!(!handle.set(NodeKey::new(99), GAIN, 1.0));
        assert!(!handle.set(sine, ParameterId::new(99), 1.0));
        assert!(!handle.set(gain, GAIN, f64::NAN));
        assert!(!handle.set(gain, GAIN, f64::INFINITY));

        assert!(reader.prepare().is_empty());
    }

    #[test]
    fn a_concurrent_writer_keeps_the_final_target() {
        let (handle, mut reader, _sine, gain) = fixture();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let writer = {
            let handle = handle.clone();
            let stop = std::sync::Arc::clone(&stop);
            std::thread::spawn(move || {
                let mut value = 0.0_f64;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    value = (value + 0.01) % 1.0;
                    assert!(handle.set(gain, GAIN, value));
                }
            })
        };
        for _ in 0..2_000 {
            let _ = reader.prepare();
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        writer.join().unwrap();

        assert!(handle.set(gain, GAIN, 0.5));
        assert_eq!(reader.prepare(), &[ParameterTarget::new(gain, GAIN, 0.5)]);
    }

    #[test]
    fn different_parameters_are_reported_in_address_order() {
        let (handle, mut reader, sine, gain) = fixture();

        assert!(handle.set(gain, GAIN, 0.25));
        assert!(handle.set(sine, vn_audio::FREQUENCY, 660.0));

        assert_eq!(
            reader.prepare(),
            &[
                ParameterTarget::new(sine, vn_audio::FREQUENCY, 660.0),
                ParameterTarget::new(gain, GAIN, 0.25),
            ]
        );
    }
}
