/// Whether MP3 sound begins here, with nothing but zeros before it: two frames in a row, or one that ends the sound.
pub fn is_mp3(sound: &[u8]) -> bool {
    let Some(start) = sound.iter().position(|byte| *byte != 0) else { return false };
    let frame = &sound[start..];
    let Some(length) = frame_length(frame) else { return false };
    match frame.get(length..) {
        Some([]) => true,
        // Version, layer and sample rate do not change within a file.
        Some(next) => {
            frame_length(next).is_some() && next[1] & 0xfe == frame[1] & 0xfe && next[2] & 0x0c == frame[2] & 0x0c
        }
        None => false,
    }
}

/// Of a frame of layer III with a known bitrate.
fn frame_length(frame: &[u8]) -> Option<usize> {
    const KBITS: [usize; 14] = [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
    const KBITS_LOW: [usize; 14] = [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];

    let &[0xff, kind, rates, _, ..] = frame else { return None };
    if kind & 0xe6 != 0xe2 {
        return None;
    }
    let (kbits, samples, divisor) = match kind >> 3 & 3 {
        3 => (KBITS, 144, 1),
        2 => (KBITS_LOW, 72, 2),
        0 => (KBITS_LOW, 72, 4),
        _ => return None,
    };
    let kbits = kbits.get(usize::from(rates >> 4).checked_sub(1)?)?;
    let rate = [44_100, 48_000, 32_000].get(usize::from(rates >> 2 & 3))? / divisor;
    Some(samples * kbits * 1000 / rate + usize::from(rates >> 1 & 1))
}
