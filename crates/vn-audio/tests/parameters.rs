//! Contract tests for the engine-owned parameter metadata.
//!
//! The page, an automation lane and a future adapter all read the same descriptors. These
//! tests keep the ids aligned with the event constants and keep every range, default and
//! choice label self-consistent.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use vn_audio::{
    ATTACK, CUTOFF, ChannelStrip, DECAY, DcBlocker, Delay, Distortion, ENABLED, Envelope, FILTER_FORM,
    FILTER_TYPE, FREQUENCY, Filter, Formant, GAIN, GAIN_DB, GATE, Gain, MASTER_GAIN_DB, Mixer, PAN,
    ParameterDescriptor, ParameterFormat, ParameterId, ParameterKind, ParameterScale, Processor, Q, RELEASE,
    Reverb, STUTTER_SOFTNESS, SUSTAIN, Signal, Sine, StepSequencer, Stutter, WAVEFORM, Waveform,
};

fn validate(name: &str, parameters: &[ParameterDescriptor]) {
    assert!(!parameters.is_empty(), "{name} must declare parameters");
    let mut ids: Vec<ParameterId> = Vec::new();
    for parameter in parameters {
        assert!(
            !ids.contains(&parameter.id),
            "{name} repeats parameter id {:?}",
            parameter.id
        );
        ids.push(parameter.id);
        assert!(
            parameter.min.is_finite() && parameter.max.is_finite() && parameter.min <= parameter.max,
            "{name} has a bad range for {}",
            parameter.name
        );
        assert!(
            parameter.default >= parameter.min && parameter.default <= parameter.max,
            "{name} default is outside the range for {}",
            parameter.name
        );
        assert!(
            parameter.precision <= 6,
            "{name} asks for too many decimals on {}",
            parameter.name
        );
        match parameter.kind {
            ParameterKind::Number => {
                assert!(
                    parameter.choices.is_empty(),
                    "{name} number has choices: {}",
                    parameter.name
                );
            }
            ParameterKind::Choice | ParameterKind::Switch => {
                assert!(
                    !parameter.choices.is_empty(),
                    "{name} choice has no labels: {}",
                    parameter.name
                );
                assert!(
                    parameter
                        .choices
                        .iter()
                        .any(|choice| (choice.value - parameter.default).abs() < 1e-9),
                    "{name} default is not a choice for {}",
                    parameter.name
                );
            }
        }
        let mut values = Vec::new();
        let mut labels = Vec::new();
        for choice in parameter.choices {
            assert!(
                choice.value >= parameter.min && choice.value <= parameter.max,
                "{name} choice is outside the range for {}",
                parameter.name
            );
            assert!(
                !labels.contains(&choice.label),
                "{name} repeats a label on {}",
                parameter.name
            );
            assert!(!values.contains(&choice.value), "{name} repeats a choice value");
            labels.push(choice.label);
            values.push(choice.value);
        }
    }
}

#[test]
fn every_reference_processor_declares_self_consistent_metadata() {
    let instances: [(&str, &'static [ParameterDescriptor]); 14] = [
        ("Signal", Signal::new(1, 440.0, Waveform::Sine).parameters()),
        ("Envelope", Envelope::new(1).parameters()),
        ("ChannelStrip", ChannelStrip::new(-12.0, 0.0).parameters()),
        ("Mixer", Mixer::new(1, -6.0).parameters()),
        ("DcBlocker", DcBlocker::new(1).parameters()),
        ("Filter", Filter::new(1).parameters()),
        ("Gain", Gain::new(1, 1.0).parameters()),
        ("Sine", Sine::new(1, 440.0).parameters()),
        ("Distortion", Distortion::new(1).parameters()),
        ("Delay", Delay::new(1).parameters()),
        ("Reverb", Reverb::new(1).parameters()),
        ("Formant", Formant::new(1).parameters()),
        ("Stutter", Stutter::new(1).parameters()),
        ("StepSequencer", StepSequencer::new().parameters()),
    ];
    for (name, parameters) in instances {
        assert!(!parameters.is_empty(), "{name} reports no parameters");
        validate(name, parameters);
    }
}

#[test]
fn parameter_ids_match_the_event_constants() {
    assert!(Signal::PARAMETERS.iter().any(|p| p.id == FREQUENCY));
    assert!(Signal::PARAMETERS.iter().any(|p| p.id == WAVEFORM));
    assert!(Envelope::PARAMETERS.iter().any(|p| p.id == ATTACK));
    assert!(Envelope::PARAMETERS.iter().any(|p| p.id == DECAY));
    assert!(Envelope::PARAMETERS.iter().any(|p| p.id == SUSTAIN));
    assert!(Envelope::PARAMETERS.iter().any(|p| p.id == RELEASE));
    assert!(ChannelStrip::PARAMETERS.iter().any(|p| p.id == GAIN_DB));
    assert!(ChannelStrip::PARAMETERS.iter().any(|p| p.id == PAN));
    assert!(Mixer::PARAMETERS.iter().any(|p| p.id == MASTER_GAIN_DB));
    assert!(DcBlocker::PARAMETERS.iter().any(|p| p.id == ENABLED));
    assert!(Filter::PARAMETERS.iter().any(|p| p.id == FILTER_TYPE));
    assert!(Filter::PARAMETERS.iter().any(|p| p.id == FILTER_FORM));
    assert!(Filter::PARAMETERS.iter().any(|p| p.id == CUTOFF));
    assert!(Filter::PARAMETERS.iter().any(|p| p.id == Q));
    assert!(Gain::PARAMETERS.iter().any(|p| p.id == GAIN));
    assert!(Stutter::PARAMETERS.iter().any(|p| p.id == STUTTER_SOFTNESS));
}

#[test]
fn the_page_labels_ranges_and_choices_come_from_the_descriptors() {
    let frequency = Signal::PARAMETERS
        .iter()
        .find(|parameter| parameter.id == FREQUENCY)
        .unwrap();
    assert_eq!(frequency.name, "Frequency");
    assert_eq!(frequency.unit, "Hz");
    assert_eq!(frequency.min, 55.0);
    assert_eq!(frequency.max, 2_000.0);
    assert_eq!(frequency.default, 440.0);

    let source = Signal::PARAMETERS
        .iter()
        .find(|parameter| parameter.id == WAVEFORM)
        .unwrap();
    assert_eq!(source.name, "Source");
    assert_eq!(source.choices.len(), 10);
    assert_eq!(source.choices[0].label, "Sine");
    assert_eq!(source.choices[4].label, "White noise");
    assert_eq!(source.choices[5].label, "Pink noise");
    assert_eq!(source.choices[6].label, "Brown noise");
    assert_eq!(source.choices[9].label, "Sweep");
    assert_eq!(source.choice_label(0.0), Some("Sine"));
    assert_eq!(source.choice_label(3.2), Some("Sawtooth"));
    assert_eq!(source.choice_label(99.0), None);

    let gain = ChannelStrip::PARAMETERS
        .iter()
        .find(|parameter| parameter.id == GAIN_DB)
        .unwrap();
    assert_eq!(gain.unit, "dB");
    assert_eq!((gain.min, gain.max), (-60.0, 6.0));
    assert_eq!(gain.precision, 1);
    let pan = ChannelStrip::PARAMETERS
        .iter()
        .find(|parameter| parameter.id == PAN)
        .unwrap();
    assert_eq!(pan.format, ParameterFormat::Pan);
    assert_eq!((pan.min, pan.max), (-100.0, 100.0));

    let cutoff = Filter::PARAMETERS
        .iter()
        .find(|parameter| parameter.id == CUTOFF)
        .unwrap();
    assert_eq!(cutoff.scale, ParameterScale::Logarithmic);
    assert_eq!((cutoff.min, cutoff.max), (20.0, 20_000.0));
    assert_eq!(cutoff.unit, "Hz");
    let response = Filter::PARAMETERS
        .iter()
        .find(|parameter| parameter.id == FILTER_TYPE)
        .unwrap();
    assert_eq!(response.choices[0].label, "Off");
    assert_eq!(response.choices[1].label, "Low-pass");
    assert_eq!(response.choices[4].label, "Notch");
    let form = Filter::PARAMETERS
        .iter()
        .find(|parameter| parameter.id == FILTER_FORM)
        .unwrap();
    assert_eq!(form.choices[0].label, "1-pole");
    assert_eq!(form.choices[1].label, "Biquad");
}

#[test]
fn the_adsr_and_switches_have_their_declared_display_units() {
    for (id, name, unit) in [
        (ATTACK, "Attack", "ms"),
        (DECAY, "Decay", "ms"),
        (SUSTAIN, "Sustain", "%"),
        (RELEASE, "Release", "ms"),
    ] {
        let parameter = Envelope::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == id)
            .unwrap();
        assert_eq!(parameter.name, name);
        assert_eq!(parameter.unit, unit);
    }
    let gate = Envelope::PARAMETERS
        .iter()
        .find(|parameter| parameter.id == GATE)
        .unwrap();
    let enabled = DcBlocker::PARAMETERS
        .iter()
        .find(|parameter| parameter.id == ENABLED)
        .unwrap();
    assert_eq!(gate.kind, ParameterKind::Switch);
    assert_eq!(enabled.kind, ParameterKind::Switch);
    assert_eq!(enabled.choice_label(0.0), Some("Off"));
    assert_eq!(enabled.choice_label(1.0), Some("On"));
}
