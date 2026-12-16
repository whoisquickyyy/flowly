use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiquadType {
    Allpass,
    Lowpass,
    Highpass,
    Lowshelf,
    Highshelf,
    Peaking,
}

/// Stereo biquad filter using Robert Bristow-Johnson Audio EQ Cookbook formulas
/// (matching WebAudio `BiquadFilterNode` response), with denormal & NaN protection.
#[derive(Debug, Clone)]
pub struct StereoBiquad {
    filter_type: BiquadType,
    freq_hz: f64,
    q: f64,
    gain_db: f64,
    sample_rate: f64,
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1_l: f64,
    z2_l: f64,
    z1_r: f64,
    z2_r: f64,
}

impl StereoBiquad {
    pub fn new(sample_rate: u32) -> Self {
        let mut s = Self {
            filter_type: BiquadType::Allpass,
            freq_hz: 18_000.0,
            q: 0.707,
            gain_db: 0.0,
            sample_rate: sample_rate.max(1) as f64,
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1_l: 0.0,
            z2_l: 0.0,
            z1_r: 0.0,
            z2_r: 0.0,
        };
        s.recompute();
        s
    }

    pub fn is_unity_bypass(&self) -> bool {
        match self.filter_type {
            BiquadType::Allpass => true,
            BiquadType::Peaking | BiquadType::Lowshelf | BiquadType::Highshelf => {
                self.gain_db.abs() < 1e-4
            }
            _ => false,
        }
    }

    pub fn reset_state(&mut self) {
        self.z1_l = 0.0;
        self.z2_l = 0.0;
        self.z1_r = 0.0;
        self.z2_r = 0.0;
    }

    pub fn reset_to_allpass(&mut self) {
        self.filter_type = BiquadType::Allpass;
        self.freq_hz = 18_000.0;
        self.q = 0.707;
        self.gain_db = 0.0;
        self.recompute();
    }

    pub fn set_params(&mut self, filter_type: BiquadType, freq_hz: f64, q: f64, gain_db: f64) {
        let max_f = (self.sample_rate * 0.49).max(100.0);
        let clamped_f = if freq_hz.is_finite() {
            freq_hz.clamp(10.0, max_f)
        } else {
            18_000.0
        };
        let clamped_q = if q.is_finite() {
            q.clamp(0.05, 24.0)
        } else {
            0.707
        };
        let clamped_g = if gain_db.is_finite() {
            gain_db.clamp(-24.0, 24.0)
        } else {
            0.0
        };

        if self.filter_type == filter_type
            && (self.freq_hz - clamped_f).abs() < 1e-3
            && (self.q - clamped_q).abs() < 1e-4
            && (self.gain_db - clamped_g).abs() < 1e-4
        {
            return;
        }
        self.filter_type = filter_type;
        self.freq_hz = clamped_f;
        self.q = clamped_q;
        self.gain_db = clamped_g;
        self.recompute();
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        let sr = sample_rate.max(1) as f64;
        if (self.sample_rate - sr).abs() > 0.5 {
            self.sample_rate = sr;
            self.recompute();
        }
    }

    fn recompute(&mut self) {
        if self.filter_type == BiquadType::Allpass {
            // Transparent unity-gain pass-through (matches WebAudio neutral allpass reset).
            self.b0 = 1.0;
            self.b1 = 0.0;
            self.b2 = 0.0;
            self.a1 = 0.0;
            self.a2 = 0.0;
            return;
        }

        let w0 = 2.0 * PI * self.freq_hz / self.sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * self.q.max(0.05));
        let a = 10.0f64.powf(self.gain_db / 40.0);

        let (b0, b1, b2, a0, a1, a2) = match self.filter_type {
            BiquadType::Allpass => (1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
            BiquadType::Lowpass => {
                let b1 = 1.0 - cos_w0;
                let b0 = b1 * 0.5;
                (b0, b1, b0, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha)
            }
            BiquadType::Highpass => {
                let b1 = -(1.0 + cos_w0);
                let b0 = (1.0 + cos_w0) * 0.5;
                (b0, b1, b0, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha)
            }
            BiquadType::Peaking => (
                1.0 + alpha * a,
                -2.0 * cos_w0,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos_w0,
                1.0 - alpha / a,
            ),
            BiquadType::Lowshelf => {
                let two_sqrt_a_alpha = 2.0 * a.sqrt() * (sin_w0 * 0.5 * ((a + 1.0 / a) * (1.0 / 1.0 - 1.0) + 2.0).sqrt());
                let ap1 = a + 1.0;
                let am1 = a - 1.0;
                (
                    a * (ap1 - am1 * cos_w0 + two_sqrt_a_alpha),
                    2.0 * a * (am1 - ap1 * cos_w0),
                    a * (ap1 - am1 * cos_w0 - two_sqrt_a_alpha),
                    ap1 + am1 * cos_w0 + two_sqrt_a_alpha,
                    -2.0 * (am1 + ap1 * cos_w0),
                    ap1 + am1 * cos_w0 - two_sqrt_a_alpha,
                )
            }
            BiquadType::Highshelf => {
                let two_sqrt_a_alpha = 2.0 * a.sqrt() * (sin_w0 * 0.5 * 2.0f64.sqrt());
                let ap1 = a + 1.0;
                let am1 = a - 1.0;
                (
                    a * (ap1 + am1 * cos_w0 + two_sqrt_a_alpha),
                    -2.0 * a * (am1 + ap1 * cos_w0),
                    a * (ap1 + am1 * cos_w0 - two_sqrt_a_alpha),
                    ap1 - am1 * cos_w0 + two_sqrt_a_alpha,
                    2.0 * (am1 - ap1 * cos_w0),
                    ap1 - am1 * cos_w0 - two_sqrt_a_alpha,
                )
            }
        };

        let inv_a0 = if a0.abs() > 1e-12 { 1.0 / a0 } else { 1.0 };
        self.b0 = b0 * inv_a0;
        self.b1 = b1 * inv_a0;
        self.b2 = b2 * inv_a0;
        self.a1 = a1 * inv_a0;
        self.a2 = a2 * inv_a0;
    }

    #[inline]
    pub fn process_sample(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.is_unity_bypass() {
            return (l, r);
        }
        let xl = if l.is_finite() { l as f64 } else { 0.0 };
        let xr = if r.is_finite() { r as f64 } else { 0.0 };

        let yl = self.b0 * xl + self.z1_l;
        self.z1_l = self.b1 * xl - self.a1 * yl + self.z2_l;
        self.z2_l = self.b2 * xl - self.a2 * yl;

        let yr = self.b0 * xr + self.z1_r;
        self.z1_r = self.b1 * xr - self.a1 * yr + self.z2_r;
        self.z2_r = self.b2 * xr - self.a2 * yr;

        // Denormal flush
        if self.z1_l.abs() < 1e-24 {
            self.z1_l = 0.0;
        }
        if self.z2_l.abs() < 1e-24 {
            self.z2_l = 0.0;
        }
        if self.z1_r.abs() < 1e-24 {
            self.z1_r = 0.0;
        }
        if self.z2_r.abs() < 1e-24 {
            self.z2_r = 0.0;
        }

        (yl as f32, yr as f32)
    }

    pub fn process_interleaved(&mut self, stereo: &mut [f32]) {
        if self.is_unity_bypass() {
            return;
        }
        for frame in stereo.chunks_exact_mut(2) {
            let (yl, yr) = self.process_sample(frame[0], frame[1]);
            frame[0] = yl;
            frame[1] = yr;
        }
    }
}
