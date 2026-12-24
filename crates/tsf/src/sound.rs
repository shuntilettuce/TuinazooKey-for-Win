//! 巻物・パネル・ポモドーロの音。Mac版は音のファイルを持たず、その場で波形を作ってWAVにして鳴らす。
//! 波形の作り方はMac版のプログラム (x86-64の部分) を逆アセンブルして読み、同じ計算をここに写した。
//! どれも22050 Hz・モノラル・16bit。音量はMac版でNSSoundに渡していた値に、設定の音量バーの倍率を掛けて波形に入れる。

use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

const RATE: f64 = 22050.0;
const TAU: f64 = std::f64::consts::TAU;
const PI: f64 = std::f64::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cue {
    /// 巻物を開く (広げる)
    Unroll,
    /// 巻物を巻いて閉じる
    Rollup,
    /// 巻物が煙になって消える
    Poof,
    /// 巻物のボタン
    Click,
    /// パネル (手書き・絵文字・とらのまき) を閉じる
    PanelClose,
    /// ポモドーロ: 始める・止める・続ける (ひとつの音)
    PomoPing,
    /// ポモドーロ: 集中や休みが終わった (和音)
    PomoChange,
    /// ポモドーロ: 一区切り (ド・ミ・ソ)
    PomoComplete,
}

/// Mac版の乱数 (PCGのLCG)。上位をそのまま符号付きで [-1, 1) にする。
struct Noise(u64);
impl Noise {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(0x5851f42d4c957f2d).wrapping_add(0x14057b7ef767814f);
        (self.0 as i64) as f64 * (1.0 / 9223372036854775808.0)
    }
}

/// 紙のこすれる音。帯域を絞った雑音を6.5 Hzで揺らす (0.45秒)。
fn unroll() -> Vec<f64> {
    let n = 9922;
    let mut rng = Noise(0x9E3779B97F4A7C15);
    let (mut lo, mut hi) = (0.0, 0.0);
    (0..n)
        .map(|i| {
            let x = rng.next();
            let p = i as f64 / n as f64;
            lo += 0.05 * (x - lo);
            hi += 0.45 * (x - hi);
            let band = hi - lo;
            let wobble = 0.72 + 0.28 * (2.0 * p * PI * 6.5).sin();
            let attack = (p / 0.03).min(1.0);
            (1.0 - p).powf(1.2) * attack * wobble * band * 1.9
        })
        .collect()
}

/// 巻き上げる音。470 Hzから950 Hzへ上がる音 (0.55秒)。
fn rollup() -> Vec<f64> {
    let n = 12127;
    let mut ph = 0.0;
    (0..n)
        .map(|i| {
            let p = i as f64 / n as f64;
            let t = i as f64 / RATE;
            let glide = 1.0 - (-5.0 * t).exp();
            let vib = 1.0 + 0.025 * (TAU * 24.0 * t).sin();
            let f = vib * (470.0 + 480.0 * glide);
            ph += TAU * f / RATE;
            let v = ph.sin() + 0.12 * (2.0 * ph).sin() + 0.02 * (3.0 * ph).sin();
            let trem = 1.0 + 0.1 * (TAU * 24.0 * t - 0.9).sin();
            let attack = (t / 0.03).min(1.0);
            trem * (v * 0.5) * ((1.0 - p) * attack)
        })
        .collect()
}

/// 煙の音。短い雑音に、下がっていく音を少し混ぜる (0.22秒)。
fn poof() -> Vec<f64> {
    let n = 4851;
    let mut rng = Noise(0x243f6a8885a308d3);
    let mut lp = 0.0;
    (0..n)
        .map(|i| {
            let x = rng.next();
            let p = i as f64 / n as f64;
            let t = i as f64 / RATE;
            lp += 0.3 * (x - lp);
            let env = (PI * (p * 1.15).min(1.0)).sin().powf(1.2);
            let fall = 1.0 - p / 0.4;
            let gate = if p < 0.4 { fall } else { 0.0 };
            let tone = (TAU * (260.0 + 240.0 * fall) * t).sin() * 0.12 * gate;
            (tone + lp * 1.1) * env
        })
        .collect()
}

/// ボタンの音。550 Hzから170 Hzへすぐ落ちる短い音 (0.11秒)。
fn click() -> Vec<f64> {
    let n = 2425;
    let mut ph = 0.0;
    (0..n)
        .map(|i| {
            let p = i as f64 / n as f64;
            let t = i as f64 / RATE;
            let f = 170.0 + 380.0 * (-42.0 * t).exp();
            ph += TAU * f / RATE;
            let env = (1.0 - p) * (1.0 - p) * (t / 0.003).min(1.0);
            (ph.sin() + 0.22 * (2.0 * ph).sin()) * 0.55 * env
        })
        .collect()
}

/// パネルを閉じる音。880 Hzから590 Hzへ下がる短い音 (0.13秒)。
fn panel_close() -> Vec<f64> {
    let n = 2866;
    let mut ph = 0.0;
    (0..n)
        .map(|i| {
            let q = 1.0 - i as f64 / n as f64;
            let t = i as f64 / RATE;
            ph += TAU * (590.0 + 290.0 * q * q) / RATE;
            let env = (t / 0.006).min(1.0) * q.powf(1.8);
            (ph.sin() + 0.22 * (2.0 * ph).sin()) * 0.55 * env
        })
        .collect()
}

/// ポモドーロの合図。(始まり秒, 周波数, 長さ秒) の音を重ね、それぞれ (1 - 経過/長さ)^1.6で消す。
fn chime(notes: &[(f64, f64, f64)]) -> Vec<f64> {
    let end = notes.iter().map(|n| n.0 + n.2).fold(0.0, f64::max);
    let n = ((end + 0.05) * RATE) as usize;
    (0..n)
        .map(|i| {
            let t = i as f64 / RATE;
            let mut s = 0.0;
            for &(start, f, len) in notes {
                let d = t - start;
                if d >= 0.0 && d <= len {
                    s += (1.0 - d / len).powf(1.6) * (TAU * f * d).sin();
                }
            }
            s * 0.4
        })
        .collect()
}

fn wav(samples: &[f64], volume: f64) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut w = Vec::with_capacity(44 + data as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&(RATE as u32).to_le_bytes());
    w.extend_from_slice(&(RATE as u32 * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0 * volume) as i16;
        w.extend_from_slice(&v.to_le_bytes());
    }
    w
}

/// 音の波形 (音量を掛ける前)。
fn samples(c: Cue) -> &'static [f64] {
    static W: [OnceLock<Vec<f64>>; 8] = [const { OnceLock::new() }; 8];
    W[cue_index(c) as usize].get_or_init(|| match c {
        Cue::Unroll => unroll(),
        Cue::Rollup => rollup(),
        Cue::Poof => poof(),
        Cue::Click => click(),
        Cue::PomoPing => chime(&[(0.0, 659.3, 0.18)]),
        Cue::PomoChange => chime(&[(0.0, 1318.5, 0.55), (0.0, 987.8, 0.55)]),
        Cue::PomoComplete => chime(&[(0.0, 523.3, 0.35), (0.16, 659.3, 0.35), (0.32, 784.0, 0.6)]),
        Cue::PanelClose => panel_close(),
    })
}

/// Mac版の元の音量。
fn base(c: Cue) -> f64 {
    match c {
        Cue::Unroll => 0.25,
        Cue::Rollup | Cue::PanelClose => 0.5,
        Cue::Poof => 0.3,
        Cue::Click => 1.0,
        Cue::PomoPing | Cue::PomoChange | Cue::PomoComplete => 0.9,
    }
}

/// 音量バーの値 (0〜100、真ん中の50が元の音量) を掛けた音量。1.0より大きくはしない。
fn gain(c: Cue, bar: u32) -> f64 {
    (base(c) * bar.min(100) as f64 / 50.0).min(1.0)
}

fn cue_index(c: Cue) -> u8 {
    match c {
        Cue::Unroll => 0,
        Cue::Rollup => 1,
        Cue::Poof => 2,
        Cue::Click => 3,
        Cue::PomoPing => 4,
        Cue::PomoChange => 5,
        Cue::PomoComplete => 6,
        Cue::PanelClose => 7,
    }
}

/// 音量ごとのWAVを1度だけ作って残す (PlaySoundは鳴っている間バッファを読むため、捨てない)。
fn data(c: Cue, bar: u32) -> &'static [u8] {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static M: Mutex<Option<HashMap<(u8, u32), &'static [u8]>>> = Mutex::new(None);
    let mut g = M.lock().unwrap_or_else(|p| p.into_inner());
    g.get_or_insert_with(HashMap::new).entry((cue_index(c), bar)).or_insert_with(|| Box::leak(wav(samples(c), gain(c, bar)).into_boxed_slice()))
}

/// 音量バーの設定の名前。巻物とポモドーロで分かれる (本家2.873)。
fn volume_key(c: Cue) -> &'static str {
    match c {
        Cue::PomoPing | Cue::PomoChange | Cue::PomoComplete => "pomo_volume",
        _ => "maki_volume",
    }
}

/// 音量バーの値。まだ動かしていない時は、0.2.5までの設定 (`sound_volume`。100が元の音量) から同じ大きさになる値を出す。
pub fn volume(key: &str) -> i64 {
    use crate::settings::int_of;
    int_of(key, int_of("sound_volume", 100).clamp(0, 100) / 2).clamp(0, 100)
}

/// 鳴らす (待たない)。前の音が鳴っていれば止めて鳴らす。試験の間は鳴らさない。
pub fn play(c: Cue) {
    let bar = volume(volume_key(c)) as u32;
    if crate::ui::test_mode() {
        crate::diag(&format!("sound {c:?} {bar}"));
        return;
    }
    if bar == 0 {
        return;
    }
    let d = data(c, bar);
    unsafe {
        let _ = PlaySoundW(PCWSTR(d.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_and_range() {
        assert_eq!(unroll().len(), 9922);
        assert_eq!(rollup().len(), 12127);
        assert_eq!(poof().len(), 4851);
        assert_eq!(click().len(), 2425);
        for c in [Cue::Unroll, Cue::Rollup, Cue::Poof, Cue::Click, Cue::PanelClose, Cue::PomoPing, Cue::PomoChange, Cue::PomoComplete] {
            let w = data(c, 50);
            assert_eq!(&w[..4], b"RIFF");
            // 無音ではない
            assert!(w[44..].chunks(2).any(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() > 1000), "{c:?}");
            // 聞いて確かめる用: TZK_SOUND_DIRを付けるとWAVを書き出す
            if let Ok(dir) = std::env::var("TZK_SOUND_DIR") {
                std::fs::write(std::path::Path::new(&dir).join(format!("{c:?}.wav")), w).unwrap();
            }
        }
    }

    #[test]
    fn volume_bar() {
        let at = |c: Cue, bar: u32| {
            let w = data(c, bar);
            w[44..].chunks(2).map(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs()).max().unwrap() as f64
        };
        // 真ん中が元の音量、右端が2倍、左端が無音
        let mid = at(Cue::Unroll, 50);
        assert!((at(Cue::Unroll, 100) - mid * 2.0).abs() <= 2.0);
        assert!((at(Cue::Unroll, 25) - mid / 2.0).abs() <= 1.0);
        assert_eq!(at(Cue::Unroll, 0), 0.0);
        // 元の音量が大きい音は、1.0で止まる
        assert_eq!(gain(Cue::Click, 100), 1.0);
        assert_eq!(gain(Cue::PomoPing, 50), 0.9);
        assert_eq!(gain(Cue::PomoPing, 100), 1.0);
    }
}
