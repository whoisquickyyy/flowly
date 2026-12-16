/// Realtime-safe hook for future `TransitionFxPlan` DSP execution (PC 7.5.3+).
///
/// Implementations MUST NOT allocate, lock mutexes, perform I/O, or call IPC
/// inside `process_interleaved`.
pub trait TransitionFxStage: Send {
    fn process_interleaved(
        &mut self,
        interleaved: &mut [f32],
        sample_rate: u32,
        channels: u16,
        position_sec: f64,
    );

    fn reset(&mut self);
}

/// Default pass-through stage used in PC 7.5.1 prototype.
#[derive(Debug, Default)]
pub struct NoopTransitionFxStage;

impl TransitionFxStage for NoopTransitionFxStage {
    #[inline]
    fn process_interleaved(
        &mut self,
        _interleaved: &mut [f32],
        _sample_rate: u32,
        _channels: u16,
        _position_sec: f64,
    ) {
    }

    #[inline]
    fn reset(&mut self) {}
}
