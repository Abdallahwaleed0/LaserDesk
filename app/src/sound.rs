//! A short sound when the laser is finished, so that nobody has to watch the screen.

use std::sync::OnceLock;

const RATE: u32 = 22_050;

/// Two soft notes, as a WAV file.
fn wav() -> &'static [u8] {
    static WAV: OnceLock<Vec<u8>> = OnceLock::new();
    WAV.get_or_init(|| {
        let mut sound = Vec::new();
        for (hz, seconds) in [(880.0f32, 0.16f32), (1318.5, 0.34)] {
            let n = (seconds * RATE as f32) as usize;
            for i in 0..n {
                let t = i as f32 / RATE as f32;
                // it begins quickly and fades, so there is no click
                let loud = (t / 0.008).min(1.0) * (1.0 - i as f32 / n as f32).powi(2);
                let v = (t * hz * std::f32::consts::TAU).sin() * loud * 0.5;
                sound.extend(((v * f32::from(i16::MAX)) as i16).to_le_bytes());
            }
        }
        let size = sound.len() as u32;
        let mut out = Vec::with_capacity(sound.len() + 44);
        out.extend(b"RIFF");
        out.extend((36 + size).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes()); // plain samples
        out.extend(1u16.to_le_bytes()); // one channel
        out.extend(RATE.to_le_bytes());
        out.extend((RATE * 2).to_le_bytes());
        out.extend(2u16.to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(b"data");
        out.extend(size.to_le_bytes());
        out.extend(sound);
        out
    })
}

/// Play it and return at once. A PC without sound stays silent.
#[cfg(all(windows, not(test)))]
#[allow(unsafe_code)] // Windows has no safe way to play a sound
pub fn play() {
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    // SAFETY: with SND_MEMORY the first value is the address of a WAV file in memory. Windows reads
    // it while the sound plays; `wav` is never changed or freed. No module is given.
    unsafe {
        PlaySoundW(wav().as_ptr().cast(), std::ptr::null_mut(), SND_ASYNC | SND_MEMORY | SND_NODEFAULT);
    }
}

#[cfg(all(not(windows), not(test)))]
pub fn play() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    std::thread::spawn(|| {
        let player = Command::new("aplay").args(["-q", "-"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        if let Ok(mut p) = player {
            if let Some(mut pipe) = p.stdin.take() {
                let _ = pipe.write_all(wav());
            }
            let _ = p.wait();
        }
    });
}

#[cfg(test)]
pub static PLAYED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
pub fn play() {
    assert_eq!(wav().len(), 44 + u32::from_le_bytes([wav()[40], wav()[41], wav()[42], wav()[43]]) as usize);
    PLAYED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}
