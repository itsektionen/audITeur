use crate::audio_chunk::{
    AUDIO_SAMPLE_ONE, AudioChunk, AudioSample, AudioSampleBlock, multiply_sample, sample_from_float,
};

pub struct LowPassEffectSimple {
    previous_sample: Vec<AudioSample>,
    alpha: AudioSample,
}
impl LowPassEffectSimple {
    pub fn new(channel_count: usize) -> Self {
        let mut previous_samples: Vec<AudioSample> = Vec::new();
        previous_samples.resize(channel_count, 0);

        LowPassEffectSimple {
            previous_sample: previous_samples,
            alpha: AUDIO_SAMPLE_ONE,
        }
    }
    pub fn set_eq_freq(&mut self, cutoff_frequency: f64, sample_rate: u32) {
        let dt: f64 = 1.0 / f64::from(sample_rate);
        let alpha = dt / ((1.0 / cutoff_frequency) + dt);
        self.alpha = sample_from_float(alpha);
    }
    pub fn pipe_new_sample(&mut self, block: &mut AudioSampleBlock) {
        assert_eq!(block.len(), self.previous_sample.len());
        for channel_id in 0..block.len() {
            for data in block[channel_id].iter_mut() {
                *data = multiply_sample(self.alpha, *data)
                    + multiply_sample(
                        AUDIO_SAMPLE_ONE - self.alpha,
                        self.previous_sample[channel_id],
                    );
                self.previous_sample[channel_id] = *data;
            }
        }
    }
}

pub struct LowPassInlineSimple {
    previous_sample: AudioSample,
    alpha: AudioSample,
}

impl LowPassInlineSimple {
    pub fn new() -> Self {
        LowPassInlineSimple {
            previous_sample: 0,
            alpha: AUDIO_SAMPLE_ONE,
        }
    }
    pub fn set_eq_freq(&mut self, cutoff_frequency: f64, sample_rate: f64) {
        let dt: f64 = 1.0 / sample_rate;
        let alpha = dt / ((1.0 / cutoff_frequency) + dt);
        self.alpha = sample_from_float(alpha);
    }
    pub fn pipe_new_sample(&mut self, sample: AudioSample) -> AudioSample {
        let result = multiply_sample(self.alpha, sample)
            + multiply_sample(AUDIO_SAMPLE_ONE - self.alpha, self.previous_sample);
        self.previous_sample = result;
        result
    }
}
