pub type AudioSample = i64;
#[inline(always)]
pub fn multiply_sample(a: AudioSample, b: AudioSample) -> AudioSample {
    // While this is worse precission than i128 and casting back down,
    // it is also WAY faster

    // let combined = (a as i128) * (b as i128);
    // (combined >> 32) as i64
    (a >> 16) * (b >> 16)
}
pub fn sample_from_float(a: f64) -> AudioSample {
    let fixed_as_float = a * (AUDIO_SAMPLE_ONE as f64);
    if fixed_as_float.is_nan() || fixed_as_float.is_infinite() {
        return -1;
    }
    if fixed_as_float > i64::MAX as f64 || fixed_as_float < i64::MIN as f64 {
        return -1;
    }
    let combined: i64;
    unsafe {
        combined = fixed_as_float.to_int_unchecked();
    }
    combined
}

pub const AUDIO_SAMPLE_ONE: i64 = 0x1_0000_0000;

pub type AudioSampleBlock = [Vec<AudioSample>];
#[derive(Clone)]
pub struct AudioChunk {
    samples: Vec<Vec<AudioSample>>,
    pub sample_rate: u32,
}

impl AudioChunk {
    pub fn new(channel_count: usize, frame_count: usize, sample_rate: u32) -> Self {
        let mut audio_data: Vec<Vec<AudioSample>> = Vec::new();
        audio_data.reserve_exact(channel_count);
        for _ in 0..channel_count {
            let mut data_vec: Vec<AudioSample> = vec![0; usize::try_from(frame_count).unwrap()];
            audio_data.push(data_vec);
        }
        AudioChunk {
            samples: audio_data,
            sample_rate,
        }
    }
    pub fn get_sample_block(&mut self) -> &'_ mut AudioSampleBlock {
        self.samples.as_mut_slice()
    }
    pub fn channel_count(&self) -> usize {
        self.samples.len()
    }
    pub fn sample_length(&self) -> usize {
        self.samples[0].len()
    }
}
