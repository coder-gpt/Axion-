//! Sound effects for films. The effects are made by the app (there is no audio import yet),
//! placed on the timeline, and mixed into a WAV sound track saved with the film's pictures.

use crate::scene::Project;
use serde::{Deserialize, Serialize};

pub const RATE: u32 = 22_050;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sfx {
    #[default]
    Beep,
    Low,
    Click,
    Whoosh,
    Thud,
    Chime,
    /// A short talking blip.
    Blip,
}

impl Sfx {
    pub const ALL: [Sfx; 7] = [Sfx::Beep, Sfx::Low, Sfx::Click, Sfx::Whoosh, Sfx::Thud, Sfx::Chime, Sfx::Blip];

    pub fn name(self) -> &'static str {
        match self {
            Sfx::Beep => "Beep",
            Sfx::Low => "Low tone",
            Sfx::Click => "Click",
            Sfx::Whoosh => "Whoosh",
            Sfx::Thud => "Thud",
            Sfx::Chime => "Chime",
            Sfx::Blip => "Talk blip",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SoundClip {
    pub kind: Sfx,
    pub start: f32,
    pub volume: f32,
    /// 1 is the normal pitch.
    pub pitch: f32,
}

struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 8_388_608.0 - 1.0
    }
}

/// One effect on its own, as samples in -1..1.
pub fn render(kind: Sfx, pitch: f32, seed: u32) -> Vec<f32> {
    let pitch = pitch.clamp(0.25, 4.0);
    let (secs, f): (f32, Box<dyn Fn(f32, &mut Noise, &mut f32) -> f32>) = match kind {
        Sfx::Beep => (0.25, Box::new(move |t, _, _| (t * 880.0 * pitch * std::f32::consts::TAU).sin() * (-t * 9.0).exp())),
        Sfx::Low => (0.5, Box::new(move |t, _, _| (t * 220.0 * pitch * std::f32::consts::TAU).sin() * (-t * 4.0).exp())),
        Sfx::Click => (0.03, Box::new(|t, n, _| n.next() * (-t * 140.0).exp())),
        Sfx::Whoosh => (
            0.8,
            Box::new(|t, n, lp| {
                // Noise through a filter that opens and closes, shaped by a swell.
                let cutoff = 0.02 + 0.5 * (t / 0.8 * std::f32::consts::PI).sin().powi(2);
                *lp += (n.next() - *lp) * cutoff;
                *lp * (t / 0.8 * std::f32::consts::PI).sin() * 2.2
            }),
        ),
        Sfx::Thud => (
            0.4,
            Box::new(move |t, n, _| {
                let f = (40.0 + 90.0 * (-t * 18.0).exp()) * pitch;
                ((t * f * std::f32::consts::TAU).sin() + n.next() * 0.15 * (-t * 40.0).exp()) * (-t * 9.0).exp()
            }),
        ),
        Sfx::Chime => (
            1.2,
            Box::new(move |t, _, _| {
                [880.0, 1318.5, 1760.0].iter().enumerate().map(|(i, hz)| (t * hz * pitch * std::f32::consts::TAU).sin() * (-t * (3.0 + i as f32 * 1.5)).exp() / 3.0).sum()
            }),
        ),
        Sfx::Blip => (
            0.08,
            Box::new(move |t, _, _| {
                let s = (t * 320.0 * pitch * std::f32::consts::TAU).sin().signum() * 0.5 + (t * 640.0 * pitch * std::f32::consts::TAU).sin() * 0.3;
                s * (t / 0.006).min(1.0) * (1.0 - t / 0.08).max(0.0)
            }),
        ),
    };
    let mut noise = Noise(seed.wrapping_mul(2_654_435_761) | 1);
    let mut state = 0.0;
    (0..(secs * RATE as f32) as usize).map(|i| f(i as f32 / RATE as f32, &mut noise, &mut state)).collect()
}

/// The whole sound track as 16-bit samples, as long as the film.
pub fn mix(project: &Project) -> Vec<i16> {
    let total = (project.length.max(0.1) * RATE as f32) as usize;
    let mut buf = vec![0.0_f32; total];
    for (n, clip) in project.sounds.iter().enumerate() {
        let from = (clip.start.max(0.0) * RATE as f32) as usize;
        for (i, s) in render(clip.kind, clip.pitch, n as u32 + 1).into_iter().enumerate() {
            if let Some(slot) = buf.get_mut(from + i) {
                *slot += s * clip.volume;
            }
        }
    }
    buf.into_iter().map(|v| (v.clamp(-1.0, 1.0) * 30_000.0) as i16).collect()
}

/// A mono 16-bit WAV file.
pub fn wav(samples: &[i16]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}
