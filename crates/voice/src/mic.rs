//! マイクの録音 (waveIn、16kHz・モノラル・16ビット)。試験ではwavを同じ速さで流す。

use crate::ears::RATE;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;

/// 1つの入れ物の長さ (50ミリ秒)。長いと、離した直前の声が届くのが遅れる
const CHUNK: usize = RATE / 20;
const CHUNKS: usize = 16;

pub struct Mic {
    pcm: Arc<Mutex<Vec<f32>>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// 録音を始められなかった理由。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fault {
    /// Windowsの設定で、アプリからマイクを使えない
    Denied,
    /// マイクが無いか、開けない
    Unavailable,
}

/// Windowsの設定「プライバシーとセキュリティ」→「マイク」で止められているか。
fn denied() -> bool {
    let off = |root: HKEY, path: windows::core::PCWSTR| unsafe {
        let mut buf = [0u16; 16];
        let mut n = std::mem::size_of_val(&buf) as u32;
        RegGetValueW(root, path, w!("Value"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut n)).is_ok() && buf.starts_with(&[b'D' as u16, b'e' as u16, b'n' as u16, b'y' as u16])
    };
    let top = w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone");
    off(HKEY_LOCAL_MACHINE, top) || off(HKEY_CURRENT_USER, top) || off(HKEY_CURRENT_USER, w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\NonPackaged"))
}

impl Mic {
    pub fn start() -> Result<Mic, Fault> {
        let pcm = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (p, s) = (pcm.clone(), stop.clone());
        if let Ok(f) = std::env::var("TZK_VOICE_WAV") {
            let all = read_wav(&f);
            let thread = std::thread::spawn(move || play(&all, &p, &s));
            return Ok(Mic { pcm, stop, thread: Some(thread) });
        }
        if denied() {
            return Err(Fault::Denied);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || unsafe { record(&p, &s, &tx) });
        match rx.recv() {
            Ok(true) => Ok(Mic { pcm, stop, thread: Some(thread) }),
            _ => Err(Fault::Unavailable),
        }
    }

    /// 前に取ってからの録音を取り出す。
    pub fn take(&self) -> Vec<f32> {
        std::mem::take(&mut self.pcm.lock().unwrap())
    }

    /// 録音を止めて、残りを取り出す。
    pub fn finish(mut self) -> Vec<f32> {
        self.halt();
        self.take()
    }

    fn halt(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        self.halt();
    }
}

unsafe fn record(pcm: &Mutex<Vec<f32>>, stop: &AtomicBool, started: &std::sync::mpsc::Sender<bool>) {
    let Ok(ev) = CreateEventW(None, false, false, None) else { return };
    let f = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 1, nSamplesPerSec: RATE as u32, nAvgBytesPerSec: RATE as u32 * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
    let mut h = HWAVEIN::default();
    if waveInOpen(Some(&mut h), WAVE_MAPPER, &f, ev.0 as usize, 0, CALLBACK_EVENT) != 0 {
        let _ = CloseHandle(ev);
        return;
    }
    let size = std::mem::size_of::<WAVEHDR>() as u32;
    let mut bufs = vec![vec![0i16; CHUNK]; CHUNKS];
    let mut hdrs: Vec<WAVEHDR> = bufs.iter_mut().map(|b| WAVEHDR { lpData: windows::core::PSTR(b.as_mut_ptr() as _), dwBufferLength: CHUNK as u32 * 2, ..Default::default() }).collect();
    let mut ok = true;
    for d in &mut hdrs {
        ok &= waveInPrepareHeader(h, d, size) == 0 && waveInAddBuffer(h, d, size) == 0;
    }
    ok = ok && waveInStart(h) == 0;
    let _ = started.send(ok);
    let take = |d: &WAVEHDR| {
        let s = std::slice::from_raw_parts(d.lpData.0 as *const i16, d.dwBytesRecorded as usize / 2);
        pcm.lock().unwrap().extend(s.iter().map(|&v| v as f32 / 32768.0));
    };
    let mut at = 0;
    while ok && !stop.load(Ordering::SeqCst) {
        WaitForSingleObject(ev, 50);
        while (&raw const hdrs[at].dwFlags).read_volatile() & WHDR_DONE != 0 {
            take(&hdrs[at]);
            hdrs[at].dwFlags &= !WHDR_DONE;
            hdrs[at].dwBytesRecorded = 0;
            // マイクを抜かれた時など
            if waveInAddBuffer(h, &mut hdrs[at], size) != 0 {
                ok = false;
                break;
            }
            at = (at + 1) % CHUNKS;
        }
    }
    // 溜めている途中の声も受け取る
    waveInReset(h);
    for i in 0..CHUNKS {
        let d = &hdrs[(at + i) % CHUNKS];
        if d.dwFlags & WHDR_DONE != 0 && d.dwBytesRecorded > 0 {
            take(d);
        }
    }
    for d in &mut hdrs {
        waveInUnprepareHeader(h, d, size);
    }
    waveInClose(h);
    let _ = CloseHandle(ev);
}

/// 試験用: 1秒黙ってから、wavを声を出しているのと同じ速さで流す。終わったら無音を流し続ける。
fn play(all: &[f32], pcm: &Mutex<Vec<f32>>, stop: &AtomicBool) {
    let t = Instant::now();
    let mut at = 0;
    while !stop.load(Ordering::SeqCst) {
        let n = (t.elapsed().as_secs_f64() * RATE as f64) as usize;
        let mut p = pcm.lock().unwrap();
        p.extend((at..n).map(|i| i.checked_sub(RATE).and_then(|i| all.get(i)).copied().unwrap_or(0.0)));
        drop(p);
        at = n;
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// 16kHz・モノラル・16ビットのwavを読む。
pub fn read_wav(path: &str) -> Vec<f32> {
    let b = std::fs::read(path).unwrap_or_default();
    let mut at = 12;
    while at + 8 <= b.len() {
        let n = u32::from_le_bytes([b[at + 4], b[at + 5], b[at + 6], b[at + 7]]) as usize;
        if &b[at..at + 4] == b"data" {
            let end = (at + 8 + n).min(b.len());
            return b[at + 8..end].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
        }
        at += 8 + n + n % 2;
    }
    Vec::new()
}
