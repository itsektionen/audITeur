use core::panic;
use std::{
    cmp::min,
    fs::{self},
    time::SystemTime,
};

use crate::{
    audio_chunk::{
        self, AUDIO_SAMPLE_ONE, AudioChunk, AudioSample, AudioSampleBlock, sample_from_float,
    },
    effects::{LowPassEffectSimple, LowPassInlineSimple},
};

pub struct AudioFile {
    pub data: AudioChunk,
    pub pointer: usize,
    pub sample_rate: u32,
    pub output_sample_rate: u32,
    pub resampler_eq: Vec<LowPassInlineSimple>,
    pub resample_l: usize,
    pub resample_m: usize,
}

fn get_gcd(a: u32, b: u32) -> u32 {
    if (a < b) {
        return get_gcd(b, a);
    }
    if (a == b) {
        return a;
    }
    get_gcd(a - b, b)
}

impl AudioFile {
    pub fn new(data: AudioChunk, sample_rate: u32, output_sample_rate: u32) -> AudioFile {
        let test = sample_from_float(1.0);
        assert_eq!(test, AUDIO_SAMPLE_ONE);

        let lowest_sample_rate = min(output_sample_rate, sample_rate);
        let resample_gcd = get_gcd(output_sample_rate, sample_rate);
        let resample_l = usize::try_from(output_sample_rate / resample_gcd).unwrap();
        let resample_m = usize::try_from(sample_rate / resample_gcd).unwrap();
        let niquist_freq = lowest_sample_rate / 2;
        println!(
            "Niquist: {}, L: {}, M: {}",
            niquist_freq, resample_l, resample_m
        );

        let mut resampler_eq: Vec<LowPassInlineSimple> = Vec::new();
        resampler_eq.resize_with(data.channel_count(), || {
            let mut eq = LowPassInlineSimple::new();
            eq.set_eq_freq(
                niquist_freq as f64,
                (resample_gcd as f64) * (resample_l as f64) * (resample_m as f64),
            );
            eq
        });

        AudioFile {
            resampler_eq: resampler_eq,
            data,
            pointer: 0,
            sample_rate,
            resample_l: resample_l,
            resample_m: resample_m,
            output_sample_rate: output_sample_rate,
        }
    }
    pub fn write_buffer(&mut self, audio_chunk: &mut AudioChunk) {
        assert_eq!(audio_chunk.sample_rate, self.output_sample_rate);
        let buffer = audio_chunk.get_sample_block();
        let data = self.data.get_sample_block();

        let pointer_at_start = self.pointer;

        for channel_id in 0..buffer.len() {
            if data.len() <= channel_id {
                continue;
            };

            let dest_buffer = &mut buffer[channel_id];
            let src_buffer = &data[channel_id];

            let mut l = 0;
            let mut m = 0;
            let mut output_pointer = 0;
            let mut input_pointer = pointer_at_start;
            let mut current_sample = src_buffer[input_pointer];
            let resampler = &mut self.resampler_eq[channel_id];

            while output_pointer < dest_buffer.len() {
                if l == 0 {
                    if src_buffer.len() <= input_pointer {
                        current_sample = 0;
                    } else {
                        current_sample = src_buffer[input_pointer];
                    }
                    input_pointer += 1;
                }
                let resampled_value = resampler.pipe_new_sample(current_sample);
                if m == 0 {
                    dest_buffer[output_pointer] = resampled_value;
                    output_pointer += 1;
                }

                l += 1;
                m += 1;
                if l > self.resample_l {
                    l = 0;
                }
                if m > self.resample_m {
                    m = 0;
                }
            }
            self.pointer = input_pointer;
        }
    }
}

pub struct FileReader {
    data: Vec<u8>,
    pointer: usize,
}
impl FileReader {
    fn new(data: Vec<u8>) -> Self {
        FileReader { data, pointer: 0 }
    }
    fn read_u8(&mut self) -> u8 {
        if self.pointer >= self.data.len() {
            return 0;
        }
        let data = self.data[self.pointer];
        self.pointer += 1;
        data
    }
    fn read_u16(&mut self) -> u16 {
        u16::from(self.read_u8()) | (u16::from(self.read_u8()) << 8)
    }
    fn read_u24(&mut self) -> u32 {
        (u32::from(self.read_u8()) << 0)
            | (u32::from(self.read_u8()) << 8)
            | (u32::from(self.read_u8()) << 16)
    }
    fn read_u32(&mut self) -> u32 {
        u32::from(self.read_u16()) | (u32::from(self.read_u16()) << 16)
    }
    fn read_sample(&mut self, bit_depth: u16, audio_format: u16) -> AudioSample {
        assert_eq!(audio_format, 1, "Only PCM supported currently");
        let pcm_sample = match bit_depth {
            8 => u32::from(self.read_u8()) << 24,
            16 => u32::from(self.read_u16()) << 16,
            24 => u32::from(self.read_u24()) << 8,
            32 => u32::from(self.read_u32()),
            _ => {
                panic!("Unsupported bitdepth: {}", bit_depth)
            }
        };
        let signed_sample = (pcm_sample) as i32;
        i64::from(signed_sample)
    }
    fn expect_data(&mut self, target: &[u8]) {
        for data in target.iter() {
            assert_eq!(self.read_u8(), *data);
        }
    }
}

fn parse_wave_file(raw_data: Vec<u8>, output_sample_rate: u32) -> AudioFile {
    let raw_data_length = raw_data.len();
    let mut file_reader = FileReader::new(raw_data);
    file_reader.expect_data(&[0x52, 0x49, 0x46, 0x46]);
    let file_size = file_reader.read_u32() + 8;
    assert_eq!(file_size, raw_data_length.try_into().unwrap());
    file_reader.expect_data(&[0x57, 0x41, 0x56, 0x45]);

    // Data format chunk
    loop {
        if file_reader.pointer >= raw_data_length {
            panic!("End of file without finding data format chunk");
        }
        let chunk_header = file_reader.read_u32();
        let chunk_size = file_reader.read_u32();
        if chunk_header == 0x20746d66 {
            break;
        }
        println!("Skipping {}", chunk_size);
        file_reader.pointer += usize::try_from(chunk_size).unwrap();
    }
    let audio_format = file_reader.read_u16();
    let channel_count = usize::from(file_reader.read_u16());
    let sample_rate = file_reader.read_u32();
    let byte_per_second = file_reader.read_u32();
    let byte_per_block = file_reader.read_u16();
    let bits_per_sample = file_reader.read_u16();
    println!(
        "Channels: {}, Sample rate: {}, bit depth: {}, bytes per block: {}",
        channel_count, sample_rate, bits_per_sample, byte_per_block
    );
    let data_chunk_size: u32;
    loop {
        if file_reader.pointer >= raw_data_length {
            panic!("End of file without finding data chunk");
        }
        let chunk_header = file_reader.read_u32();
        let chunk_size = file_reader.read_u32();
        if chunk_header == 0x61746164 {
            data_chunk_size = chunk_size;
            break;
        }
        println!("Skipping {}", chunk_size);
        file_reader.pointer += usize::try_from(chunk_size).unwrap();
    }
    // Data chunk

    let frame_count = usize::try_from(data_chunk_size).unwrap() / usize::from(byte_per_block);
    let mut audio_data = AudioChunk::new(channel_count, frame_count, sample_rate);
    let audio_block = audio_data.get_sample_block();
    let mut sample = 0;
    for _ in 0..frame_count {
        for channel in 0..channel_count {
            let data = file_reader.read_sample(bits_per_sample, audio_format);
            audio_block[channel][sample] = data;
        }
        sample += 1;
    }
    println!("Sample count {}", frame_count);

    AudioFile::new(audio_data, sample_rate, output_sample_rate)
}

pub fn load_wave_file(file_name: &str, output_sample_rate: u32) -> AudioFile {
    let data = fs::read(file_name).expect("Cant read file");
    parse_wave_file(data, output_sample_rate)
}
