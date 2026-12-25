//! 声を聞き取るプログラム (tuinazookey-voice.exe)。声はこのPCの中だけで聞き取り、外へ送らない。
//!
//! 本体 (tuinazookey-host.exe) が、音声入力を始める時に起こす。標準入力で1行ずつ頼みを受け、標準出力に1行ずつ返す。
//!   頼み: words 読みUS表記RS… / start フィラーを落とすか(1・0) / stop / cancel
//!   返事: on (録音を始めた) / text 語… / end 語… / off (取り消した) / prepare (音の辞書を作っている) / fail mic・denied・engine
//! 項目はTAB、語はRS (0x1e)、語の中の項目はUS (0x1f) で区切る。語の項目は、表記・読み・品詞の左右の後ろに、
//! 聞き違いの候補の4つ組 (置き換わる表記・表記・読み・コストの差) が続く。
//! 標準入力が閉じたら終わる。使わない時間が続いても終わり、次は本体が起こし直す。

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod ears;
mod mic;
mod speech;

use ears::{Ears, Word};
use mic::{Fault, Mic};
use speech::Speech;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};

/// 使わない時間がこれだけ続いたら終わり、メモリを返す
const IDLE: Duration = Duration::from_secs(5 * 60);

enum Ask {
    Words(Vec<(String, String)>),
    Start { fillers: bool },
    Stop,
    Cancel,
    Quit,
}

fn parse(line: &str) -> Option<Ask> {
    let (name, rest) = line.split_once('\t').unwrap_or((line, ""));
    Some(match name {
        "words" => Ask::Words(rest.split('\x1e').filter_map(|w| w.split_once('\x1f')).map(|(r, s)| (r.to_string(), s.to_string())).collect()),
        "start" => Ask::Start { fillers: rest == "1" },
        "stop" => Ask::Stop,
        "cancel" => Ask::Cancel,
        _ => return None,
    })
}

fn line(w: &Word) -> String {
    // 1行で送るので、改行は別の字に置き換える
    let mut s = format!("{}\x1f{}\x1f{}\x1f{}", w.text, w.reading, w.lid, w.rid).replace('\n', "\x1d");
    for o in &w.others {
        s += &format!("\x1f{}\x1f{}\x1f{}\x1f{}", o.was, o.text, o.reading, o.cost);
    }
    s
}

fn say(head: &str, words: &[Word]) {
    let v: Vec<String> = words.iter().map(line).collect();
    let mut o = std::io::stdout().lock();
    // 本体がいなくなったら、書けないので終わる
    if writeln!(o, "{head}\t{}", v.join("\x1e")).and_then(|_| o.flush()).is_err() {
        std::process::exit(0);
    }
}

struct Session {
    mic: Mic,
    speech: Speech,
    fillers: bool,
}

impl Session {
    fn shown(&self, w: Vec<Word>) -> Vec<Word> {
        if self.fillers {
            speech::drop_fillers(w)
        } else {
            w
        }
    }
}

fn serve(assets: PathBuf, cache: PathBuf) {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for l in std::io::stdin().lock().lines() {
            let Ok(l) = l else { break };
            if let Some(a) = parse(&l) {
                let _ = tx.send(a);
            }
        }
        let _ = tx.send(Ask::Quit);
    });
    // 録音は、モデルを読み終わる前から始める
    let (etx, erx) = channel();
    std::thread::spawn(move || {
        let _ = etx.send(Ears::open(&assets, &cache, &|| say("prepare", &[])));
    });
    let mut ears: Option<Ears> = None;
    let mut words = Vec::new();
    let mut now: Option<Session> = None;
    let mut used = Instant::now();
    loop {
        let ask = match rx.recv_timeout(if now.is_some() { Duration::from_millis(30) } else { Duration::from_secs(5) }) {
            Ok(a) => Some(a),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        // 話し終えた時は、モデルを読み終わるまで待つ
        if ears.is_none() {
            let got = if matches!(ask, Some(Ask::Stop)) { erx.recv().ok() } else { erx.try_recv().ok() };
            match got {
                Some(Ok(mut e)) => {
                    e.set_words(&words);
                    ears = Some(e);
                }
                Some(Err(m)) => {
                    eprintln!("{m}");
                    say("fail\tengine", &[]);
                    return;
                }
                None => {}
            }
        }
        match ask {
            Some(Ask::Words(w)) => {
                if let Some(e) = &mut ears {
                    e.set_words(&w);
                }
                words = w;
            }
            Some(Ask::Start { fillers }) => match Mic::start() {
                Ok(mic) => {
                    now = Some(Session { mic, speech: Speech::default(), fillers });
                    say("on", &[]);
                }
                Err(f) => say(if f == Fault::Denied { "fail\tdenied" } else { "fail\tmic" }, &[]),
            },
            Some(Ask::Stop) => {
                if let (Some(s), Some(e)) = (now.take(), &mut ears) {
                    let Session { mic, mut speech, fillers } = s;
                    speech.push(&mic.finish());
                    let w = speech.finish(&mut |p| e.hear(p).0);
                    say("end", &if fillers { speech::drop_fillers(w) } else { w });
                }
            }
            Some(Ask::Cancel) => {
                now = None;
                say("off", &[]);
            }
            Some(Ask::Quit) => return,
            None => {}
        }
        if let Some(s) = &mut now {
            used = Instant::now();
            s.speech.push(&s.mic.take());
            if let Some(e) = &mut ears {
                if s.speech.step(&mut |p| e.hear(p).0) {
                    say("text", &s.shown(s.speech.words()));
                }
            }
        } else if used.elapsed() > IDLE {
            return;
        }
    }
}

/// 開発用: wavを聞き取って、かかった時間と一緒に出す。TZK_VOICE_LINES があれば、本体へ送る形の行で出す。
fn bench(a: &[String]) {
    let mut e = Ears::open(&PathBuf::from(&a[0]), &PathBuf::from(&a[1]), &|| {}).unwrap();
    // TZK_VOICE_WORDS: 優先する語の表 (1行に「読み TAB 表記」)
    if let Some(t) = std::env::var_os("TZK_VOICE_WORDS").and_then(|f| std::fs::read_to_string(f).ok()) {
        let w: Vec<(String, String)> = t.lines().filter_map(|l| l.split_once('\t')).map(|(r, s)| (r.into(), s.into())).collect();
        e.set_words(&w);
    }
    for f in &a[2..] {
        let pcm = mic::read_wav(f);
        let t = Instant::now();
        let mut ms = [0.0; 2];
        let mut s = Speech::default();
        s.push(&pcm);
        let w = s.finish(&mut |p| {
            let (w, t) = e.hear(p);
            ms = t;
            w
        });
        let j = |g: fn(&Word) -> &str| w.iter().map(g).collect::<Vec<_>>().join("|");
        let name = f.rsplit(['/', '\\']).next().unwrap().trim_end_matches(".wav");
        if std::env::var_os("TZK_VOICE_LINES").is_some() {
            println!("{name}\t{}", w.iter().map(line).collect::<Vec<_>>().join("\x1e"));
            continue;
        }
        println!("{name}\t{:.1}\t{:.0}\t{:.0}\t{}\t{}\t{}", pcm.len() as f32 / ears::RATE as f32, ms[0], ms[1], t.elapsed().as_millis(), j(|w| &w.text), j(|w| &w.reading));
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(|s| s.as_str()) {
        Some("--serve") if a.len() == 3 => serve(a[1].clone().into(), a[2].clone().into()),
        Some("--wav") if a.len() > 3 => bench(&a[1..]),
        _ => {}
    }
}
