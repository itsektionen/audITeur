use std::{
    env, sync::mpsc::{Receiver, TryRecvError, sync_channel}, time::SystemTime,
};

use cpal::{
    Device, SampleFormat, StreamConfig, SupportedBufferSize::{Range, Unknown}, SupportedStreamConfig, SupportedStreamConfigRange, traits::{DeviceTrait, HostTrait, StreamTrait},
};

use crate::{
    audio_chunk::{AudioChunk, AudioSample},
    audio_file::{self},
};

fn get_suitable_stream(config: &SupportedStreamConfigRange) -> Result<SupportedStreamConfig, &str> {
    if config.channels() != 2 {
        return Err("Only Stereo sound is supported");
    }
    match config.sample_format() {
        SampleFormat::I32 => {}
        _ => return Err("Unsupported sample format (needs I32"),
    };
    match config.buffer_size() {
        Range { min: _, max: _ } => {}
        Unknown => {
            return Err("Unknown Buffer size");
        }
    }
    let config = config.try_with_sample_rate(48000);
    match config {
        Some(conf) => Ok(conf),
        None => Err("Unsupported sample rate"),
    }
}

fn format_config_range(config: &SupportedStreamConfigRange) -> String {
    format!(
        "Sample rate: [{}-{}], channels: {}, format: {}, buffer_size: {}",
        config.min_sample_rate(),
        config.max_sample_rate(),
        config.channels(),
        config.sample_format(),
        match config.buffer_size() {
            Range { min, max } => {
                format!("min: {}, max: {}", min, max)
            }
            _ => {
                "unknown format".to_owned()
            }
        }
    )
}

struct AudioOutputter {
    sound_rx: Receiver<AudioChunk>,
    current_data: AudioChunk,
    current_sample: usize,
    config: StreamConfig,
}

impl AudioOutputter {
    pub fn new(sound_rx: Receiver<AudioChunk>, config: StreamConfig) -> Self {
        AudioOutputter {
            sound_rx,
            current_data: AudioChunk::new(1, 1, config.sample_rate),
            current_sample: 2,
            config,
        }
    }
    fn write_more_of_current_chunk(&mut self, dest_buffer: &mut [i32], sample_index: &mut usize) {
        if *sample_index >= dest_buffer.len() {
            return;
        }

        let mut channel: usize = 0;
        let src_buffer = self.current_data.get_sample_block();
        while *sample_index < dest_buffer.len() && self.current_sample < src_buffer[channel].len() {
            dest_buffer[*sample_index] = sample_to_i32(src_buffer[channel][self.current_sample]);
            *sample_index += 1;
            channel += 1;
            if channel >= src_buffer.len() {
                channel = 0;
                self.current_sample += 1;
            }
        }
    }

    fn fill_remaining_with_latest_data(&self, data: &mut [i32], starting_point: usize) {
        let mut current_sample = starting_point;
        while current_sample < data.len() {
            data[current_sample] = 0;
            current_sample += 1;
        }
    }

    fn is_at_end_of_chunk(&self) -> bool {
        self.current_sample >= self.current_data.sample_length()
    }

    fn try_get_next_chunk(&mut self) -> bool {
        let data = self.sound_rx.try_recv();

        match data {
            Ok(chunk) => {
                self.current_data = chunk;
                self.current_sample = 0;
            }
            Err(err) => match err {
                TryRecvError::Empty => {
                    return false;
                }
                TryRecvError::Disconnected => {
                    panic!("Sound tx disconnected")
                }
            },
        }
        true
    }

    fn write_output_data(&mut self, output_buffer: &mut [i32], _: &cpal::OutputCallbackInfo) {
        let mut output_sample = 0;
        while output_sample < output_buffer.len() {
            if self.is_at_end_of_chunk()
                && !self.try_get_next_chunk() {
                    self.fill_remaining_with_latest_data(output_buffer, output_sample);
                    return;
                }
            self.write_more_of_current_chunk(output_buffer, &mut output_sample);
        }
    }
}

fn print_device_info(device: &Device) {
    println!(
        "Audio device: {}, ID: \"{}\"",
        device
            .description()
            .expect("unable to get device description")
            .name(),
        device
            .id()
            .expect("Unable to get device id")
            )
}

pub fn run() {
    let device_id = env::var("AUDITEUR_OUTPUT_DEVICE_ID").unwrap_or("no_audio_device_specified".to_owned());
    println!("Target device id: \"{}\"", device_id);
    let host = cpal::default_host();
    let devices = host.devices().expect("Output devices");
    let mut selected_device: Option<Device> = None;
    for device in devices.into_iter() {
        print_device_info(&device);
        if device.id().expect("Unable to get device id").to_string() == device_id {
            selected_device = Some(device);
        }
    }
    let device = selected_device.expect("No audio device id matching AUDITEUR_OUTPUT_DEVICE_ID, please set AUDITEUR_OUTPUT_DEVICE_ID");
    let supported_config_range = device
        .supported_output_configs()
        .expect("Config query error");
    let mut stream_config = None;
    for supported_config in supported_config_range.clone() {
        if let Ok(config) = get_suitable_stream(&supported_config) {
            stream_config = Some(config);
        }
    }

    let (sound_tx, sound_rx) = sync_channel(3);

    let stream_config = stream_config.expect("No suitable audio found");
    let config: StreamConfig = stream_config.into();
    let channel_count = config.channels;
    let sample_rate = config.sample_rate;
    let mut audio_file = audio_file::load_wave_file("test_sounds/Music.wav", sample_rate);

    let mut outputter = AudioOutputter::new(sound_rx, config);

    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [i32], callback_info: &cpal::OutputCallbackInfo| {
                outputter.write_output_data(data, callback_info);
            },
            audio_error_callback,
            None,
        )
        .expect("Failed to create stream");
    stream.play();
    let mut output_buffer = AudioChunk::new(usize::from(channel_count), 512, sample_rate);

    let mut loop_id = 0;
    let loops_per_print = 100;
    let mut render_time_sum: u128 = 0;
    let mut wait_time_sum: u128 = 0;
    loop {
        let render_start_time = SystemTime::now();
        audio_file.write_buffer(&mut output_buffer);
        let render_end_time = SystemTime::now();
        let render_time = render_end_time.duration_since(render_start_time).unwrap();
        match sound_tx.send(output_buffer.clone()) {
            Ok(_) => {}
            Err(_) => {
                panic!("Audio output thread disconnected")
            }
        };
        let wait_time = SystemTime::now().duration_since(render_end_time).unwrap();
        render_time_sum += render_time.as_micros();
        wait_time_sum += wait_time.as_micros();
        loop_id += 1;
        if loop_id >= loops_per_print {
            println!(
                "Frame time: {}µs, Wait time: {}µs, Deadline percent: {:.1}%",
                render_time_sum / loops_per_print,
                wait_time_sum / loops_per_print,
                (render_time_sum as f64) / ((render_time_sum + wait_time_sum) as f64) * 100.0
            );
            wait_time_sum = 0;
            render_time_sum = 0;
            loop_id = 0;
        }
    }
}

fn audio_error_callback(err: cpal::Error) {
    eprintln!("Audio error on output thread: {}", err);
}

fn sample_to_i32(sample: AudioSample) -> i32 {
    if sample > i32::MAX.into() {
        return i32::MAX;
    }
    if sample < i32::MIN.into() {
        return i32::MIN;
    }
    sample as i32
}
