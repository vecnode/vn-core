//! Print the host's output and input devices from a worker-style thread. Useful when a machine
//! has several audio endpoints.

use std::sync::mpsc;
use std::thread;

fn main() {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = vn_audio_io::output_devices()
            .and_then(|outputs| vn_audio_io::input_devices().map(|inputs| (outputs, inputs)));
        let _ = tx.send(result);
    });
    match rx.recv() {
        Ok(Ok((outputs, inputs))) => {
            println!("outputs:");
            for device in outputs {
                print_device(&device);
            }
            println!("inputs:");
            for device in inputs {
                print_device(&device);
            }
        }
        Ok(Err(error)) => eprintln!("{error}"),
        Err(error) => eprintln!("worker failed: {error}"),
    }
}

fn print_device(device: &vn_audio_io::DeviceInfo) {
    println!(
        "{} id={:?} driver={:?} default={} input={} output={}",
        device.name,
        device.id,
        device.driver,
        device.is_default,
        device.supports_input,
        device.supports_output
    );
}
