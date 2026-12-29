//! 音声入力の本体側。聞き取るプログラム (tuinazookey-voice.exe) を起こして、アプリのDLLとの間をつなぐ。
//!
//! マイクは1つなので、聞き取りも1度に1つ。始めたつなぎ (DLL) だけが様子を聞ける。
//! 声も聞き取った文もこのPCの外には出さず、ファイルにも書かない。

use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::Mutex;
use tzk_core::wire::voice::{note, op, phase};
use tzk_core::{Heard, Misheard};

use crate::shared;

/// 優先して聞き取らせる登録語の上限 (本家2.873と同じ)
const HINTS: usize = 60;

struct Ear {
    /// 動いているプログラムへの口。終わったらNone
    to: Option<ChildStdin>,
    /// 起こすたびに進む番号 (前のプログラムの返事を見分ける)
    run: u64,
    /// 始めたつなぎの番号
    owner: u64,
    phase: u8,
    note: u8,
    words: Vec<Heard>,
    /// 取り消しの返事を、あと何回待つか。それまでに届く物は取り消す前の物
    skip: u32,
    /// 最後まで聞き取り終わった
    ended: bool,
    last: Vec<Heard>,
}

static EAR: Mutex<Ear> = Mutex::new(Ear { to: None, run: 0, owner: 0, phase: phase::IDLE, note: note::NONE, words: Vec::new(), skip: 0, ended: false, last: Vec::new() });

/// DLLへの返事。putがあれば、それを未確定の文に入れる。
pub struct Answer {
    pub phase: u8,
    pub note: u8,
    pub text: String,
    pub put: Option<Vec<Heard>>,
}

fn ear() -> std::sync::MutexGuard<'static, Ear> {
    EAR.lock().unwrap_or_else(|p| p.into_inner())
}

/// 送る字から、区切りに使う字を除く。
fn plain(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

/// 本家2.877が登録語の後に渡している語のうち、ついなちゃん辞書に無い物。読みはジャンル辞書から引く。
const BUILT_IN: &str = "方相氏 追儺式 紅冨台寺 ついなちゃん 如月庵 TUINAZIK TuinazooKey 高遠咲 ニャンスケ 合同会社如月庵 狐面党 門脇舞以 結月ゆかり 紲星あかり \
    方相面 鬼やらい 修正会 吉田神社 神田明神 平安神宮 長浜八幡宮 伊佐須美神社 江馬務 陰陽寮 付喪神 一本だたら 見越入道";
/// 初めから渡す語の読みの最短。これより短いと「前鬼」が「前期」を取るように、同じ音の普通の語が出なくなる
const BUILT_IN_MIN: usize = 5;
/// 短くても、同じ音の普通の語が無いので渡す語
const BUILT_IN_SHORT: &str = "追儺";

/// 優先して聞き取らせる語。登録語を新しい順に60語まで、その後に初めから入れる語。
/// 1〜2字のかなだけの語は、別の語の一部を取ってしまうので渡さない (本家2.873と同じ)。
fn hints(user: &[tzk_core::store::UserWord], data: &tzk_core::data::Data) -> String {
    let short_kana = |s: &str| s.chars().count() <= 2 && s.chars().all(tzk_core::text::is_kana);
    let mut v: Vec<(String, String)> = user.iter().rev().filter(|w| !short_kana(&w.surface)).take(HINTS).map(|w| (plain(&w.reading), plain(&w.surface))).collect();
    let mut more: Vec<(String, String)> = data
        .genre
        .iter()
        .flat_map(|(r, ws)| ws.iter().map(move |w| (r, w)))
        .filter(|(r, w)| w.surface == BUILT_IN_SHORT || (r.chars().count() >= BUILT_IN_MIN && (w.genre == "ついなちゃん" || BUILT_IN.split_whitespace().any(|b| b == w.surface))))
        .map(|(r, w)| (plain(r), plain(w.surface.trim_matches(['【', '】']))))
        .filter(|w| !v.contains(w))
        .collect();
    more.sort();
    more.dedup();
    v.extend(more);
    v.iter().map(|(r, s)| format!("{r}\x1f{s}")).collect::<Vec<_>>().join("\x1e")
}

impl Ear {
    fn send(&mut self, line: &str) -> bool {
        let ok = self.to.as_mut().is_some_and(|p| writeln!(p, "{line}").and_then(|_| p.flush()).is_ok());
        if !ok {
            self.to = None;
        }
        ok
    }

    fn clear(&mut self) {
        self.phase = phase::IDLE;
        self.note = note::NONE;
        self.words.clear();
        self.ended = false;
    }

    /// 聞き取るのをやめる。
    fn cancel(&mut self) {
        if self.phase != phase::IDLE && !self.ended && self.send("cancel") {
            self.skip += 1;
        }
        self.clear();
    }

    fn start(&mut self, owner: u64) {
        self.cancel();
        let words = hints(&shared::user_words_cached(), shared::data());
        let fillers = crate::settings::bool_of("voice_fillers", true) as u8;
        // 使わない時間が続くとプログラムは終わる。書けなければ起こし直す
        let ask = format!("words\t{words}\nstart\t{fillers}");
        if !self.send(&ask) && !(self.spawn() && self.send(&ask)) {
            self.note = note::NO_ENGINE;
            return;
        }
        self.owner = owner;
        self.phase = phase::STARTING;
    }

    fn spawn(&mut self) -> bool {
        let exe = shared::dll_dir().join("tuinazookey-voice.exe");
        let child = Command::new(&exe)
            .arg("--serve")
            .arg(shared::bundle_dir("assets"))
            .arg(shared::cache_dir())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0)
            .spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => {
                shared::log(&format!("voice: {} を起こせない {e}", exe.display()));
                return false;
            }
        };
        self.run += 1;
        self.skip = 0;
        self.to = child.stdin.take();
        let run = self.run;
        let out = child.stdout.take();
        std::thread::spawn(move || {
            for l in out.map(BufReader::new).into_iter().flat_map(|r| r.lines()).map_while(|l| l.ok()) {
                let mut e = ear();
                if e.run == run {
                    e.got(&l);
                }
            }
            let _ = child.wait();
            let mut e = ear();
            if e.run == run {
                e.to = None;
                if e.phase != phase::IDLE && !e.ended {
                    e.clear();
                    e.note = note::NO_ENGINE;
                }
            }
        });
        true
    }

    /// プログラムからの1行。
    fn got(&mut self, line: &str) {
        let (head, rest) = line.split_once('\t').unwrap_or((line, ""));
        if self.skip > 0 {
            if head == "off" {
                self.skip -= 1;
            }
            return;
        }
        if self.phase == phase::IDLE || self.ended {
            return;
        }
        match head {
            "on" => {
                if self.phase == phase::STARTING {
                    self.phase = phase::LISTENING;
                }
            }
            "prepare" => self.note = note::PREPARING,
            "text" | "end" => {
                self.note = note::NONE;
                self.words = rest.split('\x1e').filter_map(word).collect();
                self.ended = head == "end";
            }
            "fail" => {
                self.clear();
                self.note = match rest.trim_end() {
                    "mic" => note::NO_MIC,
                    "denied" => note::DENIED,
                    _ => note::NO_ENGINE,
                };
            }
            _ => {}
        }
    }

    /// 聞き取った文を渡して、初めに戻る。
    fn put(&mut self) -> Answer {
        let words = std::mem::take(&mut self.words);
        self.clear();
        let has = |f: fn(char) -> bool| words.iter().any(|w| w.text.chars().any(f));
        // 記号と改行は、そう言った時にしか出ないので、それだけでも入れる
        if !has(|c| c == '\n' || !c.is_whitespace()) {
            return Answer { phase: phase::IDLE, note: note::NOTHING, text: String::new(), put: None };
        }
        // 記号や改行だけの声で、履歴の文を消さない
        if has(char::is_alphanumeric) {
            self.last = words.clone();
        }
        Answer { phase: phase::IDLE, note: note::PUT, text: String::new(), put: Some(words) }
    }
}

fn word(s: &str) -> Option<Heard> {
    let s = s.replace('\x1d', "\n");
    let mut f = s.split('\x1f');
    let mut w = Heard { text: f.next()?.into(), reading: f.next()?.into(), lid: f.next()?.parse().ok()?, rid: f.next()?.parse().ok()?, others: Vec::new() };
    while let (Some(was), Some(text), Some(reading), Some(cost)) = (f.next(), f.next(), f.next(), f.next()) {
        w.others.push(Misheard { was: was.into(), text: text.into(), reading: reading.into(), cost: cost.parse().ok()? });
    }
    Some(w)
}

/// つなぎownerからの頼み。
pub fn ask(owner: u64, what: u8) -> Answer {
    let mut e = ear();
    if what == op::START {
        e.start(owner);
    } else if what == op::RECALL {
        let put = e.last.clone();
        let note = if put.is_empty() { note::NOTHING } else { note::PUT };
        return Answer { phase: phase::IDLE, note, text: String::new(), put: (!put.is_empty()).then_some(put) };
    } else if e.owner != owner {
        // 別のアプリが聞き取りを始めた
        return Answer { phase: phase::IDLE, note: note::NONE, text: String::new(), put: None };
    }
    match what {
        op::STOP if e.phase == phase::LISTENING => {
            e.phase = phase::FINISHING;
            e.send("stop");
        }
        op::STOP | op::CANCEL => e.cancel(),
        op::TAKE => {
            if e.phase != phase::IDLE && !e.ended && e.send("cancel") {
                e.skip += 1;
            }
            return e.put();
        }
        _ => {}
    }
    if e.ended {
        return e.put();
    }
    let text = e.words.iter().map(|w| w.text.as_str()).collect();
    let note = e.note;
    if e.phase == phase::IDLE {
        e.note = note::NONE;
    }
    Answer { phase: e.phase, note, text, put: None }
}

/// つなぎが切れた。そのつなぎが始めた聞き取りはやめる。
pub fn leave(owner: u64) {
    let mut e = ear();
    if e.owner == owner {
        e.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Ear {
        Ear { to: None, run: 0, owner: 1, phase: phase::STARTING, note: note::NONE, words: Vec::new(), skip: 0, ended: false, last: Vec::new() }
    }

    #[test]
    fn lines_from_the_ear() {
        let mut e = fresh();
        e.got("prepare\t");
        assert_eq!(e.note, note::PREPARING);
        e.got("on\t");
        assert_eq!(e.phase, phase::LISTENING);
        e.got("text\t今日\x1fきょう\x1f5\x1f6\x1eは\x1fは\x1f7\x1f8");
        assert_eq!(e.words.len(), 2);
        assert_eq!(e.words[1], Heard { text: "は".into(), reading: "は".into(), lid: 7, rid: 8, others: Vec::new() });
        // 語の後ろに、聞き違いの候補が4つ組で続く
        e.got("end\t今日\x1fきょう\x1f5\x1f6\x1f今日\x1f京\x1fけい\x1f300\x1f今日は\x1f教派\x1fきょうは\x1f900");
        assert!(e.ended);
        let put = e.put().put.unwrap();
        assert_eq!(put.len(), 1);
        assert_eq!(put[0].others[1], Misheard { was: "今日は".into(), text: "教派".into(), reading: "きょうは".into(), cost: 900 });
        assert_eq!((e.phase, e.last.len()), (phase::IDLE, 1));
    }

    /// 取り消す前の声の返事が、次の聞き取りに混ざらない
    #[test]
    fn late_lines_are_dropped() {
        let mut e = fresh();
        e.skip = 1;
        e.got("on\t");
        e.got("text\t前\x1fまえ\x1f5\x1f6");
        assert_eq!((e.phase, e.words.len()), (phase::STARTING, 0));
        e.got("off\t");
        e.got("on\t");
        assert_eq!(e.phase, phase::LISTENING);
    }

    #[test]
    fn marks_alone_are_put_but_not_kept() {
        let mut e = fresh();
        let mut say = |s: &str| {
            e.words = vec![Heard { text: s.into(), ..Default::default() }];
            let a = e.put();
            assert_eq!(a.note, if a.put.is_some() { note::PUT } else { note::NOTHING });
            (a.put.is_some(), e.last.first().map_or(String::new(), |w| w.text.clone()))
        };
        assert_eq!(say("！"), (true, String::new()));
        assert_eq!(say("木"), (true, "木".into()));
        for s in ["！", "。", "\n"] {
            assert_eq!(say(s), (true, "木".into()));
        }
        assert_eq!(say(""), (false, "木".into()));
        assert_eq!(word("\x1d\x1f\x1d\x1f0\x1f0").unwrap().text, "\n");
    }

    #[test]
    fn newest_words_first() {
        let w = |r: &str, s: &str| tzk_core::store::UserWord { reading: r.into(), surface: s.into(), kind: "名詞".into(), ..Default::default() };
        let mut v: Vec<_> = (0..70).map(|i| w("ご", &format!("語{i}"))).collect();
        v.push(w("あ", "あ"));
        let h = hints(&v, &tzk_core::data::Data::empty());
        assert!(h.starts_with("ご\x1f語69\x1e"));
        assert_eq!(h.split('\x1e').count(), HINTS);
        // 登録語の後に、辞書から引いた決まった語
        let g = |s: &str, genre: &'static str| vec![tzk_core::data::GenreWord { surface: s.into(), hint: String::new(), genre }];
        let mut d = tzk_core::data::Data::empty();
        d.genre.insert("ついな".into(), g("追儺", "方相氏"));
        d.genre.insert("ぜんき".into(), g("前鬼", "ついなちゃん"));
        d.genre.insert("ほうそうし".into(), g("方相氏", "方相氏"));
        assert_eq!(hints(&v[..1], &d), "ご\x1f語0\x1eついな\x1f追儺\x1eほうそうし\x1f方相氏");
    }
}
