/// Float32 processor hook for later DSP stages.
///
/// Processors run on the decode/producer thread over interleaved output-rate
/// audio. Implementations must not retain the slice after `process` returns.
pub trait FloatAudioProcessor: Send + 'static {
    fn prepare(&mut self, sample_rate: u32, channels: usize);
    fn process(&mut self, interleaved: &mut [f32]);
    fn reset(&mut self);
}
