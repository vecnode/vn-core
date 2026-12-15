//! Print the host's output devices from a worker-style thread. Useful when a machine has
//! several audio endpoints.

use std::sync::mpsc;
use std::thread;

fn main() {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = vn_audio_io::output_devices();
        let _ = tx.send(result);
    });
    match rx.recv() {
        Ok(Ok(devices)) => {
            for device in devices {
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
        }
        Ok(Err(error)) => eprintln!("{error}"),
        Err(error) => eprintln!("worker failed: {error}"),
    }
}
