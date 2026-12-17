//! The lossless target rail between a control surface and the engine.
//!
//! The scheduled-event queue is best effort. This table is not: each registered parameter has a
//! value and a generation, the audio callback takes the latest value once per block, and a
//! rejected write never reaches a slot. The table is fixed-capacity so a replacement graph can
//! register new stable keys without allocating on the audio thread. Values for keys the current
//! plan does not declare stay in the table; the reader skips them until a plan that contains them
//! is installed.

use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use vn_audio::{Engine, GraphPlan, NodeKey, ParameterId, ParameterInfo, ParameterTarget};

/// The default capacity for a target table that starts with a small graph.
///
/// A product may open a small placeholder graph and later install a full multi-voice synth. The
/// table keeps every known target address, so it must have room for the initial graph plus the
/// largest replacement: the 32-voice Synth graph declares 3,792 parameters and the Signal graph
/// 35, well inside this reserve.
const TARGET_SLOT_CAPACITY: usize = 4_096;

struct TargetSlot {
    active: AtomicBool,
    node: AtomicU64,
    parameter: AtomicU16,
    value: AtomicU64,
    generation: AtomicU64,
}

impl TargetSlot {
    fn empty() -> Self {
        Self {
            active: AtomicBool::new(false),
            node: AtomicU64::new(0),
            parameter: AtomicU16::new(0),
            value: AtomicU64::new(0),
            generation: AtomicU64::new(0),
        }
    }

    fn matches(&self, node: NodeKey, parameter: ParameterId) -> bool {
        self.active.load(Ordering::Acquire)
            && self.node.load(Ordering::Relaxed) == node.get()
            && self.parameter.load(Ordering::Relaxed) == parameter.get()
    }

    fn register(&self, node: NodeKey, parameter: ParameterId) {
        self.node.store(node.get(), Ordering::Relaxed);
        self.parameter.store(parameter.get(), Ordering::Relaxed);
        self.active.store(true, Ordering::Release);
    }

    fn store(&self, value: f64) {
        self.value.store(value.to_bits(), Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::Release);
    }
}

struct TargetSlots {
    slots: Vec<TargetSlot>,
}

impl TargetSlots {
    fn new(capacity: usize) -> Self {
        Self {
            slots: (0..capacity).map(|_| TargetSlot::empty()).collect(),
        }
    }

    fn index(&self, node: NodeKey, parameter: ParameterId) -> Option<usize> {
        self.slots.iter().position(|slot| slot.matches(node, parameter))
    }
}

/// The control-side handle for the target table.
#[derive(Clone)]
pub(crate) struct ParameterHandle {
    slots: Arc<TargetSlots>,
    writer: Arc<Mutex<()>>,
}

impl ParameterHandle {
    /// Build a fixed target table for the initial plan and every future replacement.
    pub(crate) fn from_engine(engine: &Engine) -> Self {
        let capacity = engine.parameters().len().max(TARGET_SLOT_CAPACITY);
        let handle = Self {
            slots: Arc::new(TargetSlots::new(capacity)),
            writer: Arc::new(Mutex::new(())),
        };
        let _ = handle.register_parameters(engine.parameters());
        handle
    }

    /// A reader for the audio callback. It starts from no observations and sees every slot
    /// whose generation is already non-zero when it first reads.
    pub(crate) fn reader(&self) -> TargetReader {
        let count = self.slots.slots.len();
        TargetReader {
            slots: Arc::clone(&self.slots),
            last_seen: vec![0; count],
            targets: Vec::with_capacity(count),
            last_generation: 0,
        }
    }

    /// Publish a desired value. Returns `false` for an unknown address or a non-finite value.
    ///
    /// A key registered for a prepared plan is accepted before that plan is installed; the
    /// audio reader skips it until the plan that contains it is active. The audio callback never
    /// calls this method and never takes its lock.
    pub(crate) fn set(&self, node: NodeKey, parameter: ParameterId, value: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        let _writer = match self.writer.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let Some(index) = self.slots.index(node, parameter) else {
            return false;
        };
        let Some(slot) = self.slots.slots.get(index) else {
            return false;
        };
        slot.store(value);
        true
    }

    /// Register every parameter a prepared plan can address without allocating.
    ///
    /// The table keeps the values of keys that were already known. A key that is new gets a
    /// fresh slot with no target, so the new plan's constructor value applies until the owner
    /// writes one. Returns `false`, registering nothing, when the fixed table has no room for
    /// all the new keys.
    pub(crate) fn register_plan(&self, plan: &GraphPlan) -> bool {
        self.register_parameters(plan.parameters())
    }

    fn register_parameters(&self, parameters: &[ParameterInfo]) -> bool {
        let _writer = match self.writer.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let mut missing = 0_usize;
        for info in parameters {
            if self.slots.index(info.node, info.parameter()).is_none() {
                missing += 1;
            }
        }
        if missing == 0 {
            return true;
        }
        let free = self
            .slots
            .slots
            .iter()
            .filter(|slot| !slot.active.load(Ordering::Acquire))
            .count();
        if missing > free {
            return false;
        }
        for info in parameters {
            if self.slots.index(info.node, info.parameter()).is_some() {
                continue;
            }
            let Some(slot) = self
                .slots
                .slots
                .iter()
                .find(|slot| !slot.active.load(Ordering::Acquire))
            else {
                return false;
            };
            slot.register(info.node, info.parameter());
        }
        true
    }
}

/// The audio-side reader of the target table.
///
/// It is created before the stream starts and owns its last-seen counters and output list.
/// Calling [`prepare`](Self::prepare) never allocates after that construction. When the engine
/// installs a new plan, the reader resets its observations so every surviving target is sent
/// again for the new plan's first block.
pub(crate) struct TargetReader {
    slots: Arc<TargetSlots>,
    last_seen: Vec<u64>,
    targets: Vec<ParameterTarget>,
    last_generation: u64,
}

impl TargetReader {
    /// Collect the parameters whose target changed since the previous call and whose address
    /// belongs to the engine's current plan.
    ///
    /// A burst that changed the same slot more than once produces one target with the latest
    /// value. The returned list is ordered by the table's registration order; a section whose
    /// first plan is sorted registers in `(NodeKey, ParameterId)` order.
    pub(crate) fn prepare(&mut self, engine: &Engine) -> &[ParameterTarget] {
        let generation = engine.plan_generation();
        if generation != self.last_generation {
            self.last_seen.fill(0);
            self.last_generation = generation;
        }
        self.targets.clear();
        let parameters = engine.parameters();
        for (index, slot) in self.slots.slots.iter().enumerate() {
            if !slot.active.load(Ordering::Acquire) {
                continue;
            }
            let slot_generation = slot.generation.load(Ordering::Acquire);
            if self.last_seen.get(index).copied().unwrap_or(0) == slot_generation {
                continue;
            }
            let node = NodeKey::new(slot.node.load(Ordering::Relaxed));
            let parameter = ParameterId::new(slot.parameter.load(Ordering::Relaxed));
            if !has_parameter(parameters, node, parameter) {
                continue;
            }
            let value = f64::from_bits(slot.value.load(Ordering::Relaxed));
            if let Some(seen) = self.last_seen.get_mut(index) {
                *seen = slot_generation;
            }
            self.targets.push(ParameterTarget::new(node, parameter, value));
        }
        &self.targets
    }
}

fn has_parameter(parameters: &[ParameterInfo], node: NodeKey, parameter: ParameterId) -> bool {
    parameters
        .binary_search_by_key(&(node, parameter), |info| (info.node, info.descriptor.id))
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_audio::{EngineBuilder, FREQUENCY, GAIN, Gain, InstallOptions, NodeKey, Sine, Source};

    fn fixture() -> (ParameterHandle, TargetReader, Engine, NodeKey, NodeKey) {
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
        (handle, reader, engine, sine_key, gain_key)
    }

    #[test]
    fn the_default_table_has_room_for_a_large_replacement_plan() {
        let (handle, _reader, _engine, _sine, _gain) = fixture();
        let mut builder = EngineBuilder::new(48_000.0, 64, 0, 1).unwrap();
        let source = builder.add(NodeKey::new(500), Box::new(Sine::new(1, 440.0)));
        for index in 0..300_u64 {
            let gain = builder.add(NodeKey::new(1_000 + index), Box::new(Gain::new(1, 0.5)));
            builder.connect(gain, 0, Source::node(source, 0)).unwrap();
            if index == 299 {
                builder.connect_output(0, Source::node(gain, 0)).unwrap();
            }
        }
        let plan = builder.build_plan().unwrap();
        assert!(
            plan.parameters().len() > 256,
            "the test plan must exceed the old 256-slot table"
        );
        assert!(
            handle.register_plan(&plan),
            "the default target table cannot take a larger replacement graph"
        );
    }

    #[test]
    fn a_change_is_seen_once_and_a_rewrite_is_seen_again() {
        let (handle, mut reader, engine, _sine, gain) = fixture();
        assert!(reader.prepare(&engine).is_empty());

        assert!(handle.set(gain, GAIN, 0.25));
        assert_eq!(reader.prepare(&engine), &[ParameterTarget::new(gain, GAIN, 0.25)]);
        assert!(reader.prepare(&engine).is_empty());

        assert!(handle.set(gain, GAIN, 0.25));
        assert_eq!(
            reader.prepare(&engine),
            &[ParameterTarget::new(gain, GAIN, 0.25)],
            "the generation must distinguish a rewrite of the same value"
        );
    }

    #[test]
    fn a_burst_coalesces_to_the_final_target() {
        let (handle, mut reader, engine, _sine, gain) = fixture();

        assert!(handle.set(gain, GAIN, 0.125));
        assert!(handle.set(gain, GAIN, 0.375));
        assert!(handle.set(gain, GAIN, 0.75));

        assert_eq!(reader.prepare(&engine), &[ParameterTarget::new(gain, GAIN, 0.75)]);
    }

    #[test]
    fn unknown_addresses_and_non_finite_values_are_rejected() {
        let (handle, mut reader, engine, sine, gain) = fixture();

        assert!(!handle.set(NodeKey::new(99), GAIN, 1.0));
        assert!(!handle.set(sine, ParameterId::new(99), 1.0));
        assert!(!handle.set(gain, GAIN, f64::NAN));
        assert!(!handle.set(gain, GAIN, f64::INFINITY));

        assert!(reader.prepare(&engine).is_empty());
    }

    #[test]
    fn a_concurrent_writer_keeps_the_final_target() {
        let (handle, mut reader, engine, _sine, gain) = fixture();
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
            let _ = reader.prepare(&engine);
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        writer.join().unwrap();

        assert!(handle.set(gain, GAIN, 0.5));
        assert_eq!(reader.prepare(&engine), &[ParameterTarget::new(gain, GAIN, 0.5)]);
    }

    #[test]
    fn different_parameters_are_reported_in_address_order() {
        let (handle, mut reader, engine, sine, gain) = fixture();

        assert!(handle.set(gain, GAIN, 0.25));
        assert!(handle.set(sine, FREQUENCY, 660.0));

        assert_eq!(
            reader.prepare(&engine),
            &[
                ParameterTarget::new(sine, FREQUENCY, 660.0),
                ParameterTarget::new(gain, GAIN, 0.25),
            ]
        );
    }

    #[test]
    fn a_prepared_plan_registers_keys_and_resends_surviving_targets_after_install() {
        let (handle, mut reader, mut engine, _sine, gain) = fixture();
        let mut builder = EngineBuilder::new(48_000.0, 64, 0, 1).unwrap();
        let sine = builder.add(NodeKey::new(1), Box::new(Sine::new(1, 440.0)));
        let replacement_gain = builder.add(NodeKey::new(2), Box::new(Gain::new(1, 0.2)));
        let extra = builder.add(NodeKey::new(3), Box::new(Gain::new(1, 0.5)));
        builder
            .connect(replacement_gain, 0, Source::node(sine, 0))
            .unwrap();
        builder.connect(extra, 0, Source::node(sine, 0)).unwrap();
        builder
            .connect_output(0, Source::node(replacement_gain, 0))
            .unwrap();
        let plan = builder.build_plan().unwrap();

        assert!(handle.register_plan(&plan));
        assert!(handle.set(gain, GAIN, 0.25));
        assert!(handle.set(NodeKey::new(3), GAIN, 0.75));

        let before = reader.prepare(&engine);
        assert_eq!(before, &[ParameterTarget::new(gain, GAIN, 0.25)]);

        engine.install_plan(plan, InstallOptions::cut_fresh()).unwrap();
        let after = reader.prepare(&engine);
        assert_eq!(after.len(), 2);
        assert!(after.contains(&ParameterTarget::new(gain, GAIN, 0.25)));
        assert!(after.contains(&ParameterTarget::new(NodeKey::new(3), GAIN, 0.75)));
    }
}
