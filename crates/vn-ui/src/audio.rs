//! Pure audio-instrument views for the Audio page.
//!
//! These are control-side drawings, not processors. They take parameter values, borrowed
//! sample slices or a small row list and paint one frame with the kit's theme; they never
//! touch an audio device, an engine callback or a lock. A caller can draw the same values in
//! a headless test, and the audio render path remains exactly what `vn-audio` compiles.
//!
//! The widgets are grouped by role: the parameter controls, modulation widgets, read-only
//! views, meters, the matrix, the keyboard, the formant views and the small support helpers.
//! The public names are re-exported here so `vn_ui::audio::Knob` and the rest of the existing
//! surface do not move.
//!
//! The module lives behind the `audio` feature, so a product that does not draw a synthesizer
//! does not compile `vn-audio` into its interface. The views deliberately depend on the
//! public, pure preview helpers in `vn-audio` rather than duplicating the waveform or filter
//! equations a second time.

mod controls;
mod formant;
mod keyboard;
mod matrix;
mod meters;
mod modulation;
mod support;
mod views;

pub use controls::{
    Knob, KnobTone, ModulationSlider, ParameterCycler, ParameterSelector, ParameterSlider, ParameterSwitch,
    TextSlider,
};
pub use formant::{FormantResponseView, FormantTuner, XyPad};
pub use keyboard::{KeyboardEvent, KeyboardView};
pub use matrix::{ModMatrixRow, ModMatrixView};
pub use meters::{LevelBar, VoiceMeter};
pub use modulation::{
    ModMeterRow, ModMeterView, ModSourceButton, ModulationHighlight, ModulationMenu, ModulationMenuAction,
    ModulationOverlay, ModulationOverlayRow, take_modulation_menu_actions,
};
pub use support::{caption_size, parameter_value_text};
pub use views::{
    EnvelopeEditor, EnvelopeView, FilterResponseView, LfoView, ScopeView, StepSequencerEditor,
    StepSequencerView, WaveView,
};

#[cfg(test)]
mod tests {
    use crate::theme::{self};
    use egui::{Color32, CursorIcon, Pos2, Rect, Shape, Ui, Vec2, pos2};
    use vn_audio::{
        FORMANT_BAND_COUNT, FormantTuning, LfoWaveform, ModulationTarget, OscWaveform, Waveform,
        filter_response_db,
    };

    use super::controls::*;
    use super::formant::*;
    use super::keyboard::*;
    use super::matrix::*;
    use super::meters::*;
    use super::modulation::*;
    use super::support::*;
    use super::views::*;

    fn run(width: f32, height: f32, add: impl FnMut(&mut Ui)) -> egui::FullOutput {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height));
        let mut output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            add,
        );
        output.textures_delta.clear();
        output
    }

    #[test]
    fn a_knob_paints_and_keeps_idle_state() {
        let mut value = 800.0_f64;
        let output = run(320.0, 180.0, |ui| {
            let changed = Knob::new("Cutoff", &mut value, 20.0, 20_000.0)
                .unit("Hz")
                .logarithmic(true)
                .default_value(800.0)
                .show(ui);
            assert!(!changed, "no gesture, no change");
        });
        assert_eq!(value, 800.0);
        assert!(
            output.shapes.len() > 6,
            "the knob painted: {}",
            output.shapes.len()
        );
        let middle = (20.0_f64 * 20_000.0).sqrt();
        assert!((value_fraction(middle, 20.0, 20_000.0, true) - 0.5).abs() < 1e-12);
        assert!((value_from_fraction(0.0, 20.0, 20_000.0, true) - 20.0).abs() < 1e-9);
        assert!((value_from_fraction(1.0, 20.0, 20_000.0, true) - 20_000.0).abs() < 1e-6);
    }

    fn drag_knob(shift: bool) -> f64 {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut value = 50.0;
        {
            let mut frame = |events: Vec<egui::Event>, modifiers: egui::Modifiers| {
                vn_ui_test::step_events_with_modifiers(&context, 200.0, 180.0, modifiers, events, |ui| {
                    let _ = Knob::new("Value", &mut value, 0.0, 100.0).size(40.0).show(ui);
                })
            };
            let center = pos2(30.0, 28.0);
            let _ = frame(Vec::new(), egui::Modifiers::NONE);
            let _ = frame(
                vec![egui::Event::PointerButton {
                    pos: center,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                }],
                egui::Modifiers::NONE,
            );
            let modifiers = if shift {
                egui::Modifiers::SHIFT
            } else {
                egui::Modifiers::NONE
            };
            let _ = frame(
                vec![egui::Event::PointerMoved(pos2(center.x, center.y - 20.0))],
                modifiers,
            );
            let _ = frame(
                vec![egui::Event::PointerButton {
                    pos: pos2(center.x, center.y - 20.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                egui::Modifiers::NONE,
            );
        }
        value
    }

    #[test]
    fn a_knob_shift_drag_is_finer_than_a_plain_drag() {
        let plain = drag_knob(false);
        let fine = drag_knob(true);
        assert!(plain > 50.0, "plain drag moved the value: {plain}");
        assert!(fine > 50.0, "fine drag moved the value: {fine}");
        assert!(
            plain > fine,
            "Shift must make the drag finer: plain {plain}, fine {fine}"
        );
    }

    #[test]
    fn disabled_parameter_controls_ignore_pointer_input() {
        let descriptor = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_SYNC)
            .expect("the sync switch descriptor");
        let switch_context = egui::Context::default();
        theme::install(&switch_context, theme::Brand::CORE);
        theme::apply(&switch_context, true);
        let mut on = false;
        {
            let mut frame = |events: Vec<egui::Event>| {
                vn_ui_test::step_events(&switch_context, 320.0, 80.0, events, |ui| {
                    let _ = ParameterSwitch::from_descriptor(descriptor, &mut on)
                        .enabled(false)
                        .show(ui);
                })
            };
            frame(Vec::new());
            let position = pos2(10.0, 12.0);
            frame(vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]);
            frame(vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]);
            frame(Vec::new());
        }
        assert!(!on, "a disabled switch does not toggle");

        let knob_context = egui::Context::default();
        theme::install(&knob_context, theme::Brand::CORE);
        theme::apply(&knob_context, true);
        let mut value = 50.0;
        {
            let mut frame = |events: Vec<egui::Event>| {
                vn_ui_test::step_events(&knob_context, 200.0, 180.0, events, |ui| {
                    let _ = Knob::new("Value", &mut value, 0.0, 100.0).enabled(false).show(ui);
                })
            };
            let center = pos2(30.0, 28.0);
            frame(Vec::new());
            frame(vec![egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]);
            let _ = frame(vec![egui::Event::PointerMoved(pos2(center.x, center.y - 20.0))]);
            frame(vec![egui::Event::PointerButton {
                pos: pos2(center.x, center.y - 20.0),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert_eq!(value, 50.0, "a disabled knob does not move");
    }

    #[test]
    fn a_knob_binds_every_field_from_its_parameter_descriptor() {
        let descriptor = vn_audio::Envelope::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::ATTACK)
            .expect("the attack descriptor");
        let mut value = 100.0;
        let knob = Knob::from_descriptor(descriptor, &mut value);
        assert_eq!(knob.label, descriptor.name);
        assert_eq!(knob.min, descriptor.min);
        assert_eq!(knob.max, descriptor.max);
        assert_eq!(knob.unit, descriptor.unit);
        assert_eq!(knob.decimals, usize::from(descriptor.precision));
        assert_eq!(
            knob.logarithmic,
            descriptor.scale == vn_audio::ParameterScale::Logarithmic
        );
        assert_eq!(knob.default_value, Some(descriptor.default));
    }

    #[test]
    fn a_knob_right_click_menu_resets_the_default() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut value = 500.0_f64;
        let mut frame = |events: Vec<egui::Event>| {
            vn_ui_test::step_events(&context, 160.0, 120.0, events, |ui| {
                let _ = Knob::new("Cutoff", &mut value, 20.0, 20_000.0)
                    .default_value(800.0)
                    .show(ui);
            })
        };
        let _ = frame(Vec::new());
        let position = pos2(30.0, 25.0);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Secondary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Secondary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let drawn = frame(Vec::new());
        let item = drawn
            .rect_of("Reset to default")
            .expect("the context menu paints the reset item");
        let position = item.center();
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(Vec::new());
        assert_eq!(value, 800.0);
    }

    #[test]
    fn parameter_value_text_uses_the_descriptor_display_form() {
        let attack = vn_audio::Envelope::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::ATTACK)
            .expect("the attack descriptor");
        assert_eq!(
            parameter_value_text(attack, attack.default),
            value_text(attack.default, usize::from(attack.precision), attack.unit)
        );
        let waveform = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_WAVEFORM)
            .expect("the waveform descriptor");
        let choice = waveform.choices[0];
        assert_eq!(parameter_value_text(waveform, choice.value), choice.label);
        let pan = vn_audio::ChannelStrip::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::PAN)
            .expect("the pan descriptor");
        assert_eq!(parameter_value_text(pan, 0.0), "C");
        assert_eq!(parameter_value_text(pan, -30.0), "L 30");
        assert_eq!(parameter_value_text(pan, 42.0), "R 42");
    }

    #[test]
    fn a_parameter_selector_and_switch_bind_their_descriptors() {
        let choice = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_WAVEFORM)
            .expect("the waveform choice descriptor");
        let switch = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_SYNC)
            .expect("the sync switch descriptor");
        let mut value = 0.0;
        let selector = ParameterSelector::from_descriptor(choice, &mut value, "waveform");
        assert_eq!(selector.descriptor, choice);
        assert_eq!(selector.salt, "waveform");
        let mut on = false;
        let switch_control = ParameterSwitch::from_descriptor(switch, &mut on);
        assert_eq!(switch_control.descriptor, switch);

        let output = run(320.0, 140.0, |ui| {
            let mut value = 0.0;
            assert!(
                !ParameterSelector::from_descriptor(choice, &mut value, "waveform").show(ui),
                "no selection, no change"
            );
            let mut on = false;
            assert!(
                !ParameterSwitch::from_descriptor(switch, &mut on).show(ui),
                "no click, no toggle"
            );
            let mut number = 0.0;
            assert!(
                !ParameterSelector::from_descriptor(
                    &vn_audio::Envelope::PARAMETERS[0],
                    &mut number,
                    "number"
                )
                .show(ui),
                "a numeric descriptor draws no choice control"
            );
        });
        assert!(output.shapes.len() > 2, "the selector and switch painted");
    }

    #[test]
    fn a_parameter_selector_cycles_with_arrow_keys_when_focused() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let descriptor = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_WAVEFORM)
            .expect("the waveform choice descriptor");
        let first = descriptor.choices[0].value;
        let second = descriptor.choices[1].value;
        let mut value = first;
        let mut frame = |events: Vec<egui::Event>| {
            vn_ui_test::step_events(&context, 320.0, 120.0, events, |ui| {
                let _ = ParameterSelector::from_descriptor(descriptor, &mut value, "waveform").show(ui);
            })
        };
        let _ = frame(Vec::new());
        let position = pos2(60.0, 12.0);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(Vec::new());
        assert_eq!(value, second);
    }

    #[test]
    fn a_parameter_cycler_advances_on_left_click_and_rewinds_on_right_click() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let descriptor = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_WAVEFORM)
            .expect("the waveform choice descriptor");
        let first = descriptor.choices[0].value;
        let second = descriptor.choices[1].value;
        let last = descriptor.choices[descriptor.choices.len() - 1].value;
        let mut value = first;
        let position = pos2(60.0, 12.0);
        let click = |value: &mut f64, button: egui::PointerButton| {
            let mut frame = |events: Vec<egui::Event>| {
                vn_ui_test::step_events(&context, 320.0, 120.0, events, |ui| {
                    let _ = ParameterCycler::from_descriptor(descriptor, value, "waveform").show(ui);
                })
            };
            let _ = frame(Vec::new());
            let _ = frame(vec![egui::Event::PointerMoved(position)]);
            let _ = frame(vec![egui::Event::PointerButton {
                pos: position,
                button,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]);
            let _ = frame(vec![egui::Event::PointerButton {
                pos: position,
                button,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]);
        };
        click(&mut value, egui::PointerButton::Primary);
        assert_eq!(value, second, "a primary click advances the waveform");
        click(&mut value, egui::PointerButton::Secondary);
        assert_eq!(value, first, "a secondary click goes back one waveform");
        click(&mut value, egui::PointerButton::Secondary);
        assert_eq!(value, last, "going back from the first wraps to the last");
    }

    #[test]
    fn a_parameter_slider_right_click_menu_resets_the_default() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let descriptor = vn_audio::Envelope::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::ATTACK)
            .expect("the attack descriptor");
        let mut value = descriptor.max;
        let mut frame = |events: Vec<egui::Event>| {
            vn_ui_test::step_events(&context, 320.0, 160.0, events, |ui| {
                let _ = ParameterSlider::from_descriptor(descriptor, &mut value).show(ui);
            })
        };
        let _ = frame(Vec::new());
        let position = pos2(120.0, 20.0);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Secondary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Secondary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let drawn = frame(Vec::new());
        let item = drawn
            .rect_of("Reset to default")
            .expect("the slider context menu paints the reset item");
        let position = item.center();
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(Vec::new());
        assert_eq!(value, descriptor.default);
    }

    #[test]
    fn a_parameter_slider_binds_pan_and_log_descriptors() {
        let pan = vn_audio::ChannelStrip::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::PAN)
            .expect("the pan descriptor");
        let attack = vn_audio::Envelope::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::ATTACK)
            .expect("the attack descriptor");
        let mut value = 0.0;
        let slider = ParameterSlider::from_descriptor(pan, &mut value);
        assert_eq!(slider.descriptor, pan);
        let output = run(320.0, 160.0, |ui| {
            let mut value = 0.0;
            assert!(
                !ParameterSlider::from_descriptor(pan, &mut value).show(ui),
                "no gesture, no change"
            );
            let mut attack_value = 100.0;
            assert!(
                !ParameterSlider::from_descriptor(attack, &mut attack_value).show(ui),
                "no gesture, no change"
            );
        });
        assert!(output.shapes.len() > 2, "the sliders painted");
        assert_eq!(pan_text(0.0), "C");
        assert_eq!(pan_text(-30.0), "L 30");
        assert_eq!(pan_text(42.0), "R 42");
    }

    #[test]
    fn a_parameter_switch_toggles_on_a_headless_click() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let descriptor = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_SYNC)
            .expect("the sync switch descriptor");
        let mut on = false;
        let mut frame = |events: Vec<egui::Event>| {
            vn_ui_test::step_events(&context, 320.0, 80.0, events, |ui| {
                let _ = ParameterSwitch::from_descriptor(descriptor, &mut on).show(ui);
            })
        };
        let _ = frame(Vec::new());
        let position = pos2(10.0, 12.0);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(Vec::new());
        assert!(on, "the switch toggled");
    }

    #[test]
    fn the_audio_views_expose_accessible_labels() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut attack = 100.0;
        let mut decay = 200.0;
        let mut sustain = 50.0;
        let mut release = 300.0;
        let mut steps = [0.0; 4];
        let held = [false; 128];
        let samples = [0.0; 8];
        let choice = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_WAVEFORM)
            .expect("waveform choice");
        let switch = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_SYNC)
            .expect("sync switch");
        let mut waveform = 0.0;
        let mut sync = false;
        let mut drawn = vn_ui_test::Drawn::default();
        for _ in 0..4 {
            drawn = vn_ui_test::step(&context, 640.0, 720.0, |ui| {
                let _ = Knob::new("Cutoff", &mut attack, 20.0, 20_000.0).show(ui);
                let _ = ParameterSelector::from_descriptor(choice, &mut waveform, "wave").show(ui);
                let _ = ParameterSwitch::from_descriptor(switch, &mut sync).show(ui);
                let _ = WaveView::from_signal(Waveform::Sawtooth).show(ui);
                let _ = FilterResponseView::new(1.0, 1.0, 1_000.0, 0.71, 48_000.0).show(ui);
                let _ = EnvelopeView::new(attack, decay, sustain, release).show(ui);
                let _ = LfoView::new(LfoWaveform::Sine).show(ui);
                let _ = ScopeView::new(&samples).show(ui);
                let _ = StepSequencerView::new(&steps).show(ui);
                let _ = VoiceMeter::new(2, 32, -6.0).show(ui);
                let _ = EnvelopeEditor::new(&mut attack, &mut decay, &mut sustain, &mut release).show(ui);
                let _ = StepSequencerEditor::new(&mut steps).show(ui);
                let _ = KeyboardView::new(&held).show(ui);
            });
        }
        for label in [
            "Cutoff:",
            "Waveform:",
            "Sync",
            "Waveform preview",
            "Filter response preview",
            "Envelope preview",
            "LFO preview",
            "Output scope",
            "Step sequencer pattern",
            "2 of 32 voices",
            "Envelope editor:",
            "Step sequencer:",
            "Keyboard:",
        ] {
            assert!(
                drawn.accessible.iter().any(|(_, text)| text.contains(label)),
                "missing accessible label containing {label:?}; captured: {:?}",
                drawn.accessible
            );
        }
    }

    #[test]
    fn every_wave_and_filter_view_paints_from_pure_previews() {
        let output = run(640.0, 520.0, |ui| {
            WaveView::from_signal(Waveform::Sawtooth).height(60.0).show(ui);
            WaveView::from_oscillator(OscWaveform::ThreePyramid, 50.0)
                .height(60.0)
                .show(ui);
            FilterResponseView::new(1.0, 1.0, 1_000.0, 0.71, 48_000.0)
                .height(80.0)
                .show(ui);
            EnvelopeView::new(5.0, 200.0, 70.0, 100.0).height(70.0).show(ui);
            LfoView::new(LfoWaveform::SampleAndHold).height(50.0).show(ui);
        });
        assert!(
            output.shapes.len() > 8,
            "the views painted: {}",
            output.shapes.len()
        );
        assert!(filter_response_db(100.0, 48_000.0, 1.0, 1.0, 1_000.0, 0.71) > -1.0);

        // The curve is the only mark in these plots: no filled path and no cutoff guide.
        let filled_paths = output
            .shapes
            .iter()
            .filter(
                |clipped| matches!(&clipped.shape, Shape::Path(path) if path.fill != Color32::TRANSPARENT),
            )
            .count();
        assert_eq!(filled_paths, 0, "the previews must not paint filled shadows");
    }

    #[test]
    fn the_envelope_editor_drags_a_handle_and_keeps_the_value_in_range() {
        let ctx = egui::Context::default();
        theme::install(&ctx, theme::Brand::CORE);
        theme::apply(&ctx, true);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 160.0));
        let editor_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 88.0));
        let mut attack = 100.0_f64;
        let mut decay = 200.0_f64;
        let mut sustain = 50.0_f64;
        let mut release = 300.0_f64;
        let mut frame = |events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(editor_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    let _ = EnvelopeEditor::new(&mut attack, &mut decay, &mut sustain, &mut release)
                        .height(88.0)
                        .show(&mut child);
                },
            );
            output.textures_delta.clear();
            output.shapes.len()
        };
        // With attack 100, decay 200 and release 300 ms the sustain handle sits near x = 320
        // and the sustain level at half height.
        let press = pos2(320.0, 44.0);
        // The widget must exist for one frame before egui can hit-test the press against it.
        assert!(frame(Vec::new()) > 8);
        assert!(
            frame(vec![egui::Event::PointerButton {
                pos: press,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]) > 8
        );
        assert!(frame(vec![egui::Event::PointerMoved(pos2(320.0, 8.0))]) > 8);
        assert!(sustain > 50.0, "the sustain drag changed it to {sustain}");
        assert!(sustain <= 100.0);
        assert_eq!(attack, 100.0);
        assert_eq!(decay, 200.0);
        assert_eq!(release, 300.0);
    }

    #[test]
    fn the_envelope_release_handle_changes_only_the_release_segment() {
        let ctx = egui::Context::default();
        theme::install(&ctx, theme::Brand::CORE);
        theme::apply(&ctx, true);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 160.0));
        let editor_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 88.0));
        let mut attack = 100.0_f64;
        let mut decay = 200.0_f64;
        let mut sustain = 50.0_f64;
        let mut release = 300.0_f64;
        let press = envelope_shape(editor_rect, attack, decay, sustain, release).handles[3];
        let mut frame = |events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(editor_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    let _ = EnvelopeEditor::new(&mut attack, &mut decay, &mut sustain, &mut release)
                        .height(88.0)
                        .show(&mut child);
                },
            );
            output.textures_delta.clear();
            output.shapes.len()
        };
        let _ = frame(Vec::new());
        let _ = frame(vec![egui::Event::PointerButton {
            pos: press,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerMoved(pos2(press.x - 40.0, press.y))]);
        assert!(
            release > 300.0,
            "dragging the release start left lengthens it: {release}"
        );
        assert_eq!(attack, 100.0);
        assert_eq!(decay, 200.0);
        assert_eq!(sustain, 50.0);
    }

    #[test]
    fn the_keyboard_paints_and_emits_note_events_for_a_press_and_release() {
        let ctx = egui::Context::default();
        theme::install(&ctx, theme::Brand::CORE);
        theme::apply(&ctx, true);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 160.0));
        let held = [false; 128];
        let key_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 80.0));
        let position = pos2(120.0, 20.0);
        let run = |ctx: &egui::Context, events: Vec<egui::Event>| {
            let mut released = Vec::new();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(key_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    released = KeyboardView::new(&held).height(80.0).show(&mut child);
                },
            );
            output.textures_delta.clear();
            (released, output.shapes.len())
        };
        let (events, shapes) = run(
            &ctx,
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(events.len(), 1, "one press, one note-on: {events:?}");
        assert!(matches!(events[0], KeyboardEvent::NoteOn { .. }));
        assert!(shapes > 20, "the keyboard painted: {shapes}");
        let (events, _) = run(
            &ctx,
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(events.len(), 1, "one release, one note-off: {events:?}");
        assert!(matches!(events[0], KeyboardEvent::NoteOff { .. }));
    }

    #[test]
    fn the_keyboard_emits_note_off_and_note_on_when_a_drag_changes_key() {
        let ctx = egui::Context::default();
        theme::install(&ctx, theme::Brand::CORE);
        theme::apply(&ctx, true);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 160.0));
        let held = [false; 128];
        let key_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 80.0));
        let press = pos2(125.7, 70.0);
        let drag = pos2(194.3, 70.0);
        let run = |ctx: &egui::Context, events: Vec<egui::Event>| {
            let mut released = Vec::new();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(key_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    released = KeyboardView::new(&held).height(80.0).show(&mut child);
                },
            );
            output.textures_delta.clear();
            released
        };
        let press_events = run(
            &ctx,
            vec![egui::Event::PointerButton {
                pos: press,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let KeyboardEvent::NoteOn { note: first, .. } = press_events[0] else {
            panic!("expected the press to send NoteOn: {press_events:?}");
        };
        let drag_events = run(&ctx, vec![egui::Event::PointerMoved(drag)]);
        assert_eq!(
            drag_events.len(),
            2,
            "a drag to another key closes the old note and opens the new one: {drag_events:?}"
        );
        assert!(matches!(
            drag_events[0],
            KeyboardEvent::NoteOff { note } if note == first
        ));
        let KeyboardEvent::NoteOn { note: second, .. } = drag_events[1] else {
            panic!("expected the drag to send NoteOn: {drag_events:?}");
        };
        assert_ne!(first, second);
        let release_events = run(
            &ctx,
            vec![egui::Event::PointerButton {
                pos: drag,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(release_events.len(), 1, "release sends one note-off");
        assert!(
            matches!(release_events[0], KeyboardEvent::NoteOff { note } if note == second),
            "release closes the dragged-to note: {release_events:?}"
        );
    }

    #[test]
    fn scope_steps_matrix_and_voice_meter_paint_without_data() {
        let samples = [0.0_f64, 0.25, -0.5, 1.0];
        let steps = [0.2_f64, 0.8, 0.5, 0.0];
        let mut editable = [0.2_f64, -0.4, 0.9, 0.0];
        let rows = [
            ModMatrixRow {
                source: "Velocity",
                destination: "Amp",
                depth: 1.0,
                highlighted: false,
            },
            ModMatrixRow {
                source: "LFO",
                destination: "Cutoff",
                depth: -0.35,
                highlighted: true,
            },
        ];
        let meters = [
            ModMeterRow {
                label: "Velocity",
                value: 0.8,
                highlighted: true,
            },
            ModMeterRow {
                label: "LFO 1",
                value: -0.4,
                highlighted: false,
            },
        ];
        let output = run(640.0, 420.0, |ui| {
            ScopeView::new(&samples).height(60.0).show(ui);
            StepSequencerView::new(&steps).playhead(1).height(60.0).show(ui);
            assert!(
                !StepSequencerEditor::new(&mut editable)
                    .playhead(2)
                    .height(60.0)
                    .show(ui)
            );
            ModMatrixView::new(&rows).show(ui);
            ModMeterView::new(&meters).show(ui);
            VoiceMeter::new(2, 32, -6.0).show(ui);
        });
        assert!(
            output.shapes.len() > 20,
            "the views painted: {}",
            output.shapes.len()
        );

        let empty = run(320.0, 200.0, |ui| {
            ScopeView::new(&[]).show(ui);
            StepSequencerView::new(&[]).show(ui);
            let mut no_steps: [f64; 0] = [];
            assert!(!StepSequencerEditor::new(&mut no_steps).show(ui));
            ModMatrixView::new(&[]).show(ui);
            ModMeterView::new(&[]).show(ui);
            VoiceMeter::new(0, 1, f64::NAN).show(ui);
        });
        assert!(
            empty.shapes.len() > 8,
            "the empty states painted: {}",
            empty.shapes.len()
        );
    }

    #[test]
    fn the_bare_scope_paints_a_centre_line_without_its_own_card() {
        let bare = run(200.0, 40.0, |ui| {
            ScopeView::new(&[]).bare().height(36.0).show(ui);
        });
        let bare_shapes = bare.shapes.len();
        let framed = run(200.0, 40.0, |ui| {
            ScopeView::new(&[]).height(36.0).show(ui);
        });
        assert!(
            bare_shapes >= 1 && bare_shapes < framed.shapes.len(),
            "the bare scope keeps only the centre line: {bare_shapes} vs {}",
            framed.shapes.len()
        );
    }

    #[test]
    fn the_small_amber_knob_is_the_second_knob_type_and_keeps_the_same_contract() {
        let mut value = 0.25_f64;
        let output = run(220.0, 180.0, |ui| {
            assert!(
                !Knob::new("Amount", &mut value, 0.0, 1.0)
                    .small()
                    .amber()
                    .default_value(0.5)
                    .show(ui)
            );
        });
        assert_eq!(value, 0.25);
        assert!(
            output.shapes.len() > 4,
            "the amber knob painted: {}",
            output.shapes.len()
        );
    }

    #[test]
    fn the_level_bar_binds_its_descriptor_and_paints_from_the_value() {
        let descriptor = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_LEVEL)
            .expect("the oscillator level descriptor");
        let mut value = 40.0_f64;
        let output = run(160.0, 160.0, |ui| {
            assert!(
                !LevelBar::from_descriptor(descriptor, &mut value)
                    .label("OSC1")
                    .show(ui)
            );
        });
        assert_eq!(value, 40.0);
        assert!(
            output.shapes.len() > 2,
            "the level bar painted: {}",
            output.shapes.len()
        );
    }

    #[test]
    fn the_envelope_handles_show_a_grab_cursor() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut attack = 100.0_f64;
        let mut decay = 100.0_f64;
        let mut sustain = 50.0_f64;
        let mut release = 100.0_f64;
        let mut frame = |events: Vec<egui::Event>| {
            let drawn = vn_ui_test::step_events(&context, 320.0, 120.0, events, |ui| {
                let _ = EnvelopeEditor::new(&mut attack, &mut decay, &mut sustain, &mut release)
                    .height(80.0)
                    .show(ui);
            });
            drawn
                .output
                .expect("the frame output")
                .platform_output
                .cursor_icon
        };
        let _ = frame(Vec::new());
        let horizontal = frame(vec![egui::Event::PointerMoved(pos2(74.0, 8.0))]);
        assert_eq!(horizontal, CursorIcon::Grab);
        let vertical = frame(vec![egui::Event::PointerMoved(pos2(187.0, 40.0))]);
        assert_eq!(vertical, CursorIcon::Grab);
    }

    #[test]
    fn the_step_editor_shows_a_vertical_resize_cursor() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut steps = [0.25_f64; 8];
        let mut frame = |events: Vec<egui::Event>| {
            let drawn = vn_ui_test::step_events(&context, 320.0, 120.0, events, |ui| {
                let _ = StepSequencerEditor::new(&mut steps).height(80.0).show(ui);
            });
            drawn
                .output
                .expect("the frame output")
                .platform_output
                .cursor_icon
        };
        let _ = frame(Vec::new());
        assert_eq!(
            frame(vec![egui::Event::PointerMoved(pos2(40.0, 40.0))]),
            CursorIcon::ResizeVertical
        );
    }

    #[test]
    fn the_xy_pad_clamps_bad_axes_and_drags_with_the_vertical_axis_inverted() {
        let mut x = f64::NAN;
        let mut y = f64::INFINITY;
        let output = run(180.0, 180.0, |ui| {
            assert!(!XyPad::new("Vowel XY", &mut x, &mut y).size(100.0).show(ui));
        });
        assert_eq!((x, y), (0.5, 0.5));
        assert!(
            output.shapes.len() > 8,
            "the pad painted: {}",
            output.shapes.len()
        );

        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut x = 0.2;
        let mut y = 0.8;
        {
            let mut frame = |events: Vec<egui::Event>| {
                let _ = vn_ui_test::step_events_with_modifiers(
                    &context,
                    180.0,
                    180.0,
                    egui::Modifiers::NONE,
                    events,
                    |ui| {
                        let _ = XyPad::new("Vowel XY", &mut x, &mut y).size(100.0).show(ui);
                    },
                );
            };
            frame(Vec::new());
            frame(vec![egui::Event::PointerButton {
                pos: pos2(50.0, 50.0),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]);
            frame(vec![egui::Event::PointerMoved(pos2(99.0, 99.0))]);
            frame(vec![egui::Event::PointerButton {
                pos: pos2(99.0, 99.0),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert!(x > 0.9, "the drag moved x: {x}");
        assert!(y < 0.1, "the drag moved y down: {y}");
    }

    #[test]
    fn the_formant_view_and_destination_overlay_paint_their_contracts() {
        let drawn = vn_ui_test::draw(420.0, 380.0, |ui| {
            let mut pad_x = 0.5;
            let mut pad_y = 0.5;
            XyPad::new("Vowel XY", &mut pad_x, &mut pad_y).show(ui);
            FormantResponseView::new(0.5, 0.5, FormantTuning::default(), 48_000.0).show(ui);
            let rows = [
                ModulationOverlayRow {
                    source: "Velocity",
                    depth: 1.0,
                },
                ModulationOverlayRow {
                    source: "LFO 1",
                    depth: -0.4,
                },
                ModulationOverlayRow {
                    source: "Timbre",
                    depth: f64::NAN,
                },
            ];
            ModulationOverlay::new("Cutoff", &rows).show(ui);
            let none: [ModulationOverlayRow<'_>; 0] = [];
            ModulationOverlay::new("Amp gain", &none).show(ui);
        });
        assert!(drawn.contains("Destination overlay · Cutoff"));
        assert!(drawn.contains("Velocity"));
        assert!(drawn.contains("-0.40"));
        assert!(drawn.contains("No routes reach this destination."));
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(role, label)| *role == egui::Role::Image && label == "Formant response preview"),
            "the response view is accessible: {:?}",
            drawn.accessible
        );
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(role, label)| *role == egui::Role::Image && label == "Destination overlay for Cutoff"),
            "the destination overlay is accessible: {:?}",
            drawn.accessible
        );
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(role, label)| *role == egui::Role::Slider && label.starts_with("Vowel XY")),
            "the pad reports its role and label: {:?}",
            drawn.accessible
        );
    }

    #[test]
    fn a_tight_knob_shrinks_its_margins_before_it_exceeds_the_slot() {
        let mut value = 50.0_f64;
        let mut used = Rect::NOTHING;
        let output = run(160.0, 140.0, |ui| {
            let result = ui.allocate_ui_with_layout(
                Vec2::new(44.0, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(44.0);
                    let changed = Knob::new("Cutoff", &mut value, 0.0, 100.0).show(ui);
                    assert!(!changed);
                    ui.min_rect()
                },
            );
            used = result.inner;
        });
        assert!(
            used.width() <= 44.5,
            "the compact knob stays inside its slot: {used:?}"
        );
        assert!(
            used.height() >= 24.0,
            "the compact knob keeps a 24 px hit target: {used:?}"
        );
        assert!(output.shapes.len() > 4, "the compact knob painted");
    }

    #[test]
    fn a_modulation_destination_keeps_its_accessible_label_and_reports_the_depth() {
        let mut value = 1200.0_f64;
        let drawn = vn_ui_test::draw(220.0, 140.0, |ui| {
            let _ = Knob::new("Cutoff", &mut value, 20.0, 20_000.0)
                .modulation(Some(-0.4))
                .show(ui);
        });
        assert_eq!(value, 1200.0, "a highlight paints and never changes the value");
        assert!(
            drawn.accessible.iter().any(|(role, label)| {
                *role == egui::Role::Slider
                    && label.starts_with("Cutoff")
                    && label.contains("modulated -0.40")
            }),
            "the highlight keeps the label and exposes its depth: {:?}",
            drawn.accessible
        );
    }

    #[test]
    fn the_text_slider_binds_its_descriptor_drags_and_clamps_non_finite_values() {
        let descriptor = vn_audio::OSC_PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::OSC_UNISON)
            .expect("the unison descriptor");
        let mut bad = f64::NAN;
        let drawn = vn_ui_test::draw(220.0, 80.0, |ui| {
            let changed = TextSlider::from_descriptor(descriptor, &mut bad)
                .width(160.0)
                .show(ui);
            assert!(!changed, "no gesture, no change");
        });
        assert_eq!(bad, descriptor.default, "a non-finite value reads as the default");
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(role, label)| *role == egui::Role::Slider && label.starts_with("Unison")),
            "the text slider exposes its descriptor name: {:?}",
            drawn.accessible
        );
        assert!(drawn.contains("Unison"));

        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut value = 1.0_f64;
        {
            let mut frame = |events: Vec<egui::Event>| {
                let _ = vn_ui_test::step_events(&context, 240.0, 80.0, events, |ui| {
                    let _ = TextSlider::from_descriptor(descriptor, &mut value)
                        .width(160.0)
                        .show(ui);
                });
            };
            frame(Vec::new());
            let at = pos2(150.0, 23.0);
            frame(vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]);
            frame(vec![egui::Event::PointerMoved(at)]);
            frame(vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert!(value > 1.0, "the drag moved the text slider: {value}");
    }

    #[test]
    fn the_modulation_slider_is_a_signed_strip_with_keyboard_and_pointer_parity() {
        let descriptor = vn_audio::MODULATION_PARAMETERS
            .first()
            .expect("the first route-depth descriptor");
        let mut bad = f64::NAN;
        let drawn = vn_ui_test::draw(240.0, 80.0, |ui| {
            let _ = ModulationSlider::from_descriptor(descriptor, &mut bad)
                .label("Depth")
                .show(ui);
        });
        assert_eq!(bad, 0.0, "a non-finite route depth reads as zero");
        assert!(drawn.contains("Depth"));
        assert!(drawn.contains("+0.00"));
        assert!(
            drawn
                .accessible
                .iter()
                .any(|(role, label)| *role == egui::Role::Slider && label.starts_with("Row 1 depth")),
            "the strip exposes the descriptor role and label: {:?}",
            drawn.accessible
        );

        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let mut value = 0.0_f64;
        {
            let mut frame = |events: Vec<egui::Event>| {
                let _ = vn_ui_test::step_events(&context, 240.0, 80.0, events, |ui| {
                    let _ = ModulationSlider::from_descriptor(descriptor, &mut value)
                        .label("Depth")
                        .width(160.0)
                        .show(ui);
                });
            };
            frame(Vec::new());
            let at = pos2(20.0, 18.0);
            frame(vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }]);
            frame(vec![egui::Event::PointerMoved(at)]);
            frame(vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        assert!(
            value < 0.0,
            "clicking left of centre sets a negative depth: {value}"
        );
    }

    #[test]
    fn a_knob_modulation_menu_queues_connect_and_disconnect() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let descriptor = vn_audio::Filter::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::CUTOFF)
            .expect("the cutoff descriptor");
        let mut value = 500.0_f64;
        let mut frame = |events: Vec<egui::Event>, connected: bool| {
            vn_ui_test::step_events(&context, 240.0, 160.0, events, |ui| {
                let menu = ModulationMenu::new(
                    ModulationTarget::Cutoff,
                    Some("LFO 1"),
                    connected,
                    usize::from(connected),
                    true,
                );
                let _ = Knob::from_descriptor(descriptor, &mut value)
                    .modulation_menu(menu)
                    .show(ui);
            })
        };
        let _ = frame(Vec::new(), false);
        let position = pos2(30.0, 25.0);
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            false,
        );
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Secondary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            false,
        );
        let drawn = frame(Vec::new(), false);
        let item = drawn
            .rect_of("Connect LFO 1 to Cutoff")
            .expect("the context menu offers the connection");
        let position = item.center();
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            false,
        );
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            false,
        );
        let _ = frame(Vec::new(), false);
        assert_eq!(
            take_modulation_menu_actions(&context),
            vec![ModulationMenuAction::Connect {
                target: ModulationTarget::Cutoff,
                source: "LFO 1".to_owned(),
            }]
        );

        let _ = frame(Vec::new(), true);
        let knob = pos2(30.0, 25.0);
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: knob,
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            true,
        );
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: knob,
                button: egui::PointerButton::Secondary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            true,
        );
        let drawn = frame(Vec::new(), true);
        let item = drawn
            .rect_of("Disconnect LFO 1 from Cutoff")
            .expect("the context menu offers the removal");
        let position = item.center();
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            true,
        );
        let _ = frame(
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            true,
        );
        let _ = frame(Vec::new(), true);
        assert_eq!(
            take_modulation_menu_actions(&context),
            vec![ModulationMenuAction::Disconnect {
                target: ModulationTarget::Cutoff,
                source: "LFO 1".to_owned(),
            }]
        );
    }

    #[test]
    fn a_knob_modulation_drag_adjusts_depth_instead_of_value() {
        let context = egui::Context::default();
        theme::install(&context, theme::Brand::CORE);
        theme::apply(&context, true);
        let descriptor = vn_audio::Filter::PARAMETERS
            .iter()
            .find(|parameter| parameter.id == vn_audio::CUTOFF)
            .expect("the cutoff descriptor");
        let mut value = 500.0_f64;
        let mut frame = |events: Vec<egui::Event>| {
            vn_ui_test::step_events(&context, 240.0, 160.0, events, |ui| {
                let menu = ModulationMenu::new(ModulationTarget::Cutoff, Some("LFO 1"), true, 1, true);
                let _ = Knob::from_descriptor(descriptor, &mut value)
                    .modulation_menu(menu)
                    .show(ui);
            })
        };
        let _ = frame(Vec::new());
        let center = pos2(30.0, 28.0);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: center,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        let _ = frame(vec![egui::Event::PointerMoved(pos2(center.x, center.y - 20.0))]);
        let _ = frame(vec![egui::Event::PointerButton {
            pos: pos2(center.x, center.y - 20.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        let actions = take_modulation_menu_actions(&context);
        assert!(
            actions.iter().any(|action| matches!(
                action,
                ModulationMenuAction::Adjust {
                    target: ModulationTarget::Cutoff,
                    source,
                    delta,
                } if source == "LFO 1" && *delta > 0.0
            )),
            "the drag queues a positive depth adjustment: {actions:?}"
        );
        assert_eq!(value, 500.0, "the knob's own value must not move");
    }

    #[test]
    fn the_formant_tuner_board_keeps_all_four_bands_descriptor_bound() {
        let mut tune = [0.0_f64; FORMANT_BAND_COUNT];
        let mut resonance = [100.0_f64; FORMANT_BAND_COUNT];
        let mut level = [0.0_f64; FORMANT_BAND_COUNT];
        let drawn = vn_ui_test::draw(520.0, 360.0, |ui| {
            let _ = FormantTuner::new(&mut tune, &mut resonance, &mut level).show(ui);
        });
        for band in 1..=FORMANT_BAND_COUNT {
            for control in ["tune", "resonance", "level"] {
                let expected = format!("Band {band} {control}");
                assert!(
                    drawn
                        .accessible
                        .iter()
                        .any(|(role, label)| { *role == egui::Role::Slider && label.starts_with(&expected) }),
                    "missing {expected:?}: {:?}",
                    drawn.accessible
                );
            }
        }
        assert!(
            drawn
                .accessible
                .iter()
                .filter(|(role, label)| *role == egui::Role::Slider && label.starts_with("Band "))
                .count()
                == FORMANT_BAND_COUNT * 3,
            "every band control is an accessible slider: {:?}",
            drawn.accessible
        );
    }
}
