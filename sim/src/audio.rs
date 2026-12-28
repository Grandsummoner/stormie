//! Playing what the engine makes.

use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, Stream, StreamConfig};

use crate::machine::Machine;

/// Plays until the returned stream is dropped.
pub fn start(machine: Arc<Mutex<Machine>>) -> Result<Stream, String> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("no output device")?;
    let config = StreamConfig {
        channels: 2,
        sample_rate: 48_000,
        buffer_size: BufferSize::Default,
    };
    let stream = device
        .build_output_stream(
            config,
            move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                let Ok(mut machine) = machine.lock() else {
                    out.fill(0.0);
                    return;
                };
                for frame in out.as_chunks_mut::<2>().0 {
                    *frame = machine.next();
                }
            },
            |error| eprintln!("sound: {error}"),
            None,
        )
        .map_err(|error| error.to_string())?;
    stream.play().map_err(|error| error.to_string())?;
    Ok(stream)
}
