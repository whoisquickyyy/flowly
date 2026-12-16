use super::biquad::{BiquadType, StereoBiquad};

pub const EQ_FREQS: [f64; 10] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

#[derive(Debug, Clone, Copy)]
pub struct MasterEqSettings {
    pub enabled: bool,
    pub preamp_db: f64,
    pub bands_db: [f64; 10],
    pub bass_boost_db: f64,
}

impl Default for MasterEqSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            preamp_db: 0.0,
            bands_db: [0.0; 10],
            bass_boost_db: 0.0,
        }
    }
}

/// 10-band Master EQ + Preamp + 75 Hz Bass Boost with strict Unity Bypass when flat/disabled.
pub struct MasterEqChain {
    preamp_linear: f32,
    bands: [StereoBiquad; 10],
    bass_boost: StereoBiquad,
    bypass: bool,
}

impl MasterEqChain {
    pub fn new(sample_rate: u32) -> Self {
        let mut bands = std::array::from_fn(|_| StereoBiquad::new(sample_rate));
        for (idx, b) in bands.iter_mut().enumerate() {
            let ty = if idx == 0 {
                BiquadType::Lowshelf
            } else if idx == 9 {
                BiquadType::Highshelf
            } else {
                BiquadType::Peaking
            };
            b.set_params(ty, EQ_FREQS[idx], 1.4, 0.0);
        }
        let mut bass_boost = StereoBiquad::new(sample_rate);
        bass_boost.set_params(BiquadType::Lowshelf, 75.0, 0.707, 0.0);
        Self {
            preamp_linear: 1.0,
            bands,
            bass_boost,
            bypass: true,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        for b in &mut self.bands {
            b.set_sample_rate(sample_rate);
        }
        self.bass_boost.set_sample_rate(sample_rate);
    }

    pub fn apply_settings(&mut self, settings: &MasterEqSettings) {
        let preamp_db = if settings.enabled {
            settings.preamp_db.clamp(-24.0, 6.0)
        } else {
            0.0
        };
        self.preamp_linear = 10.0f64.powf(preamp_db / 20.0) as f32;

        let mut any_active = preamp_db.abs() > 1e-3;
        for (idx, b) in self.bands.iter_mut().enumerate() {
            let g = if settings.enabled {
                settings.bands_db[idx].clamp(-18.0, 18.0)
            } else {
                0.0
            };
            if g.abs() > 1e-3 {
                any_active = true;
            }
            let ty = if idx == 0 {
                BiquadType::Lowshelf
            } else if idx == 9 {
                BiquadType::Highshelf
            } else {
                BiquadType::Peaking
            };
            b.set_params(ty, EQ_FREQS[idx], 1.4, g);
        }

        let bass_g = if settings.enabled {
            settings.bass_boost_db.clamp(0.0, 12.0)
        } else {
            0.0
        };
        if bass_g.abs() > 1e-3 {
            any_active = true;
        }
        self.bass_boost
            .set_params(BiquadType::Lowshelf, 75.0, 0.707, bass_g);
        self.bypass = !any_active;
    }

    pub fn is_unity_bypass(&self) -> bool {
        self.bypass
    }

    pub fn reset(&mut self) {
        for b in &mut self.bands {
            b.reset_state();
        }
        self.bass_boost.reset_state();
    }

    #[inline]
    pub fn process_interleaved(&mut self, stereo: &mut [f32]) {
        if self.bypass {
            return;
        }
        if (self.preamp_linear - 1.0).abs() > 1e-5 {
            for s in stereo.iter_mut() {
                *s *= self.preamp_linear;
            }
        }
        for b in &mut self.bands {
            b.process_interleaved(stereo);
        }
        self.bass_boost.process_interleaved(stereo);
    }
}
