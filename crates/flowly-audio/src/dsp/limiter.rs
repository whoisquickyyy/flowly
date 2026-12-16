/// Master protective limiter matching WebAudio settings:
/// threshold = -1.0 dBFS, ratio = 20:1, attack = 1 ms, release = 50 ms,
/// plus NaN/Inf sanitization and hard [-1.0, 1.0] safety clamp.
#[derive(Debug, Clone)]
pub struct MasterLimiter {
    threshold_lin: f32,
    ratio: f32,
    attack_coeff: f32,
    release_coeff: f32,
    env: f32,
}

impl MasterLimiter {
    pub fn new(sample_rate: u32) -> Self {
        let mut s = Self {
            threshold_lin: 10.0f32.powf(-1.0 / 20.0), // ~0.89125
            ratio: 20.0,
            attack_coeff: 0.0,
            release_coeff: 0.0,
            env: 0.0,
        };
        s.set_sample_rate(sample_rate);
        s
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        let sr = sample_rate.max(1) as f32;
        self.attack_coeff = (-1.0 / (0.001 * sr)).exp();
        self.release_coeff = (-1.0 / (0.050 * sr)).exp();
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
    }

    #[inline]
    pub fn process_interleaved(&mut self, stereo: &mut [f32]) {
        for frame in stereo.chunks_exact_mut(2) {
            let l = if frame[0].is_finite() { frame[0] } else { 0.0 };
            let r = if frame[1].is_finite() { frame[1] } else { 0.0 };
            let peak = l.abs().max(r.abs());

            let coeff = if peak > self.env {
                self.attack_coeff
            } else {
                self.release_coeff
            };
            self.env = coeff * self.env + (1.0 - coeff) * peak;

            let gain = if self.env > self.threshold_lin {
                let over_db = 20.0 * (self.env / self.threshold_lin).log10();
                let target_db = over_db / self.ratio;
                10.0f32.powf((target_db - over_db) / 20.0)
            } else {
                1.0
            };

            frame[0] = (l * gain).clamp(-1.0, 1.0);
            frame[1] = (r * gain).clamp(-1.0, 1.0);
        }
    }
}
