use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};

const RESAMPLE_CHUNK_FRAMES: usize = 1024;

/// High-quality stereo resampler powered by `rubato` (`SincFixedIn`, Blackman-Harris 2
/// windowed sinc interpolation) with zero-cost bypass when `src_rate == dst_rate`.
///
/// Runs exclusively on the decoder thread; pre-allocates working buffers so the
/// realtime CPAL callback never performs resampling or allocations.
pub struct AudioResampler {
    src_rate: u32,
    dst_rate: u32,
    sinc: Option<SincFixedIn<f32>>,
    in_planar: Vec<Vec<f32>>,
    out_planar: Vec<Vec<f32>>,
    pending_l: Vec<f32>,
    pending_r: Vec<f32>,
}

impl AudioResampler {
    pub fn new(src_rate: u32, dst_rate: u32) -> Self {
        let src_rate = src_rate.max(1);
        let dst_rate = dst_rate.max(1);
        if src_rate == dst_rate {
            return Self {
                src_rate,
                dst_rate,
                sinc: None,
                in_planar: Vec::new(),
                out_planar: Vec::new(),
                pending_l: Vec::new(),
                pending_r: Vec::new(),
            };
        }

        let ratio = dst_rate as f64 / src_rate as f64;
        let params = SincInterpolationParameters {
            sinc_len: 128,
            f_cutoff: 0.95,
            interpolation: SincInterpolationType::Cubic,
            oversampling_factor: 128,
            window: WindowFunction::BlackmanHarris2,
        };
        let sinc = SincFixedIn::<f32>::new(ratio, 2.0, params, RESAMPLE_CHUNK_FRAMES, 2)
            .expect("valid rubato SincFixedIn parameters");
        let max_out = sinc.output_frames_max();
        Self {
            src_rate,
            dst_rate,
            sinc: Some(sinc),
            in_planar: vec![
                Vec::with_capacity(RESAMPLE_CHUNK_FRAMES),
                Vec::with_capacity(RESAMPLE_CHUNK_FRAMES),
            ],
            out_planar: vec![vec![0.0f32; max_out], vec![0.0f32; max_out]],
            pending_l: Vec::with_capacity(RESAMPLE_CHUNK_FRAMES * 2),
            pending_r: Vec::with_capacity(RESAMPLE_CHUNK_FRAMES * 2),
        }
    }

    pub fn src_rate(&self) -> u32 {
        self.src_rate
    }

    pub fn dst_rate(&self) -> u32 {
        self.dst_rate
    }

    pub fn is_bypass(&self) -> bool {
        self.sinc.is_none()
    }

    pub fn reset(&mut self) {
        self.pending_l.clear();
        self.pending_r.clear();
        if let Some(sinc) = self.sinc.as_mut() {
            sinc.reset();
        }
    }

    /// Convert interleaved stereo `input_stereo` at `src_rate` into interleaved
    /// stereo `out_stereo` at `dst_rate`.
    pub fn process(&mut self, input_stereo: &[f32], out_stereo: &mut Vec<f32>) {
        out_stereo.clear();
        if input_stereo.len() < 2 {
            return;
        }
        if self.sinc.is_none() {
            out_stereo.extend_from_slice(input_stereo);
            return;
        }

        let in_frames = input_stereo.len() / 2;
        for f in 0..in_frames {
            self.pending_l.push(input_stereo[f * 2]);
            self.pending_r.push(input_stereo[f * 2 + 1]);
        }

        let Some(sinc) = self.sinc.as_mut() else {
            return;
        };

        let mut consumed = 0;
        while self.pending_l.len() - consumed >= RESAMPLE_CHUNK_FRAMES {
            self.in_planar[0].clear();
            self.in_planar[1].clear();
            self.in_planar[0].extend_from_slice(&self.pending_l[consumed..consumed + RESAMPLE_CHUNK_FRAMES]);
            self.in_planar[1].extend_from_slice(&self.pending_r[consumed..consumed + RESAMPLE_CHUNK_FRAMES]);

            if let Ok((_used_in, out_frames)) =
                sinc.process_into_buffer(&self.in_planar, &mut self.out_planar, None)
            {
                out_stereo.reserve(out_frames * 2);
                for i in 0..out_frames {
                    out_stereo.push(self.out_planar[0][i]);
                    out_stereo.push(self.out_planar[1][i]);
                }
            }
            consumed += RESAMPLE_CHUNK_FRAMES;
        }

        if consumed > 0 {
            self.pending_l.drain(..consumed);
            self.pending_r.drain(..consumed);
        }
    }
}
