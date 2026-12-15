//! The live file source/sink render paths allocate nothing. This is a separate test binary
//! because it installs the allocator guard for its own process only.
#![cfg(feature = "live")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use assert_no_alloc::assert_no_alloc;
use vn_audio::{EngineBuilder, InputBlock, NodeKey, OutputBlock, Sine, Source};
use vn_audio_file::{FileSink, FileSource};

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

#[test]
fn live_file_source_and_sink_allocate_nothing_on_the_render_path() {
    let (source, mut source_handle) = FileSource::new(2, 64).unwrap();
    let mut builder = EngineBuilder::new(48_000.0, 4, 0, 2).unwrap();
    let node = builder.add(NodeKey::new(1), Box::new(source));
    builder.connect_output(0, Source::node(node, 0)).unwrap();
    builder.connect_output(1, Source::node(node, 1)).unwrap();
    let mut source_engine = builder.build().unwrap();
    let left: Vec<f64> = (0..4).map(|n| n as f64 / 8.0).collect();
    let right: Vec<f64> = (0..4).map(|n| -n as f64 / 8.0).collect();
    assert_eq!(source_handle.push_planar(&[&left, &right], 4).unwrap(), 4);
    let mut source_flat = [0.0; 8];
    assert_no_alloc(|| {
        source_engine
            .process(
                InputBlock::empty(4),
                OutputBlock::new(&mut source_flat, 2, 4, 4),
                &[],
            )
            .unwrap();
    });
    let left_out = &source_flat[..4];
    let right_out = &source_flat[4..];
    assert_eq!(left_out, left.as_slice());
    assert_eq!(right_out, right.as_slice());

    let (sink, mut sink_handle) = FileSink::new(1, 64).unwrap();
    let mut builder = EngineBuilder::new(48_000.0, 4, 0, 1).unwrap();
    let sine = builder.add(
        NodeKey::new(1),
        Box::new(Sine::new(1, 440.0).with_smoothing_seconds(0.0)),
    );
    let sink_node = builder.add(NodeKey::new(2), Box::new(sink));
    builder.connect(sink_node, 0, Source::node(sine, 0)).unwrap();
    builder.connect_output(0, Source::node(sine, 0)).unwrap();
    let mut sink_engine = builder.build().unwrap();
    let mut output = [0.0; 4];
    assert_no_alloc(|| {
        sink_engine
            .process(InputBlock::empty(4), OutputBlock::new(&mut output, 1, 4, 4), &[])
            .unwrap();
    });
    let mut recorded = [0.0; 4];
    let mut recorded_refs: [&mut [f64]; 1] = [&mut recorded];
    assert_eq!(sink_handle.read_planar(&mut recorded_refs, 4).unwrap(), 4);
    assert_eq!(&recorded[..], &output[..]);
}
