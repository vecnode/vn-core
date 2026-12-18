//! Graph construction and offline rendering: the test-signal and Synth graph plans, the
//! offline WAV renderer and the helpers used to convert parameter defaults.

use std::io::Cursor;

use vn_audio::{
    ChannelStrip, DcBlocker, Engine, EngineBuilder, Envelope, FREQUENCY, Filter, GAIN_DB, Gain, GraphPlan,
    MASTER_GAIN_DB, MAX_SHARED_LFOS, Mixer, ModulationRoute, NodeId, NodeKey, PAN, ParameterDescriptor,
    ParameterId, ParameterScale, ParameterTarget, ScheduledEvent, Signal, Sine, Source, VoiceAllocator,
    VoiceAtlas, VoiceBuilder, VoiceGraph, WAVEFORM, Waveform,
};
use vn_audio_file::{AudioSpec, Limits, SampleFormat, WavEncoder};

use super::model::*;
use super::state::AudioUi;

/// Parse hexadecimal MIDI bytes split by spaces, commas or semicolons.
pub(crate) fn parse_midi_hex(text: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    for token in
        text.split(|character: char| character.is_whitespace() || character == ',' || character == ';')
    {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let digits = token
            .strip_prefix("0x")
            .or_else(|| token.strip_prefix("0X"))
            .unwrap_or(token);
        if digits.is_empty() || digits.len() % 2 != 0 {
            return Err(format!("{:?} is not a pair of hexadecimal digits", token));
        }
        for pair in digits.as_bytes().chunks(2) {
            let pair = std::str::from_utf8(pair).map_err(|_| "MIDI bytes must be ASCII".to_owned())?;
            let byte = u8::from_str_radix(pair, 16).map_err(|_| format!("{:?} is not hexadecimal", pair))?;
            bytes.push(byte);
        }
    }
    Ok(bytes)
}

/// The next absolute frame on a period grid at or after `frame`.
///
/// Returns `frame` when the period is invalid, so a stopped clock never produces a far-future
/// reset by accident.
pub(crate) fn next_grid_frame(frame: u64, sample_rate: f64, hz: f64) -> u64 {
    if !sample_rate.is_finite() || sample_rate <= 0.0 || !hz.is_finite() || hz <= 0.0 {
        return frame;
    }
    let period = sample_rate / hz;
    if !period.is_finite() || period <= 0.0 {
        return frame;
    }
    let next = (frame as f64 / period).ceil() * period;
    if next.is_finite() && next >= 0.0 {
        next.round() as u64
    } else {
        frame
    }
}

pub(crate) fn default_of(parameters: &'static [ParameterDescriptor], id: ParameterId) -> f64 {
    parameters
        .iter()
        .find(|parameter| parameter.id == id)
        .map_or(0.0, |parameter| parameter.default)
}

/// A normalized controller value mapped through the target's own range and scale.
pub(crate) fn midi_scaled(
    parameters: &'static [ParameterDescriptor],
    id: ParameterId,
    normalized: f64,
) -> f64 {
    let Some(parameter) = parameters.iter().find(|parameter| parameter.id == id) else {
        return normalized;
    };
    let n = normalized.clamp(0.0, 1.0);
    if parameter.scale == ParameterScale::Logarithmic && parameter.min > 0.0 && parameter.max > parameter.min
    {
        parameter.min * (parameter.max / parameter.min).powf(n)
    } else {
        parameter.min + (parameter.max - parameter.min) * n
    }
}

pub(crate) fn connect_stereo(
    builder: &mut EngineBuilder,
    target: NodeId,
    source: NodeId,
) -> Result<(), String> {
    for channel in 0..2 {
        builder
            .connect(target, channel, Source::node(source, channel))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Build the stereo test-signal graph for `sample_rate` with the reference filter settings.
pub fn test_signal_engine(sample_rate: u32) -> Result<Engine, String> {
    let plan = test_signal_plan(sample_rate, FilterSettings::default())?;
    Ok(Engine::new(plan))
}

/// Build the stereo test-signal graph for `sample_rate` and one filter node.
///
/// Source A and source B each pass through an ADSR voice and a gain/pan strip, are summed by
/// the mixer, then pass the DC blocker and the master filter. The two voice gates start
/// closed, so the device opens silent; the page opens the gates with its signal control. All
/// other controls start at the value their parameter descriptor declares.
///
/// # Errors
///
/// The graph builder refuses an invalid rate or a channel budget it cannot carry; the message
/// is for the window's notice, not for a log in the callback.
pub fn test_signal_plan(sample_rate: u32, filter: FilterSettings) -> Result<GraphPlan, String> {
    let mut builder = EngineBuilder::new(f64::from(sample_rate), MAX_BLOCK_FRAMES, 0, 2)
        .map_err(|error| error.to_string())?;

    let frequency = default_of(Signal::PARAMETERS, FREQUENCY);
    let waveform = Waveform::from_code(default_of(Signal::PARAMETERS, WAVEFORM)).unwrap_or(Waveform::Sine);
    let signal_a = builder.add(SIGNAL_A_KEY, Box::new(Signal::new(2, frequency, waveform)));
    let signal_b = builder.add(SIGNAL_B_KEY, Box::new(Signal::new(2, frequency, waveform)));

    let envelope_a = builder.add(ENVELOPE_A_KEY, Box::new(Envelope::new(2)));
    let envelope_b = builder.add(ENVELOPE_B_KEY, Box::new(Envelope::new(2)));
    connect_stereo(&mut builder, envelope_a, signal_a)?;
    connect_stereo(&mut builder, envelope_b, signal_b)?;

    let gain_db = default_of(ChannelStrip::PARAMETERS, GAIN_DB);
    let pan = default_of(ChannelStrip::PARAMETERS, PAN);
    let strip_a = builder.add(STRIP_A_KEY, Box::new(ChannelStrip::new(gain_db, pan)));
    let strip_b = builder.add(STRIP_B_KEY, Box::new(ChannelStrip::new(gain_db, pan)));
    connect_stereo(&mut builder, strip_a, envelope_a)?;
    connect_stereo(&mut builder, strip_b, envelope_b)?;

    let mixer = builder.add(
        MIXER_KEY,
        Box::new(Mixer::new(2, default_of(Mixer::PARAMETERS, MASTER_GAIN_DB))),
    );
    for (input, (node, channel)) in [(strip_a, 0), (strip_a, 1), (strip_b, 0), (strip_b, 1)]
        .into_iter()
        .enumerate()
    {
        builder
            .connect(mixer, input, Source::node(node, channel))
            .map_err(|error| error.to_string())?;
    }

    let dc = builder.add(DC_KEY, Box::new(DcBlocker::new(2)));
    connect_stereo(&mut builder, dc, mixer)?;
    let filter = builder.add(
        filter.node,
        Box::new(
            Filter::new(2)
                .with_type(filter.filter_type)
                .with_form(filter.form)
                .with_cutoff(filter.cutoff)
                .with_q(filter.q)
                .with_blend(filter.blend)
                .with_shelf_gain(filter.shelf_gain),
        ),
    );
    connect_stereo(&mut builder, filter, dc)?;

    for channel in 0..2 {
        builder
            .connect_output(channel, Source::node(filter, channel))
            .map_err(|error| error.to_string())?;
    }
    builder.build_plan().map_err(|error| error.to_string())
}

/// Build the demo's polyphonic Synth graph for `sample_rate`.
///
/// The default voice template gives every voice its own voice signal, velocity matrix,
/// oscillator stack, three envelopes, filter, velocity gain and channel strip. Two shared
/// mono LFOs, one per-voice LFO and the envelope sources feed the matrix; the shared mixer and
/// DC blocker close the graph. The plan is prepared here, off the audio thread.
///
/// # Errors
///
/// Returns the graph builder's typed refusal as a message for the page's notice.
pub fn synth_graph(sample_rate: u32) -> Result<VoiceGraph, String> {
    let routes = default_synth_routes()
        .iter()
        .map(SynthRoute::engine_route)
        .collect::<Result<Vec<_>, _>>()?;
    synth_graph_with_routes(sample_rate, &routes)
}

/// Build the Synth graph for an explicit route list.
///
/// The route list fixes the matrix source and target wires and the initial depths. A route set
/// change prepares a new plan; the caller installs it at a block boundary.
///
/// # Errors
///
/// Returns a route or graph refusal as a user-facing message.
pub fn synth_graph_with_routes(sample_rate: u32, routes: &[ModulationRoute]) -> Result<VoiceGraph, String> {
    VoiceBuilder::new(SYNTH_VOICES, f64::from(sample_rate), MAX_BLOCK_FRAMES)
        .with_shared_lfo_count(SYNTH_SHARED_LFOS.min(MAX_SHARED_LFOS))
        .with_filter_envelope(true)
        .with_mod_envelope(true)
        .with_poly_lfo(true)
        .with_envelope_time_modulation(true)
        .with_effects(true)
        .with_step_sequencer(true)
        .with_arpeggiator(true)
        .with_modulation_readback(true)
        .with_voice_trace(true)
        .build_routed(routes)
        .map_err(|error| error.to_string())
}

/// The stable addresses of the default Synth graph, without keeping a prepared plan.
///
/// The keys do not depend on the sample rate, so the page can hold the layout before a stream
/// opens and still address the same nodes once it does.
///
/// # Errors
///
/// Returns the graph builder's typed refusal as a message.
pub fn synth_layout(sample_rate: u32) -> Result<VoiceAtlas, String> {
    synth_graph(sample_rate).map(|graph| graph.atlas)
}

/// Sample rate used by an offline WAV export.
pub const RENDER_SAMPLE_RATE: u32 = 48_000;

/// The note held by a patch export: middle C.
pub(crate) const RENDER_NOTE: u8 = 60;

/// The velocity of the export note.
pub(crate) const RENDER_VELOCITY: f64 = 0.8;

/// How long the export note is held.
pub const RENDER_HOLD_MS: u32 = 1_500;

/// The tail rendered after the export note is released.
pub const RENDER_TAIL_MS: u32 = 2_000;

/// Frames of fade at the edge of the bare test tone, so the file boundary is silent.
pub(crate) const TEST_TONE_FADE_FRAMES: usize = 240;

/// Render the current Synth patch to a stereo 24-bit WAV.
///
/// The render uses the same prepared plan, parameter targets and note events the live page
/// uses, just through [`Engine::render_offline`]. It holds C4 for 1.5 s and keeps a 2 s tail;
/// it never opens an output device, so it is deterministic and suitable for comparing a
/// vn-core render with the same patch played in Helm.
///
/// # Errors
///
/// Returns a route, graph or codec refusal as a sentence for the page's notice.
pub fn render_patch_wav(patch: &SynthPatch) -> Result<Vec<u8>, String> {
    let routes = patch.engine_routes()?;
    let graph = synth_graph_with_routes(RENDER_SAMPLE_RATE, &routes)?;
    let atlas = graph.atlas.clone();
    let mut audio = AudioUi {
        sample_rate: RENDER_SAMPLE_RATE,
        ..AudioUi::default()
    };
    audio.apply_synth_patch(patch)?;
    audio.synth.layout = Some(atlas.clone());
    let targets = audio.synth_parameter_targets();

    let mut allocator = VoiceAllocator::new(SYNTH_VOICES);
    let polyphony = patch.polyphony.round().clamp(1.0, SYNTH_VOICES as f64) as usize;
    allocator.set_polyphony(polyphony);
    let assignment = allocator.note_on(RENDER_NOTE, RENDER_VELOCITY);
    let mut events = Vec::new();
    events.extend_from_slice(atlas.note_on(assignment, 0).as_slice());
    let hold_frames = u64::from(RENDER_SAMPLE_RATE) * u64::from(RENDER_HOLD_MS) / 1_000;
    if let Some(release) = allocator.note_off(RENDER_NOTE) {
        events.extend_from_slice(atlas.note_off(release, hold_frames).as_slice());
    }

    let mut engine = Engine::new(graph.plan);
    let total_frames = u64::from(RENDER_SAMPLE_RATE) * u64::from(RENDER_HOLD_MS + RENDER_TAIL_MS) / 1_000;
    let (left, right) = render_channels(&mut engine, &events, &targets, total_frames)?;
    encode_wav(&left, &right)
}

/// Render a 440 Hz sine through a prepared engine: the known reference for A/B listening.
///
/// The tone is two seconds long, which is 880 whole cycles at 440 Hz. It goes through the same
/// engine block path as the Synth graph, so it exercises the vn-core render path without any
/// patch or modulation. A short fade at each edge keeps the file itself from clicking. Use the
/// same tone in Helm to separate a device or driver problem from a Synth-graph problem.
///
/// # Errors
///
/// Returns a graph or codec refusal as a sentence for the page's notice.
pub fn render_test_tone_wav() -> Result<Vec<u8>, String> {
    let mut builder = EngineBuilder::new(f64::from(RENDER_SAMPLE_RATE), MAX_BLOCK_FRAMES, 0, 2)
        .map_err(|error| error.to_string())?;
    let tone = builder.add(NodeKey::new(1), Box::new(Sine::new(2, 440.0)));
    let gain = builder.add(NodeKey::new(2), Box::new(Gain::new(2, 0.25)));
    for channel in 0..2 {
        builder
            .connect(gain, channel, Source::node(tone, channel))
            .map_err(|error| error.to_string())?;
        builder
            .connect_output(channel, Source::node(gain, channel))
            .map_err(|error| error.to_string())?;
    }
    let mut engine = builder.build().map_err(|error| error.to_string())?;
    let frames = u64::from(RENDER_SAMPLE_RATE) * 2;
    let (mut left, mut right) = render_channels(&mut engine, &[], &[], frames)?;
    let fade = TEST_TONE_FADE_FRAMES.min(left.len() / 2);
    let last = left.len().saturating_sub(1);
    for index in 0..fade {
        let scale = index as f64 / fade as f64;
        left[index] *= scale;
        left[last - index] *= scale;
        right[index] *= scale;
        right[last - index] *= scale;
    }
    encode_wav(&left, &right)
}

pub(crate) fn render_channels(
    engine: &mut Engine,
    events: &[ScheduledEvent],
    targets: &[ParameterTarget],
    total_frames: u64,
) -> Result<(Vec<f64>, Vec<f64>), String> {
    let block_frames = MAX_BLOCK_FRAMES.min(engine.max_block_frames());
    let total = usize::try_from(total_frames).map_err(|_| "the render is too long".to_owned())?;
    let mut left = vec![0.0_f64; total];
    let mut right = vec![0.0_f64; total];
    let mut block_left = vec![0.0_f64; block_frames];
    let mut block_right = vec![0.0_f64; block_frames];
    let mut rendered = 0usize;
    let mut first = true;
    while rendered < total {
        let frames = (total - rendered).min(block_frames);
        let mut outputs: [&mut [f64]; 2] = [&mut block_left[..frames], &mut block_right[..frames]];
        engine
            .render_offline(
                &[],
                &mut outputs,
                frames,
                if first { events } else { &[] },
                if first { targets } else { &[] },
            )
            .map_err(|error| error.to_string())?;
        left[rendered..rendered + frames].copy_from_slice(&block_left[..frames]);
        right[rendered..rendered + frames].copy_from_slice(&block_right[..frames]);
        rendered += frames;
        first = false;
    }
    Ok((left, right))
}

pub(crate) fn encode_wav(left: &[f64], right: &[f64]) -> Result<Vec<u8>, String> {
    let spec =
        AudioSpec::new(RENDER_SAMPLE_RATE, 2, SampleFormat::Pcm24).map_err(|error| error.to_string())?;
    let mut cursor = Cursor::new(Vec::new());
    let mut encoder =
        WavEncoder::new(&mut cursor, spec, Limits::default()).map_err(|error| error.to_string())?;
    const CHUNK: usize = 4_096;
    let mut start = 0usize;
    while start < left.len() {
        let frames = (left.len() - start).min(CHUNK);
        let end = start + frames;
        encoder
            .write_planar(&[&left[start..end], &right[start..end]], frames)
            .map_err(|error| error.to_string())?;
        start = end;
    }
    encoder.finalize().map_err(|error| error.to_string())?;
    Ok(cursor.into_inner())
}
