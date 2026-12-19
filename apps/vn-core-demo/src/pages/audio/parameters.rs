//! Parameter plumbing: descriptor lookup, modulation-depth publication, target mapping,
//! knob/bar/slider/switch adapters and the small label helpers shared by the Synth controls.

use egui::Ui;

use vn_audio::{
    ATTACK, CURVE, CUTOFF, DECAY, DELAY, DELAY_FEEDBACK, DELAY_MIX, DELAY_PARAMETERS, DELAY_TIME_MS,
    DISTORTION_DRIVE, DISTORTION_MIX, DISTORTION_PARAMETERS, Envelope, FILTER_BLEND, FILTER_DRIVE,
    FILTER_ENV_DEPTH, FILTER_KEYTRACK, Filter, HOLD, LFO_PARAMETERS, LFO_RATE, MASTER_GAIN_DB, Mixer,
    ModulationSource, ModulationTarget, OSC_B_DETUNE, OSC_B_LEVEL, OSC_B_RATIO, OSC_B_SPREAD,
    OSC_B_TRANSPOSE, OSC_B_TUNE, OSC_B_UNISON, OSC_DETUNE, OSC_FEEDBACK, OSC_FEEDBACK_TRANSPOSE,
    OSC_FEEDBACK_TUNE, OSC_FM_AMOUNT, OSC_LEVEL, OSC_NOISE_LEVEL, OSC_PARAMETERS, OSC_PULSE_WIDTH,
    OSC_SATURATION, OSC_SPREAD, OSC_SUB_LEVEL, OSC_SUB_SHUFFLE, OSC_TRANSPOSE, OSC_TUNE, OSC_UNISON,
    ParameterDescriptor, ParameterId, ParameterKind, Q, RELEASE, REVERB_DAMPING, REVERB_FEEDBACK, REVERB_MIX,
    REVERB_PARAMETERS, STUTTER_PARAMETERS, STUTTER_RATE, STUTTER_RESAMPLE_RATE, STUTTER_SOFTNESS, SUSTAIN,
};

use crate::audio::{EnvelopeControls, SYNTH_ROUTE_LIMIT, SynthUi};
use crate::theme;
use vn_ui::audio::{
    Knob, KnobTone, LevelBar, ModulationMenu, ParameterCycler, ParameterSelector, ParameterSlider,
    ParameterSwitch, TextSlider,
};

use super::*;

pub(crate) fn choice_label(
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: f64,
) -> String {
    let Some(description) = descriptor(parameters, id) else {
        return format!("{value}");
    };
    vn_ui::audio::parameter_value_text(description, value)
}

pub(crate) fn descriptor(
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
) -> Option<&'static ParameterDescriptor> {
    parameters.iter().find(|parameter| parameter.id == id)
}

/// The frame-scoped modulation view of the Synth page.
///
/// The page publishes this once per Synth frame: the selected source's route depths (used for
/// the highlight), the number of routes from every source (used for the control badge), and
/// which targets the selected source could still connect to (used for the per-control menu and
/// modulation drag). It is a projection over the route list; it never changes a value or adds
/// engine state. A source selection is a two-state UI toggle, matching the Extra modulation
/// buttons. Other Audio tabs publish the default, which carries no active Synth modulation
/// context, so their controls do not show the menu.
pub(crate) const MOD_DEPTHS_KEY: &str = "vn-core-synth-modulation-depths";

#[derive(Clone, Default)]
pub(crate) struct ModDepths {
    active: bool,
    selected: Option<&'static str>,
    selected_routes: Vec<(ModulationTarget, f64)>,
    route_counts: Vec<(ModulationTarget, usize)>,
    connectable: Vec<ModulationTarget>,
}

impl ModDepths {
    pub(crate) fn from_synth(synth: &SynthUi) -> Self {
        let selected = synth.selected_mod_source;
        let selected_routes = synth
            .routes
            .iter()
            .filter_map(|route| {
                let source = route.source_enum()?;
                if Some(source.label()) != selected {
                    return None;
                }
                Some((route.target_enum()?, route.depth))
            })
            .collect();
        let route_counts = ModulationTarget::ALL
            .iter()
            .filter_map(|target| {
                let count = synth
                    .routes
                    .iter()
                    .filter(|route| route.target_enum() == Some(*target))
                    .count();
                (count > 0).then_some((*target, count))
            })
            .collect();
        let connectable = match (
            selected,
            ModulationSource::ALL
                .iter()
                .copied()
                .find(|source| Some(source.label()) == selected),
        ) {
            (Some(_), Some(source)) => ModulationTarget::ALL
                .iter()
                .copied()
                .filter(|target| {
                    synth.routes.iter().any(|route| {
                        route.source_enum() == Some(source) && route.target_enum() == Some(*target)
                    }) || (synth.routes.len() < SYNTH_ROUTE_LIMIT
                        && can_add_route(&synth.routes, source, *target))
                })
                .collect(),
            _ => Vec::new(),
        };
        Self {
            active: true,
            selected,
            selected_routes,
            route_counts,
            connectable,
        }
    }

    pub(crate) fn depth(&self, target: ModulationTarget) -> Option<f64> {
        self.selected_routes
            .iter()
            .find(|(candidate, _)| *candidate == target)
            .map(|(_, depth)| *depth)
    }

    pub(crate) fn route_count(&self, target: ModulationTarget) -> usize {
        self.route_counts
            .iter()
            .find(|(candidate, _)| *candidate == target)
            .map_or(0, |(_, count)| *count)
    }

    pub(crate) fn connectable(&self, target: ModulationTarget) -> bool {
        self.connectable.contains(&target)
    }
}

pub(crate) fn publish_mod_depths(ui: &Ui, depths: &ModDepths) {
    ui.ctx()
        .data_mut(|data| data.insert_temp(egui::Id::unique(MOD_DEPTHS_KEY), depths.clone()));
}

pub(crate) fn mod_depth(ui: &Ui, target: ModulationTarget) -> Option<f64> {
    ui.ctx().data(|data| {
        data.get_temp::<ModDepths>(egui::Id::unique(MOD_DEPTHS_KEY))
            .and_then(|depths| depths.depth(target))
    })
}

pub(crate) fn modulation_menu_for(ui: &Ui, target: ModulationTarget) -> Option<ModulationMenu<'static>> {
    let depths = ui
        .ctx()
        .data(|data| data.get_temp::<ModDepths>(egui::Id::unique(MOD_DEPTHS_KEY)))?;
    if !depths.active {
        return None;
    }
    Some(ModulationMenu::new(
        target,
        depths.selected,
        depths.depth(target).is_some(),
        depths.route_count(target),
        depths.connectable(target),
    ))
}

pub(crate) fn attach_modulation_menu<'a>(
    knob: Knob<'a>,
    ui: &Ui,
    target: Option<ModulationTarget>,
) -> Knob<'a> {
    match target {
        Some(target) => match modulation_menu_for(ui, target) {
            Some(menu) => knob.modulation(mod_depth(ui, target)).modulation_menu(menu),
            None => knob.modulation(mod_depth(ui, target)),
        },
        None => knob,
    }
}

/// The engine target a descriptor-bound control edits, when it has one.
///
/// Envelope and LFO descriptors are shared by their three and two-and-one instances, so those
/// controls pass their explicit target; the slice-and-id mapping here covers every unambiguous
/// control. A control without a target returns `None` and is never highlighted.
pub(crate) fn modulation_target_for(
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
) -> Option<ModulationTarget> {
    use ModulationTarget as T;
    if parameters == OSC_PARAMETERS {
        return match id {
            OSC_TRANSPOSE => Some(T::Osc1Transpose),
            OSC_TUNE => Some(T::Osc1Tune),
            OSC_DETUNE => Some(T::Osc1UnisonDetune),
            OSC_FM_AMOUNT => Some(T::CrossModulation),
            OSC_FEEDBACK => Some(T::OscFeedbackAmount),
            OSC_SATURATION => Some(T::Saturation),
            OSC_PULSE_WIDTH => Some(T::PulseWidth),
            OSC_LEVEL => Some(T::Osc1Level),
            OSC_B_LEVEL => Some(T::Osc2Level),
            OSC_SUB_LEVEL => Some(T::SubLevel),
            OSC_NOISE_LEVEL => Some(T::NoiseLevel),
            OSC_SUB_SHUFFLE => Some(T::SubShuffle),
            OSC_B_TRANSPOSE => Some(T::Osc2Transpose),
            OSC_B_TUNE => Some(T::Osc2Tune),
            OSC_B_DETUNE => Some(T::Osc2UnisonDetune),
            OSC_FEEDBACK_TRANSPOSE => Some(T::OscFeedbackTranspose),
            OSC_FEEDBACK_TUNE => Some(T::OscFeedbackTune),
            _ => None,
        };
    }
    if parameters == Filter::PARAMETERS {
        return match id {
            CUTOFF => Some(T::Cutoff),
            Q => Some(T::Resonance),
            FILTER_BLEND => Some(T::FilterBlend),
            FILTER_DRIVE => Some(T::FilterDrive),
            FILTER_KEYTRACK => Some(T::Keytrack),
            FILTER_ENV_DEPTH => Some(T::FilterEnvDepth),
            _ => None,
        };
    }
    if (parameters == Mixer::PARAMETERS) && id == MASTER_GAIN_DB {
        return Some(T::MasterGain);
    }
    if parameters == DISTORTION_PARAMETERS {
        return match id {
            DISTORTION_DRIVE => Some(T::DistortionDrive),
            DISTORTION_MIX => Some(T::DistortionMix),
            _ => None,
        };
    }
    if parameters == DELAY_PARAMETERS {
        return match id {
            DELAY_TIME_MS => Some(T::DelayTime),
            DELAY_FEEDBACK => Some(T::DelayFeedback),
            DELAY_MIX => Some(T::DelayMix),
            _ => None,
        };
    }
    if parameters == REVERB_PARAMETERS {
        return match id {
            REVERB_DAMPING => Some(T::ReverbDamping),
            REVERB_FEEDBACK => Some(T::ReverbFeedback),
            REVERB_MIX => Some(T::ReverbMix),
            _ => None,
        };
    }
    if parameters == STUTTER_PARAMETERS {
        return match id {
            STUTTER_RATE => Some(T::StutterRate),
            STUTTER_RESAMPLE_RATE => Some(T::StutterResampleRate),
            STUTTER_SOFTNESS => Some(T::StutterSoftness),
            _ => None,
        };
    }
    None
}

/// The short painted label for a control whose descriptor name is too long for a dense card.
///
/// The descriptor still supplies the full name for the tooltip and accessible label, so this is
/// a layout projection only. The mockup's feedback and second-oscillator cards say "Amount",
/// "Transpose", "Tune", and so on; the engine names keep the module prefix.
pub(crate) fn knob_short_label(
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
) -> Option<&'static str> {
    if parameters == OSC_PARAMETERS {
        return match id {
            OSC_FEEDBACK => Some("Amount"),
            OSC_FEEDBACK_TRANSPOSE | OSC_B_TRANSPOSE => Some("Transpose"),
            OSC_FEEDBACK_TUNE | OSC_B_TUNE => Some("Tune"),
            OSC_B_UNISON => Some("Unison"),
            OSC_B_RATIO => Some("Ratio"),
            OSC_B_DETUNE => Some("Detune"),
            OSC_B_SPREAD => Some("Spread 2"),
            OSC_UNISON => Some("Unison"),
            OSC_DETUNE => Some("Detune"),
            OSC_SPREAD => Some("Spread 1"),
            OSC_SUB_SHUFFLE => Some("Shuffle"),
            _ => None,
        };
    }
    if parameters == Filter::PARAMETERS {
        return match id {
            Q => Some("Resonance"),
            FILTER_DRIVE => Some("Drive"),
            FILTER_ENV_DEPTH => Some("Env depth"),
            _ => None,
        };
    }
    if parameters == LFO_PARAMETERS && id == LFO_RATE {
        return Some("Rate");
    }
    if parameters == STUTTER_PARAMETERS {
        return match id {
            STUTTER_RATE => Some("Repeat"),
            STUTTER_RESAMPLE_RATE => Some("Resample"),
            STUTTER_SOFTNESS => Some("Softness"),
            _ => None,
        };
    }
    None
}

#[derive(Clone, Copy)]
pub(crate) enum EnvelopeFamily {
    Amplitude,
    Filter,
    Modulation,
}

pub(crate) fn envelope_target(family: EnvelopeFamily, id: ParameterId) -> Option<ModulationTarget> {
    use ModulationTarget as T;
    match (family, id) {
        (EnvelopeFamily::Amplitude, ATTACK) => Some(T::AmpAttack),
        (EnvelopeFamily::Amplitude, DECAY) => Some(T::AmpDecay),
        (EnvelopeFamily::Amplitude, SUSTAIN) => Some(T::AmpSustain),
        (EnvelopeFamily::Amplitude, RELEASE) => Some(T::AmpRelease),
        (EnvelopeFamily::Amplitude, DELAY) => Some(T::AmpDelay),
        (EnvelopeFamily::Amplitude, HOLD) => Some(T::AmpHold),
        (EnvelopeFamily::Amplitude, CURVE) => Some(T::AmpCurve),
        (EnvelopeFamily::Filter, ATTACK) => Some(T::FilterAttack),
        (EnvelopeFamily::Filter, DECAY) => Some(T::FilterDecay),
        (EnvelopeFamily::Filter, SUSTAIN) => Some(T::FilterSustain),
        (EnvelopeFamily::Filter, RELEASE) => Some(T::FilterRelease),
        (EnvelopeFamily::Filter, DELAY) => Some(T::FilterDelay),
        (EnvelopeFamily::Filter, HOLD) => Some(T::FilterHold),
        (EnvelopeFamily::Filter, CURVE) => Some(T::FilterCurve),
        (EnvelopeFamily::Modulation, ATTACK) => Some(T::ModAttack),
        (EnvelopeFamily::Modulation, DECAY) => Some(T::ModDecay),
        (EnvelopeFamily::Modulation, SUSTAIN) => Some(T::ModSustain),
        (EnvelopeFamily::Modulation, RELEASE) => Some(T::ModRelease),
        (EnvelopeFamily::Modulation, DELAY) => Some(T::ModDelay),
        (EnvelopeFamily::Modulation, HOLD) => Some(T::ModHold),
        (EnvelopeFamily::Modulation, CURVE) => Some(T::ModCurve),
        _ => None,
    }
}

pub(crate) fn parameter_cycler_width(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
    salt: &str,
    width: f32,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    ParameterCycler::from_descriptor(description, value, salt)
        .width(width)
        .show(ui)
}

pub(crate) fn parameter_choice(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
    salt: &str,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    if description.kind != ParameterKind::Choice || description.choices.is_empty() {
        return false;
    }
    let palette = theme::palette(ui.ctx());
    if ui.available_width() < 220.0 {
        micro_label(ui, description.name, palette.text_4);
        ParameterSelector::from_descriptor(description, value, salt)
            .width(ui.available_width())
            .show(ui)
    } else {
        ui.horizontal(|ui| {
            micro_label(ui, description.name, palette.text_4);
            ParameterSelector::from_descriptor(description, value, salt).show(ui)
        })
        .inner
    }
}

pub(crate) fn knob_tone(parameters: &'static [ParameterDescriptor], id: ParameterId) -> KnobTone {
    let amplitude = (parameters == OSC_PARAMETERS) && (id == OSC_FM_AMOUNT || id == OSC_FEEDBACK);
    let expression = (parameters == Filter::PARAMETERS) && (id == Q || id == FILTER_ENV_DEPTH);
    if amplitude || expression || parameters == LFO_PARAMETERS {
        KnobTone::Amber
    } else {
        KnobTone::Accent
    }
}

pub(crate) fn parameter_knob(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
) -> bool {
    parameter_knob_with_target(ui, parameters, id, value, modulation_target_for(parameters, id))
}

pub(crate) fn parameter_knob_with_target(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
    target: Option<ModulationTarget>,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    if description.kind != ParameterKind::Number {
        return false;
    }
    let mut knob = Knob::from_descriptor(description, value).tone(knob_tone(parameters, id));
    if let Some(label) = knob_short_label(parameters, id) {
        knob = knob.short_label(label);
    }
    knob = attach_modulation_menu(knob, ui, target);
    knob.show(ui)
}

pub(crate) fn parameter_envelope_knob(
    ui: &mut Ui,
    family: EnvelopeFamily,
    id: ParameterId,
    value: &mut f64,
) -> bool {
    let Some(description) = descriptor(Envelope::PARAMETERS, id) else {
        return false;
    };
    if description.kind != ParameterKind::Number {
        return false;
    }
    let mut knob = Knob::from_descriptor(description, value).width(52.0);
    knob = attach_modulation_menu(knob, ui, envelope_target(family, id));
    knob.show(ui)
}

pub(crate) fn parameter_envelope_bar(
    ui: &mut Ui,
    family: EnvelopeFamily,
    id: ParameterId,
    value: &mut f64,
    width: f32,
) -> bool {
    let Some(description) = descriptor(Envelope::PARAMETERS, id) else {
        return false;
    };
    if description.kind != ParameterKind::Number {
        return false;
    }
    let mut slider = TextSlider::from_descriptor(description, value)
        .width(width)
        .compact();
    if let Some(target) = envelope_target(family, id) {
        slider = slider.modulation(mod_depth(ui, target));
        if let Some(menu) = modulation_menu_for(ui, target) {
            slider = slider.modulation_menu(menu);
        }
    }
    slider.show(ui)
}

pub(crate) fn envelope_extra_menu(
    ui: &mut Ui,
    family: EnvelopeFamily,
    envelope: &mut EnvelopeControls,
    changed: &mut bool,
) {
    let menu = compact_menu_button(ui, "…", |ui| {
        ui.set_min_width(180.0);
        *changed |= parameter_envelope_knob(ui, family, DELAY, &mut envelope.delay_ms);
        *changed |= parameter_envelope_knob(ui, family, HOLD, &mut envelope.hold_ms);
        *changed |= parameter_envelope_knob(ui, family, CURVE, &mut envelope.curve_percent);
    });
    menu.response.on_hover_text("Delay, hold and curve");
}

pub(crate) fn parameter_knob_width(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
    width: f32,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    if description.kind != ParameterKind::Number {
        return false;
    }
    let mut knob = Knob::from_descriptor(description, value)
        .width(width)
        .tone(knob_tone(parameters, id));
    if let Some(label) = knob_short_label(parameters, id) {
        knob = knob.short_label(label);
    }
    knob = attach_modulation_menu(knob, ui, modulation_target_for(parameters, id));
    knob.show(ui)
}

pub(crate) fn parameter_knob_narrow(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
    target: Option<ModulationTarget>,
    width: f32,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    if description.kind != ParameterKind::Number {
        return false;
    }
    let mut knob = Knob::from_descriptor(description, value)
        .small()
        .width(width)
        .tone(knob_tone(parameters, id));
    if let Some(label) = knob_short_label(parameters, id) {
        knob = knob.short_label(label);
    }
    knob = attach_modulation_menu(knob, ui, target);
    knob.show(ui)
}

pub(crate) fn parameter_level_bar(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
    label: &str,
    width: f32,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    if description.kind != ParameterKind::Number {
        return false;
    }
    let mut bar = LevelBar::from_descriptor(description, value)
        .label(label)
        .width(width);
    if let Some(target) = modulation_target_for(parameters, id) {
        bar = bar.modulation(mod_depth(ui, target));
        if let Some(menu) = modulation_menu_for(ui, target) {
            bar = bar.modulation_menu(menu);
        }
    }
    bar.show(ui)
}

pub(crate) fn parameter_slider(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    value: &mut f64,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    if description.kind != ParameterKind::Number {
        return false;
    }
    ParameterSlider::from_descriptor(description, value).show(ui)
}

pub(crate) fn parameter_switch(
    ui: &mut Ui,
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    on: &mut bool,
) -> bool {
    let Some(description) = descriptor(parameters, id) else {
        return false;
    };
    ParameterSwitch::from_descriptor(description, on).show(ui)
}
