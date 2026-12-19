//! Opus at 48 kHz mono in 20 ms frames, tuned for voice.

use std::fmt;

use opus::{Application, Bitrate, Channels};

pub const SAMPLE_RATE: u32 = 48_000;
/// 20 ms at 48 kHz.
pub const FRAME_SAMPLES: usize = 960;
/// The longest clip `loopback` takes: 10 seconds.
pub const MAX_LOOPBACK_SAMPLES: usize = 10 * 48_000;
const BITRATE: i32 = 32_000;
const EXPECTED_LOSS_PERCENT: i32 = 10;
/// Far above what 32 kbit/s produces in 20 ms (80 bytes).
const MAX_PACKET: usize = 1_275;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodecError(pub String);

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CodecError {}

impl From<opus::Error> for CodecError {
    fn from(e: opus::Error) -> Self {
        CodecError(format!("Opus: {e}"))
    }
}

pub struct VoiceEncoder(opus::Encoder);

impl VoiceEncoder {
    pub fn new() -> Result<Self, CodecError> {
        let mut enc = opus::Encoder::new(SAMPLE_RATE, Channels::Mono, Application::Voip)?;
        enc.set_bitrate(Bitrate::Bits(BITRATE))?;
        enc.set_inband_fec(true)?;
        enc.set_packet_loss_perc(EXPECTED_LOSS_PERCENT)?;
        enc.set_dtx(true)?;
        Ok(Self(enc))
    }

    /// Encodes one 20 ms frame of exactly `FRAME_SAMPLES` samples.
    pub fn encode(&mut self, frame: &[i16]) -> Result<Vec<u8>, CodecError> {
        if frame.len() != FRAME_SAMPLES {
            return Err(CodecError(format!(
                "A frame has {FRAME_SAMPLES} samples, not {}.",
                frame.len()
            )));
        }
        Ok(self.0.encode_vec(frame, MAX_PACKET)?)
    }
}

pub struct VoiceDecoder(opus::Decoder);

impl VoiceDecoder {
    pub fn new() -> Result<Self, CodecError> {
        Ok(Self(opus::Decoder::new(SAMPLE_RATE, Channels::Mono)?))
    }

    /// Decodes one packet into a 20 ms frame. `None` means the packet was
    /// lost: Opus fills the gap with a guess.
    pub fn decode(&mut self, packet: Option<&[u8]>) -> Result<Vec<i16>, CodecError> {
        let mut out = vec![0i16; FRAME_SAMPLES];
        let n = self.0.decode(packet.unwrap_or(&[]), &mut out, false)?;
        out.truncate(n);
        out.resize(FRAME_SAMPLES, 0);
        Ok(out)
    }

    /// Rebuilds the frame lost just before `next` from the copy Opus keeps
    /// inside `next` (in-band FEC).
    pub fn decode_fec(&mut self, next: &[u8]) -> Result<Vec<i16>, CodecError> {
        let mut out = vec![0i16; FRAME_SAMPLES];
        let n = self.0.decode(next, &mut out, true)?;
        out.truncate(n);
        out.resize(FRAME_SAMPLES, 0);
        Ok(out)
    }
}

/// Sends a clip through the encoder and decoder, as a call would, and
/// returns how it sounds on the other side.
pub fn loopback(pcm: &[i16]) -> Result<Vec<i16>, CodecError> {
    if pcm.is_empty()
        || !pcm.len().is_multiple_of(FRAME_SAMPLES)
        || pcm.len() > MAX_LOOPBACK_SAMPLES
    {
        return Err(CodecError(
            "The clip must be whole 20 ms frames, up to 10 seconds.".into(),
        ));
    }
    let mut enc = VoiceEncoder::new()?;
    let mut dec = VoiceDecoder::new()?;
    let mut out = Vec::with_capacity(pcm.len());
    for frame in pcm.chunks(FRAME_SAMPLES) {
        let packet = enc.encode(frame)?;
        out.extend(dec.decode(Some(&packet))?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, frames: usize) -> Vec<i16> {
        (0..frames * FRAME_SAMPLES)
            .map(|i| {
                ((i as f32 * hz * std::f32::consts::TAU / SAMPLE_RATE as f32).sin() * 8000.0) as i16
            })
            .collect()
    }

    /// Highest normalized correlation of `b` against `a` over lags 0..=max_lag,
    /// skipping the first 5 frames while the codec settles.
    fn best_correlation(a: &[i16], b: &[i16], max_lag: usize) -> f64 {
        let start = 5 * FRAME_SAMPLES;
        let len = a.len() - start - max_lag;
        (0..=max_lag)
            .map(|lag| {
                let (mut ab, mut aa, mut bb) = (0f64, 0f64, 0f64);
                for i in start..start + len {
                    let x = a[i] as f64;
                    let y = b[i + lag] as f64;
                    ab += x * y;
                    aa += x * x;
                    bb += y * y;
                }
                ab / (aa.sqrt() * bb.sqrt()).max(1.0)
            })
            .fold(f64::MIN, f64::max)
    }

    #[test]
    fn tone_survives_encode_and_decode() {
        let pcm = tone(440.0, 50);
        let out = loopback(&pcm).unwrap();
        assert_eq!(out.len(), pcm.len());
        assert!(best_correlation(&pcm, &out, 1000) > 0.9);
    }

    #[test]
    fn bitrate_is_about_32_kbit() {
        let mut enc = VoiceEncoder::new().unwrap();
        let bytes: usize = tone(440.0, 50)
            .chunks(FRAME_SAMPLES)
            .map(|f| enc.encode(f).unwrap().len())
            .sum();
        assert!((2_000..=6_000).contains(&bytes), "{bytes} bytes in 1 s");
    }

    #[test]
    fn silence_is_nearly_free() {
        let mut enc = VoiceEncoder::new().unwrap();
        let sizes: Vec<usize> = (0..50)
            .map(|_| enc.encode(&[0; FRAME_SAMPLES]).unwrap().len())
            .collect();
        // DTX: 1-byte frames, plus a small comfort-noise update every 400 ms.
        let total: usize = sizes[10..].iter().sum();
        assert!(total < 120, "{sizes:?}");
    }

    #[test]
    fn lost_packet_is_concealed() {
        let mut dec = VoiceDecoder::new().unwrap();
        assert_eq!(dec.decode(None).unwrap().len(), FRAME_SAMPLES);
    }

    #[test]
    fn decode_fec_rebuilds_a_lost_frame() {
        let pcm = tone(440.0, 10);
        let mut enc = VoiceEncoder::new().unwrap();
        let packets: Vec<Vec<u8>> = pcm
            .chunks(FRAME_SAMPLES)
            .map(|f| enc.encode(f).unwrap())
            .collect();
        let mut dec = VoiceDecoder::new().unwrap();
        for p in &packets[..4] {
            dec.decode(Some(p)).unwrap();
        }
        // Packet 4 is lost; packet 5 carries a copy of it.
        let rebuilt = dec.decode_fec(&packets[5]).unwrap();
        assert_eq!(rebuilt.len(), FRAME_SAMPLES);
        let rms = |x: &[i16]| {
            (x.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
        };
        let want = rms(&pcm[4 * FRAME_SAMPLES..5 * FRAME_SAMPLES]);
        let got = rms(&rebuilt);
        assert!((got - want).abs() < want * 0.5, "rms {got} vs {want}");
    }

    #[test]
    fn loopback_rejects_bad_lengths() {
        assert!(loopback(&[]).is_err());
        assert!(loopback(&[0; 961]).is_err());
        assert!(loopback(&vec![0; MAX_LOOPBACK_SAMPLES + FRAME_SAMPLES]).is_err());
        assert!(VoiceEncoder::new().unwrap().encode(&[0; 100]).is_err());
    }
}
