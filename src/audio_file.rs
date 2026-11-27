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
    effects::LowPassEffectSimple,
};

pub struct AudioFile {
    pub data: AudioChunk,
    pub pointer: usize,
    pub sample_rate: u32,
    pub eq: LowPassEffectSimple,
    pub resample_l: u32,
    pub resample_m: u32,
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
    pub fn new(data: AudioChunk, sample_rate: u32) -> AudioFile {
        let test = sample_from_float(1.0);
        assert_eq!(test, AUDIO_SAMPLE_ONE);
        AudioFile {
            eq: LowPassEffectSimple::new(data.channel_count()),
            data,
            pointer: 0,
            sample_rate,
            resample_l: 0,
            resample_m: 0,
        }
    }
    pub fn write_buffer(&mut self, audio_chunk: &mut AudioChunk) {
        let channel_count = self.data.channel_count();
        let lowest_sample_rate = min(audio_chunk.sample_rate, self.sample_rate);
        let resample_gcd = get_gcd(audio_chunk.sample_rate, self.sample_rate);
        let resample_l = usize::try_from(audio_chunk.sample_rate / resample_gcd).unwrap();
        let resample_m = usize::try_from(self.sample_rate / resample_gcd).unwrap();
        let niquist_freq = lowest_sample_rate / 2;
        let buffer = audio_chunk.get_sample_block();
        let data = self.data.get_sample_block();

        let resamples_size = usize::try_from(resample_m).unwrap() * buffer[0].len();
        let mut resamples_buffer = AudioChunk::new(channel_count, resamples_size, self.sample_rate);
        let input_data_size = resamples_size / resample_l;

        let pointer_at_start = self.pointer;
        for dest_channel_id in 0..buffer.len() {
            self.pointer = pointer_at_start;
            let source_channel_id = if data.len() > dest_channel_id {
                dest_channel_id
            } else {
                0
            };
            for i in 0..input_data_size {
                for j in 0..resample_l {
                    resamples_buffer.get_sample_block()[source_channel_id][i * resample_l + j] =
                        data[source_channel_id][self.pointer];
                }
                self.pointer += 1;
            }
        }

        self.eq.set_eq_freq(
            f64::from(niquist_freq),
            u32::try_from(resample_l).unwrap() * self.sample_rate,
        );
        self.eq.pipe_new_sample(resamples_buffer.get_sample_block());

        for dest_channel_id in 0..buffer.len() {
            let source_channel_id = if data.len() > dest_channel_id {
                dest_channel_id
            } else {
                0
            };
            let mut resample_pointer = 0;
            for sample in buffer[dest_channel_id].iter_mut() {
                *sample = resamples_buffer.get_sample_block()[source_channel_id][resample_pointer];
                resample_pointer += resample_m;
            }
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

fn parse_wave_file(raw_data: Vec<u8>) -> AudioFile {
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

    AudioFile::new(audio_data, sample_rate)
}

pub fn load_wave_file(file_name: &str) -> AudioFile {
    let data = fs::read(file_name).expect("Cant read file");
    parse_wave_file(data)
}
