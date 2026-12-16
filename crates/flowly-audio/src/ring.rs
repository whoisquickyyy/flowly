use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::HeapRb;

pub type PcmProducer = ringbuf::HeapProd<f32>;
pub type PcmConsumer = ringbuf::HeapCons<f32>;

/// Bounded SPSC ring buffer for interleaved stereo `f32` PCM samples.
///
/// The producer runs on the Symphonia decoder thread; the consumer runs
/// exclusively inside the CPAL realtime audio callback with zero allocations
/// and zero locks.
pub fn create_pcm_ring(capacity_frames: usize, channels: usize) -> (PcmProducer, PcmConsumer) {
    let cap_samples = capacity_frames.max(1024) * channels.max(1);
    HeapRb::<f32>::new(cap_samples).split()
}

/// Consume up to `output.len()` interleaved samples from the SPSC ring buffer.
/// Any missing tail samples are zero-filled to prevent audio glitches.
/// Returns `(samples_read, had_underrun)`.
#[inline]
pub fn pop_interleaved_or_silence(consumer: &mut PcmConsumer, output: &mut [f32]) -> (usize, bool) {
    let read = consumer.pop_slice(output);
    if read < output.len() {
        output[read..].fill(0.0);
        (read, true)
    } else {
        (read, false)
    }
}

/// Drain all buffered samples from the consumer side (called inside the
/// realtime callback when `clear_ring_seq` advances on seek/stop).
#[inline]
pub fn drain_consumer(consumer: &mut PcmConsumer) {
    let occupied = consumer.occupied_len();
    if occupied > 0 {
        let _ = consumer.skip(occupied);
    }
}

#[inline]
pub fn push_interleaved(producer: &mut PcmProducer, samples: &[f32]) -> usize {
    producer.push_slice(samples)
}
