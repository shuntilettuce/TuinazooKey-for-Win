//! 本物のエンジンとデータで、キーを打った時の動きを確かめる。

use crate::compose::*;
use crate::data::Data;
use crate::romaji::Table;
use crate::store::{History, UserWord};
use crate::text::u16len;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use tzk_kkc::Engine;
use tzk_zenz::Selected;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

thread_local! {
    /// 使うエンジンの番号。長い試験を並べて流す時だけ分ける
    static ENGINE_NO: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn engine() -> &'static Mutex<Engine> {
    static E: [OnceLock<Mutex<Engine>>; 4] = [const { OnceLock::new() }; 4];
    E[ENGINE_NO.get()].get_or_init(|| {
        let a = root().join("assets");
        let idx = std::env::temp_dir().join("tzk_test_lex.idx");
        Mutex::new(Engine::open(&a.join("kkc_lex_clean.bin"), &a.join("shuntelligence-open-S9.bin"), Some(&idx)).unwrap())
    })
}

fn data() -> &'static Data {
    static D: OnceLock<Data> = OnceLock::new();
    D.get_or_init(|| Data::load(&root().join("data")))
}

struct Rig {
    c: Composer,
    hist: History,
    table: Table,
    cfg: Config,
    user: Vec<UserWord>,
    out: String,
    zenz: Option<tzk_zenz::Zenz>,
}

impl Rig {
    fn new() -> Rig {
        let mut cfg = Config::default();
        // 昔の試験の期待値を変えないよう、Rig では既定で zenz を切る
        cfg.zenz = false;
        Rig { c: Composer::new(), hist: History::memory(), table: Table::standard(), cfg, user: Vec::new(), out: String::new(), zenz: None }
    }
    fn key_both(&mut self, k: Key, m: Mods, defer: bool) -> bool {
        let mut e = engine().lock().unwrap();
        let left = self.out.clone();
        let mut s = Services {
            engine: Some(&mut e),
            data: data(),
            hist: &mut self.hist,
            table: &self.table,
            cfg: &self.cfg,
            user: &self.user,
            left: &left,
            right: "",
            typed: None,
            zenz: self.zenz.as_mut(),
            zenz_defer: defer,
        };
        let r = self.c.key(k, m, &mut s);
        if let Some(t) = self.c.take_commit() {
            self.out.push_str(&t);
        }
        r
    }
    fn key_m(&mut self, k: Key, m: Mods) -> bool {
        self.key_both(k, m, false)
    }
    fn key(&mut self, k: Key) -> bool {
        self.key_m(k, Mods::default())
    }
    fn key_defer(&mut self, k: Key) -> bool {
        self.key_both(k, Mods::default(), true)
    }
    fn typ(&mut self, s: &str) {
        for ch in s.chars() {
            self.key(Key::Char(ch));
        }
    }
    fn typ_defer(&mut self, s: &str) {
        for ch in s.chars() {
            self.key_defer(Key::Char(ch));
        }
    }
    fn reset_state(&mut self) {
        self.c = Composer::new();
        self.hist = History::memory();
        self.out.clear();
    }
    fn make_job(&mut self) -> Option<ZenzJob> {
        let mut e = engine().lock().unwrap();
        let left = self.out.clone();
        let mut s = Services {
            engine: Some(&mut e),
            data: data(),
            hist: &mut self.hist,
            table: &self.table,
            cfg: &self.cfg,
            user: &self.user,
            left: &left,
            right: "",
            typed: None,
            zenz: self.zenz.as_mut(),
            zenz_defer: false,
        };
        self.c.zenz_job(&mut s)
    }
    fn select_job(&mut self, job: &ZenzJob) -> Selected {
        self.zenz.as_mut().expect("zenz").select(&job.left, &job.right, &job.reading, &job.nbest, job.limit)
    }
    fn apply_selected(&mut self, job: &ZenzJob, sel: &Selected) -> bool {
        let mut e = engine().lock().unwrap();
        let left = self.out.clone();
        let mut s = Services {
            engine: Some(&mut e),
            data: data(),
            hist: &mut self.hist,
            table: &self.table,
            cfg: &self.cfg,
            user: &self.user,
            left: &left,
            right: "",
            typed: None,
            zenz: self.zenz.as_mut(),
            zenz_defer: false,
        };
        self.c.apply_zenz(job, sel, &mut s)
    }
    fn refine_now(&mut self) -> bool {
        let Some(job) = self.make_job() else { return false };
        let sel = self.select_job(&job);
        self.apply_selected(&job, &sel)
    }
    fn view(&self) -> View {
        self.c.view(&self.cfg)
    }
    fn hear(&mut self, words: &str) {
        self.hear_words(&heard(words));
    }
    fn hear_words(&mut self, words: &[Heard]) {
        let mut e = engine().lock().unwrap();
        let left = self.out.clone();
        let mut s = Services {
            engine: Some(&mut e),
            data: data(),
            hist: &mut self.hist,
            table: &self.table,
            cfg: &self.cfg,
            user: &self.user,
            left: &left,
            right: "",
            typed: None,
            zenz: self.zenz.as_mut(),
            zenz_defer: false,
        };
        self.c.hear(words, &mut s);
    }
}

#[test]
fn live_conversion_and_commit() {
    let mut r = Rig::new();
    r.typ("kyouhaiitenkidesu");
    assert_eq!(r.view().text, "今日はいい天気です");
    r.key(Key::Enter);
    assert_eq!(r.out, "今日はいい天気です");
    assert!(r.c.is_empty());
}

#[test]
fn live_shows_pending_romaji() {
    let mut r = Rig::new();
    r.typ("nihongok");
    assert_eq!(r.view().text, "日本語k");
    r.key(Key::Backspace);
    assert_eq!(r.view().text, "日本語");
}

#[test]
fn kana_mode_without_live() {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("kyouha");
    assert_eq!(r.view().text, "きょうは");
    r.key(Key::Enter);
    assert_eq!(r.out, "きょうは");
}

#[test]
fn convert_splits_clauses_and_moves_focus() {
    // ライブ変換がオフの時: 1回目のSpaceは変換した形だけ、2回目で一覧を開く
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("watashinonamaehanakanodesu");
    r.key(Key::Space);
    let v = r.view();
    assert!(v.text.ends_with("名前は中野です"), "{}", v.text);
    assert!(v.cands.is_none());
    r.key(Key::Space);
    let v = r.view();
    assert_eq!(v.cands.as_ref().unwrap().sel, 0);
    assert_eq!(v.spans[0].kind, SpanKind::Focus);
    assert!(v.spans[0].len < u16len(&v.text), "先頭の文節だけを選ぶ: {:?}", v.spans);
    assert!(v.text.ends_with("名前は中野です"), "{}", v.text);
    // →で決めて次の文節へ、←で戻る
    r.key(Key::Right);
    let w = r.view();
    assert_eq!(w.spans[0].kind, SpanKind::Converted);
    assert_eq!(w.spans[1].kind, SpanKind::Focus);
    r.key(Key::Left);
    assert_eq!(r.view().spans[0].kind, SpanKind::Focus);
    // 最後まで決めると、続けて打てる
    for _ in 0..8 {
        r.key(Key::Right);
    }
    assert!(r.view().cands.is_none());
    r.typ("ka");
    assert_eq!(r.out, "");
    r.key(Key::Enter);
    assert!(r.out.ends_with("中野ですか"), "{}", r.out);
}

#[test]
fn resize_clause_reconverts() {
    let mut r = Rig::new();
    r.typ("kokodehakimonowonugu");
    r.key(Key::Space);
    let before = r.view();
    r.key_m(Key::Left, Mods { shift: true, ctrl: false });
    let after = r.view();
    assert_ne!(after.spans[0].len, before.spans[0].len, "{:?} / {:?}", before, after);
    assert_eq!(after.reading, before.reading);
    // 区切りを動かした後は、その長さの候補だけになる。Ctrl+Oで伸ばして戻せる
    r.key_m(Key::Char('o'), Mods { shift: false, ctrl: true });
    assert_eq!(r.view().spans[0].len, before.spans[0].len);
}

#[test]
fn escape_returns_to_reading() {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("kanji");
    r.key(Key::Space);
    let shown = r.view().text;
    assert_ne!(shown, "かんじ");
    r.key(Key::Space);
    assert!(r.view().cands.is_some());
    // 一覧 → 変換した形 → 読み → 消す
    r.key(Key::Escape);
    assert!(r.view().cands.is_none());
    assert_eq!(r.view().text, shown);
    r.key(Key::Escape);
    assert_eq!(r.view().text, "かんじ");
    r.key(Key::Escape);
    assert!(r.c.is_empty());
    assert_eq!(r.out, "");
}

#[test]
fn typing_during_conversion_commits() {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("kanji");
    r.key(Key::Space);
    let shown = r.view().text;
    r.typ("wo");
    assert_eq!(r.out, shown);
    assert_eq!(r.view().text, "を");
}

#[test]
fn number_key_selects() {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("hashi");
    r.key(Key::Space);
    r.key(Key::Space);
    let items = r.view().cands.unwrap().items;
    let third = items[2].text.clone();
    // 数字で決めても確定はしない (続けて打てる)
    r.key(Key::Char('3'));
    assert_eq!((r.out.as_str(), r.view().text.as_str()), ("", third.as_str()));
    r.typ("wo");
    r.key(Key::Enter);
    assert_eq!(r.out, format!("{third}を"));
}

#[test]
fn learning_moves_choice_first() {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("hashi");
    r.key(Key::Space);
    let top = r.view().text;
    r.key(Key::Space);
    r.key(Key::Space);
    let picked = r.view().cands.unwrap().items[1].text.clone();
    assert_ne!(top, picked);
    r.key(Key::Enter);
    r.typ("hashi");
    r.key(Key::Space);
    assert_eq!(r.view().text, picked);
}

#[test]
fn fkeys() {
    let mut r = Rig::new();
    r.typ("tokyo");
    r.key(Key::F(7));
    assert_eq!(r.view().text, "トキョ");
    for want in ["tokyo", "TOKYO", "Tokyo", "tokyo"] {
        r.key(Key::F(10));
        assert_eq!(r.view().text, want);
    }
    r.key(Key::Escape);
    r.key(Key::F(8));
    assert_eq!(r.view().text, "ﾄｷｮ");
    r.key(Key::Escape);
    r.typ("tokyo");
    // F9は全角英字で確定する (Ctrl+Lは選ぶだけ)
    r.key(Key::F(9));
    assert_eq!(r.out, "ｔｏｋｙｏ");
    r.typ("tokyo");
    r.key_m(Key::Char('l'), Mods { shift: false, ctrl: true });
    assert_eq!(r.view().text, "ｔｏｋｙｏ");
    r.key(Key::Escape);
    // カタカナと半角カタカナを行き来する
    for want in ["トキョ", "ﾄｷｮ", "トキョ"] {
        r.key_m(Key::Char('k'), Mods { shift: false, ctrl: true });
        assert_eq!(r.view().text, want);
    }
    // 形を決めた後も、続けて打てる
    r.typ("a");
    assert_eq!(r.view().text, "トキョあ");
}

/// 一覧の先頭で↑を押すと、ひらがな・カタカナ・半角カタカナ…が1つずつ出る。
#[test]
fn up_reveals_forms() {
    let mut r = Rig::new();
    r.typ("tokyo");
    r.key(Key::Space);
    let first = r.view().text;
    let n = r.view().cands.unwrap().items.len();
    for want in ["ときょ", "トキョ", "ﾄｷｮ", "Ｔｏｋｙｏ", "ＴＯＫＹＯ", "ｔｏｋｙｏ", "Tokyo", "TOKYO", "tokyo", "tokyo"] {
        r.key(Key::Up);
        assert_eq!(r.view().text, want);
    }
    let c = r.view().cands.unwrap();
    assert_eq!((c.sel, c.top, c.items.len()), (0, 0, n + 9));
    r.key(Key::PageDown);
    assert_eq!(r.view().text, first);
}

/// Shift+英字の後の小文字は、英字のまま入る。
#[test]
fn capital_starts_latin() {
    let shift = Mods { shift: true, ctrl: false };
    let mut r = Rig::new();
    r.typ("i");
    r.key_m(Key::Char('P'), shift);
    r.typ("hone");
    assert_eq!(r.view().reading, "いPhone");
    // 数字や記号の後はローマ字に戻る
    r.typ("5ka");
    assert_eq!(r.view().reading, "いPhone5か");
    let mut r = Rig::new();
    r.key_m(Key::Char('A'), shift);
    r.key(Key::Backspace);
    r.typ("ka");
    assert_eq!(r.view().reading, "か");
}

#[test]
fn tuinazookey_candidates() {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("akutagawaryuunosuke");
    r.key(Key::Space);
    r.key(Key::Space);
    let items = r.view().cands.unwrap().items;
    let t: Vec<&str> = items.iter().map(|c| c.text.as_str()).collect();
    assert!(t.iter().any(|s| *s == "芥川竜之介"), "{t:?}");

    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("12tasu32");
    r.key(Key::Space);
    r.key(Key::Space);
    let items = r.view().cands.unwrap().items;
    assert_eq!(items[1].text, "44", "{items:?}");

    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("1000001");
    r.key(Key::Space);
    r.key(Key::Space);
    let items = r.view().cands.unwrap().items;
    assert!(items.iter().any(|c| c.text == "東京都千代田区千代田"), "{items:?}");

    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("neko");
    r.key(Key::Space);
    r.key(Key::Space);
    let items = r.view().cands.unwrap().items;
    assert!(items.iter().any(|c| c.note == "絵文字"), "{items:?}");
}

/// 打っている間に、続きの予測が自動で出る (本家2.797と同じ)。読みが2字から、3件まで
#[test]
fn predictions_show_while_typing() {
    let mut r = Rig::new();
    r.typ("ko");
    assert!(r.view().pred.is_empty(), "1字では出さない");
    r.typ("nnnichi");
    let v = r.view();
    assert_eq!(v.pred.first().map(String::as_str), Some("こんにちは"), "{:?}", v.pred);
    assert!(v.cands.is_none() && !r.c.is_converting(), "まだ何も選んでいない");
    // 打ちかけの英字があっても、同じ予測のまま
    r.typ("h");
    assert_eq!(r.view().pred, v.pred);
    // 変換を始めると消える。Escで戻ると、また出る
    r.key(Key::Backspace);
    r.key(Key::Space);
    assert!(r.view().pred.is_empty() && r.c.is_converting());
    r.key(Key::Escape);
    assert_eq!(r.view().pred, v.pred);
    r.key(Key::Enter);
    assert!(r.view().pred.is_empty());
    // よく打つ語は、活用の切れ端や読みの同じ珍しい表記より先に出る
    for (typed, want) in [("shigo", "仕事"), ("bennkyo", "勉強"), ("sennse", "先生"), ("renra", "連絡"), ("arigato", "ありがとう")] {
        r.reset_state();
        r.typ(typed);
        assert!(r.view().pred.len() <= 3);
        assert_eq!(r.view().pred.first().map(String::as_str), Some(want), "{typed}: {:?}", r.view().pred);
    }
    r.reset_state();
    r.typ("konndo");
    assert!(!r.view().pred.iter().any(|p| p.contains("コンドーム")), "{:?}", r.view().pred);
}

/// Tabで先頭から、Shift+Tabで最後から選ぶ。端の次は反対の端。選んでいる間も、打っている文は変えずに見せる
#[test]
fn prediction_with_tab() {
    let shift = Mods { shift: true, ctrl: false };
    let mut r = Rig::new();
    r.typ("kyou");
    let before = r.view();
    assert_eq!(before.pred.len(), 3, "{:?}", before.pred);
    r.key(Key::Tab);
    let v = r.view();
    let cv = v.cands.unwrap();
    assert_eq!((cv.kind, cv.sel), (ListKind::Predict, 0));
    assert_eq!(cv.items.iter().map(|c| c.text.clone()).collect::<Vec<_>>(), before.pred);
    assert!(cv.items.iter().all(|c| c.note.is_empty()), "{:?}", cv.items);
    assert_eq!((v.text, v.spans, v.caret), (before.text.clone(), before.spans, before.caret));
    assert!(!r.c.is_converting());
    r.key_m(Key::Tab, shift);
    assert_eq!(r.view().cands.unwrap().sel, 2);
    r.key(Key::Tab);
    assert_eq!(r.view().cands.unwrap().sel, 0);
    // Escは選ぶのをやめるだけ
    r.key(Key::Escape);
    let v = r.view();
    assert!(v.cands.is_none());
    assert_eq!((v.text, v.pred), (before.text, before.pred.clone()));
    r.key_m(Key::Tab, shift);
    assert_eq!(r.view().cands.unwrap().sel, 2);
    r.key(Key::Enter);
    assert_eq!(r.out, before.pred[2]);
    assert!(r.c.is_empty());
}

/// 予測を選んでいる時に字を打つと、確定して続きを打つ。番号は無いので、数字も同じ (本家2.797と同じ)
#[test]
fn typing_accepts_the_prediction() {
    for next in ["2", "g"] {
        let mut r = Rig::new();
        r.typ("arigato");
        r.key(Key::Tab);
        r.typ(next);
        assert_eq!(r.out, "ありがとう");
        assert_eq!(r.view().text, next);
        // 再変換のために、足した分まで含めた読みを覚えている
        assert_eq!(r.c.last_reading(), "ありがとう");
    }
}

/// 予測を選んでいる時のほかのキーは、打っている途中と同じ動き。クリックした行は、そのまま確定する
#[test]
fn other_keys_leave_the_prediction() {
    let mut r = Rig::new();
    r.typ("kyou");
    let pred = r.view().pred;
    r.key(Key::Tab);
    r.key(Key::Backspace);
    assert_eq!(r.view().reading, "きょ");
    r.typ("u");
    r.key(Key::Tab);
    r.key(Key::Space);
    assert!(r.c.is_converting());
    assert_eq!(r.view().cands.unwrap().title, "きょう");
    r.reset_state();
    r.typ("kyou");
    r.key(Key::Row(1));
    assert_eq!(r.out, pred[1]);
    r.reset_state();
    r.typ("kyou");
    r.key(Key::Tab);
    r.key(Key::Row(2));
    assert_eq!(r.out, pred[2]);
    // 予測が出ていなければ、Tabは何もしない
    r.reset_state();
    r.typ("ki");
    let v = r.view();
    r.key(Key::Tab);
    assert_eq!(r.view().text, v.text);
    assert!(r.view().cands.is_none());
}

/// 学習した語とユーザ辞書の語が先に出る。順位を下げた語・設定で切った時・学習候補を隠す時は出さない
#[test]
fn predictions_from_learned_and_user_words() {
    let mut r = Rig::new();
    r.hist.record("きょうかせんもんか", "京香専門家");
    r.user.push(UserWord { reading: "きょうばしえき".into(), surface: "京橋駅".into(), kind: "名詞".into(), pack: String::new() });
    r.typ("kyou");
    assert_eq!(r.view().pred[0], "京香専門家");
    assert_eq!(r.view().pred[1], "京橋駅");
    r.c = Composer::new();
    r.hist.set_rank("きょうかせんもんか", "京香専門家", -1);
    r.typ("kyou");
    assert_eq!(r.view().pred[0], "京橋駅");
    r.c = Composer::new();
    r.hist.set_rank("きょうかせんもんか", "京香専門家", 0);
    r.cfg.hide_learned = true;
    r.typ("kyou");
    assert_eq!(r.view().pred[0], "京橋駅");
    r.c = Composer::new();
    r.cfg.predict = false;
    r.typ("kyou");
    assert!(r.view().pred.is_empty());
    r.key(Key::Tab);
    assert!(r.view().cands.is_none());
}

/// ユーザ辞書の日付と乱数のひな形は、変換した時の字になって1番目に出る。学習はしない
#[test]
fn user_word_templates() {
    let mut r = Rig::new();
    let word = |reading: &str, surface: &str| UserWord { reading: reading.into(), surface: surface.into(), kind: "名詞".into(), pack: String::new() };
    r.user = vec![
        word("さいころ", r#"<random type="int" value="4,4">の目"#),
        word("きょうのひづけ", r#"<date format="yyyy" type="western" language="ja_JP" delta="0" deltaunit="1">年"#),
    ];
    r.typ("saikoro");
    r.key(Key::Space);
    let items = r.view().cands.unwrap().items;
    assert_eq!((items[0].text.as_str(), items[0].note.as_str()), ("4の目", "乱数"));
    r.key(Key::Enter);
    assert_eq!(r.out, "4の目");
    assert!(r.hist.get("さいころ").is_empty());
    let mut q = Rig::new();
    q.user = r.user.clone();
    q.typ("kyounohiduke");
    q.key(Key::Space);
    let items = q.view().cands.unwrap().items;
    assert_eq!((items[0].text.clone(), items[0].note.as_str()), (format!("{}年", crate::dates::today().y), "日付"));
    // 1字違いの読みの「もしかして」に、ひな形をそのまま出さない
    let mut q = Rig::new();
    q.user = r.user.clone();
    q.typ("saikorp");
    q.key(Key::Space);
    assert!(q.view().cands.unwrap().items.iter().all(|c| !c.text.contains('<')));
}

#[test]
fn latin_breakdown_is_off() {
    // 英字打ち分けはエンジン側の窓口を閉じてある (kkc::Engine::open)。
    // ローマ字のまま打った英字は、かなに変換される。
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("github");
    r.key(Key::Space);
    assert_ne!(r.view().text.to_lowercase(), "github");
}

#[test]
fn caret_editing_in_input() {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("akasa");
    let ctrl = Mods { shift: false, ctrl: true };
    r.key_m(Key::Char('b'), ctrl);
    r.key_m(Key::Char('b'), ctrl);
    r.typ("i");
    assert_eq!(r.view().text, "あいかさ");
    assert_eq!(r.view().caret, 2);
    r.key(Key::Delete);
    assert_eq!(r.view().text, "あいさ");
    r.key_m(Key::Char('a'), ctrl);
    assert_eq!(r.view().caret, 0);
    r.key_m(Key::Char('d'), ctrl);
    assert_eq!(r.view().text, "いさ");
    r.key_m(Key::Char('e'), ctrl);
    assert_eq!(r.view().caret, 2);
    // ←は、文節を選び直すキー
    r.key(Key::Left);
    assert!(r.view().cands.is_some());
}

#[test]
fn punct_commit_splits_sentences() {
    let mut r = Rig::new();
    r.cfg.punct_commit = true;
    r.typ("kyouhaiitenkidesu.");
    // 本家2.797と同じく、。を打っただけでは確定しない (まだ直せる)
    assert_eq!(r.out, "");
    assert_eq!(r.view().text, "今日はいい天気です。");
    // 次の字を打った時に確定し、その字から新しい入力になる
    r.typ("a");
    assert_eq!(r.out, "今日はいい天気です。");
    assert_eq!(r.view().text, "あ");
    r.typ("shita");
    assert_eq!(r.out, "今日はいい天気です。");
    assert!(!r.c.is_empty());
}

#[test]
fn punct_ellipsis_setting() {
    // 既定では「…」で区切らない
    let mut r = Rig::new();
    r.cfg.punct_commit = true;
    r.typ("soukaz.a");
    assert!(r.out.is_empty(), "「…」で確定してしまった");
    // オンなら「…」で区切って確定する
    let mut r = Rig::new();
    r.cfg.punct_commit = true;
    r.cfg.punct_commit_leaders = true;
    r.typ("soukaz.");
    assert!(r.out.is_empty(), "「…」を打っただけで確定してしまった");
    r.typ("a");
    assert!(r.out.contains('…'), "{}", r.out);
    assert_eq!(r.view().text, "あ");
}

#[test]
fn clause_bounds_by_char_class() {
    assert_eq!(crate::text::class_bounds("今日はいい天気です。"), vec![0, 2, 5, 7, 10]);
    assert_eq!(crate::text::class_bounds(""), vec![0]);
}

#[test]
fn clause_bounds_with_reading() {
    let mut e = engine().lock().unwrap();
    let b = clause_bounds(Some(&mut e), "", "今日はいい天気です", Some("きょうはいいてんきです"));
    // 読みがある時はエンジンの文節 (字種の境目より細かい)
    assert_eq!(b, vec![0, 3, 9]);
}

#[test]
fn space_when_empty() {
    let mut r = Rig::new();
    assert!(r.key(Key::Space));
    assert_eq!(r.out, "\u{3000}");
    // Shift+Spaceは半角 (アプリに渡す)
    assert!(!r.key_m(Key::Space, Mods { shift: true, ctrl: false }));
    r.cfg.half_space = true;
    assert!(!r.key(Key::Space));
}

#[test]
fn typo_candidates_from_user_dict() {
    // ユーザ辞書からの「もしかして」 (エンジンの直しとは別)。
    // ユーザ辞書の語から、読みが1字違いの物を候補にする。
    let word = UserWord { reading: "ねこ".into(), surface: "猫".into(), kind: "名詞".into(), ..Default::default() };
    let mut r = Rig::new();
    r.user.push(word.clone());
    r.typ("neki");
    r.key(Key::Space);
    r.key(Key::Space);
    let c = r.view().cands.unwrap();
    assert!(c.items.iter().any(|i| i.text == "猫" && i.note == "もしかして"), "{:?}", c.items);
    // 設定の「もしかして」を切ると出ない
    let mut r = Rig::new();
    r.user.push(word);
    r.cfg.typo = false;
    r.typ("neki");
    r.key(Key::Space);
    r.key(Key::Space);
    let c = r.view().cands.unwrap();
    assert!(!c.items.iter().any(|i| i.note == "もしかして"));
}

#[test]
fn consonant_backspace_then_vowel() {
    // 子音を2つ打って後ろを消し、母音を打つと最初の子音と組になる
    for (left, want) in [("kk", "か"), ("tt", "た"), ("ss", "さ"), ("nn", "な")] {
        let mut r = Rig::new();
        r.cfg.live = false;
        r.typ(left);
        r.key(Key::Backspace);
        r.key(Key::Backspace);
        r.typ("a");
        assert_eq!(r.view().text, "あ", "消しすぎ: {left}");
        let mut r = Rig::new();
        r.cfg.live = false;
        r.typ(left);
        r.key(Key::Backspace);
        r.typ("a");
        assert_eq!(r.view().text, want, "{left}");
    }
}

#[test]
fn typo_candidates_from_history() {
    // 学習した語も、1字違いなら「もしかして」に出す
    let mut r = Rig::new();
    r.hist.record("ねこ", "猫");
    r.typ("neki");
    r.key(Key::Space);
    r.key(Key::Space);
    let c = r.view().cands.unwrap();
    assert!(c.items.iter().any(|i| i.text == "猫" && i.note == "もしかして"), "{:?}", c.items);
}

#[test]
fn rank_keys_move_candidates() {
    let mut r = Rig::new();
    let ctrl_shift = Mods { shift: true, ctrl: true };
    r.typ("hashi");
    r.key(Key::Space);
    r.key(Key::Space);
    // 3番目の候補を選んで、順位を2段上げる
    r.key(Key::Down);
    let target = {
        let v = r.view();
        let c = v.cands.unwrap();
        c.items[c.sel].text.clone()
    };
    r.key_m(Key::Up, ctrl_shift);
    r.key_m(Key::Up, ctrl_shift);
    let v = r.view();
    let c = v.cands.unwrap();
    assert_eq!(c.items[c.sel].rank, 2);
    assert_eq!(c.items[c.sel].text, target);
    assert_eq!(c.sel, 0);
    assert_eq!(c.foot, format!("『{target}』の順位を上げました（▲▲）"));
    // もう1段は上げられない
    r.key_m(Key::Up, ctrl_shift);
    assert_eq!(r.view().cands.unwrap().foot, format!("『{target}』の順位はこれ以上上げられません"));
    r.key(Key::Escape);
    r.key(Key::Escape);
    r.key(Key::Escape);
    // 次の変換から、その語が最初に出る
    r.typ("hashi");
    r.key(Key::Space);
    assert_eq!(r.view().text, target);
    r.key(Key::Space);
    let c = r.view().cands.unwrap();
    assert_eq!(c.items[0].text, target);
}

#[test]
fn mac_extra_readings() {
    assert_eq!(crate::extras::unit_candidates("きろぐらむ")[0], "kg");
    assert_eq!(crate::extras::era_first_year("れいわがんねん")[1], "2019年");
    for r in ["いっさくじつ", "さきおととい", "こんげつ", "さらいげつ", "せんせんげつ", "さらいねん", "おととし", "さきおととし"] {
        assert!(!crate::dates::relative_candidates(r).is_empty(), "{r}");
    }
}


impl Rig {
    fn extra(&mut self, english: bool) -> bool {
        let mut e = engine().lock().unwrap();
        let left = self.out.clone();
        let mut s = Services { engine: Some(&mut e), data: data(), hist: &mut self.hist, table: &self.table, cfg: &self.cfg, user: &self.user, left: &left, right: "", typed: None, zenz: self.zenz.as_mut(), zenz_defer: false };
        self.c.extra(english, &mut s)
    }
}

/// シソーラスの候補でもう一度Ctrl+Shift+Aを押すと、その語の類語に潜り、Escで戻る (Mac版と同じ)
#[test]
fn thesaurus_dive_and_back() {
    let mut r = Rig::new();
    r.typ("ainiku");
    assert!(r.extra(false));
    let first = r.view().text.clone();
    let before = r.view().cands.unwrap().items;
    assert!(before.iter().any(|c| c.note == crate::compose::THESAURUS_NOTE), "{before:?}");
    assert!(r.extra(false));
    let dived = r.view().cands.unwrap().items;
    assert_ne!(dived, before, "候補が類語の類語に替わる");
    assert_eq!(dived.first().map(|c| c.text.clone()), Some(first.clone()), "潜った語が先頭");
    r.key(Key::Escape);
    assert_eq!(r.view().cands.unwrap().items, before, "Escで潜る前の候補に戻る");
    assert_eq!(r.view().text, first);
}

/// エンジンの打ち間違いの直しは、候補の一覧に「もしかして」として出る。
/// 打ったままの形が先頭に残り、ライブ変換の表示は打った読みのまま
#[test]
fn engine_typo_fix_is_a_suggestion() {
    let mut r = Rig::new();
    r.typ("saukou");
    let live = r.view().text.clone();
    assert!(!live.contains("最高"), "ライブ変換で勝手に直さない: {live}");
    r.key(Key::Space);
    r.key(Key::Space);
    let items = r.view().cands.unwrap().items;
    assert_ne!(items[0].text, "最高", "直した語を先頭にしない");
    // 下の帯に出す、直した読みも付く
    assert!(items.iter().any(|c| c.text == "最高" && c.note == "もしかして" && c.fixed == "さいこう"), "{items:?}");
    // 打ち間違いの無い読みは崩さない
    let mut r = Rig::new();
    r.typ("saikou");
    r.key(Key::Space);
    assert_eq!(r.view().text, "最高");
}

#[test]
fn engine_typo_off_by_setting() {
    let mut r = Rig::new();
    r.cfg.typo = false;
    r.typ("saukou");
    r.key(Key::Space);
    r.key(Key::Space);
    let items = r.view().cands.unwrap().items;
    assert!(!items.iter().any(|c| c.note == "もしかして"), "{items:?}");
}

/// 「置換」: ライブ変換と変換の結果が直した形になる。Escで打った読みに戻れる
#[test]
fn engine_typo_replace_mode() {
    let mut r = Rig::new();
    r.cfg.typo_fix = 2;
    r.typ("saukou");
    assert_eq!(r.view().text, "最高", "ライブ変換が直した形");
    r.key(Key::Space);
    assert_eq!(r.view().text, "最高");
    r.key(Key::Escape);
    assert_eq!(r.view().reading, "さうこう", "打った読みは残る");
    // 打ち間違いの無い文は変わらない
    let mut r = Rig::new();
    r.cfg.typo_fix = 2;
    r.typ("kyouhaiitenkidesu");
    r.key(Key::Space);
    assert_eq!(r.view().text, "今日はいい天気です");
}

#[test]
fn engine_typo_off_mode() {
    let mut r = Rig::new();
    r.cfg.typo_fix = 0;
    r.typ("saukou");
    r.key(Key::Space);
    r.key(Key::Space);
    let items = r.view().cands.unwrap().items;
    assert!(!items.iter().any(|c| c.text == "最高"), "{items:?}");
}


fn cand_texts(r: &mut Rig, s: &str) -> Vec<(String, String)> {
    r.typ(s);
    r.key(Key::Space);
    r.key(Key::Space);
    r.view().cands.map(|c| c.items.iter().map(|x| (x.text.clone(), x.note.clone())).collect()).unwrap_or_default()
}

#[test]
fn engine_latin_off_by_default() {
    let mut r = Rig::new();
    assert!(!r.cfg.latin);
    let items = cand_texts(&mut r, "iphone");
    assert!(!items.iter().any(|(t, _)| t == "iPhone"), "{items:?}");
}

#[test]
fn engine_latin_on() {
    let mut r = Rig::new();
    r.cfg.latin = true;
    let items = cand_texts(&mut r, "iphone");
    let at = items.iter().position(|(t, _)| t == "iPhone");
    assert!(matches!(at, Some(0 | 1)), "{items:?}");
    // かなだけの読みには英字を出さない
    let mut r = Rig::new();
    r.cfg.latin = true;
    r.typ("inu");
    r.key(Key::Space);
    assert_eq!(r.view().text, "犬");
}

#[test]
fn engine_latin_exact_case() {
    // 大文字まで同じに打ったら1位 (OpenAI は今の辞書に無いので iPhone で見る)
    let mut r = Rig::new();
    r.cfg.latin = true;
    let items = cand_texts(&mut r, "iPhone");
    assert_eq!(items.first().map(|x| x.0.as_str()), Some("iPhone"), "{items:?}");
    // バナナは辞書にあるので banana は英字にしない
    let mut r = Rig::new();
    r.cfg.latin = true;
    let items = cand_texts(&mut r, "banana");
    assert!(!items.iter().take(2).any(|(t, _)| t == "banana"), "{items:?}");
}

#[test]
fn engine_typo_follows_azik_table() {
    // AZIK の表で打った読みを、打ったキーの打ち直しで直す (エンジンのローマ字の直しは標準の綴りを前提にしている)
    let azik = crate::romaji::bundled_tables().into_iter().find(|(x, _)| x == "azik").unwrap().1;
    let mut r = Rig::new();
    r.table = Table::from_pairs(&azik);
    let items = cand_texts(&mut r, "konnnichiha");
    assert!(items.iter().any(|(t, n)| t == "こんにちは" && n == "もしかして"), "{items:?}");
}

#[test]
fn engine_typo_follows_tuinazik_table() {
    // TUINAZIK (x = いん・q = おん) でも、打ったキーの打ち直しで直す
    let tz = crate::romaji::bundled_tables().into_iter().find(|(x, _)| x == "tuinazik").unwrap().1;
    let mut r = Rig::new();
    r.table = Table::from_pairs(&tz);
    let items = cand_texts(&mut r, "arigatpu");
    assert!(items.iter().any(|(t, n)| t == "ありがとう" && n == "もしかして"), "{items:?}");
}

#[test]
fn engine_latin_added_word() {
    // 辞書に無い OpenAI は、TuinazooKey が足す語 (tsf の ADDED_WORDS) として入れると、小文字で打っても出る
    {
        let mut e = engine().lock().unwrap();
        e.user_add("おーぷんえーあい", "OpenAI", "はしら", "柱", 0, false);
    }
    let mut r = Rig::new();
    r.cfg.latin = true;
    let items = cand_texts(&mut r, "openai");
    let at = items.iter().position(|(t, _)| t == "OpenAI");
    {
        engine().lock().unwrap().user_clear();
    }
    assert!(matches!(at, Some(0 | 1)), "{items:?}");
}


#[test]
fn live_fix_shows_keys() {
    // 「置換」で konitiha を直した時、巻物に出す中身 (直した字と、どのキーをどう直したか)
    let mut r = Rig::new();
    r.cfg.live = true;
    r.cfg.typo = true;
    r.cfg.typo_fix = 2;
    r.typ("konitiha");
    let f = r.view().fix.expect("直した中身が無い");
    assert_eq!(f.now, "こんにちは");
    assert_eq!(f.marks, vec![(1, 2)]);
    assert_eq!((f.keys.as_str(), f.fixed_keys.as_str()), ("konitiha", "konnitiha"));
    assert_eq!(f.fixed_key_marks, vec![(2, 3)]);
}

/// 長い読みを確定せずに打つ時の1打あたりの時間。`cargo test --release -p tzk-core live_long_bench -- --ignored --nocapture`
#[test]
#[ignore]
fn live_long_bench() {
    let mut r = Rig::new();
    let s = "kyouhaasakaraamegafutteitanodekasawomotteekimadearuitekimashitagaekinitsukutodenshagaokureteitatamekaishanitsukunoga\
             juppunhodookuretesimaimashitasoredemokaiginiwamaniattanodeyokattadesugaasunoyoteiwomouichidomitaosuhitsuyougaarisoudesu";
    let mut rows: Vec<(usize, f64)> = Vec::new();
    for ch in s.chars() {
        let t = std::time::Instant::now();
        r.key(Key::Char(ch));
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        rows.push((r.c.last_reading_len(), ms));
    }
    let mut b = 0;
    while b < 200 {
        let v: Vec<f64> = rows.iter().filter(|(n, _)| *n >= b && *n < b + 20).map(|x| x.1).collect();
        if !v.is_empty() {
            let mx = v.iter().cloned().fold(0.0, f64::max);
            println!("読み{:>3}-{:>3}字: 平均{:>6.1}ms 最大{:>6.1}ms ({}打)", b, b + 19, v.iter().sum::<f64>() / v.len() as f64, mx, v.len());
        }
        b += 20;
    }
    println!("{}", r.view().text);
}

/// ひらがなの読みを、標準のローマ字で打つキーに。
fn romaji_of(kana: &str) -> String {
    const T: &[(&str, &str)] = &[
        ("きゃ", "kya"), ("きゅ", "kyu"), ("きょ", "kyo"), ("しゃ", "sha"), ("しゅ", "shu"), ("しぇ", "she"), ("しょ", "sho"),
        ("ちゃ", "cha"), ("ちゅ", "chu"), ("ちぇ", "che"), ("ちょ", "cho"), ("にゃ", "nya"), ("にゅ", "nyu"), ("にょ", "nyo"),
        ("ひゃ", "hya"), ("ひゅ", "hyu"), ("ひょ", "hyo"), ("みゃ", "mya"), ("みゅ", "myu"), ("みょ", "myo"), ("りゃ", "rya"),
        ("りゅ", "ryu"), ("りょ", "ryo"), ("ぎゃ", "gya"), ("ぎゅ", "gyu"), ("ぎょ", "gyo"), ("じゃ", "ja"), ("じゅ", "ju"),
        ("じぇ", "je"), ("じょ", "jo"), ("びゃ", "bya"), ("びゅ", "byu"), ("びょ", "byo"), ("ぴゃ", "pya"), ("ぴゅ", "pyu"),
        ("ぴょ", "pyo"), ("ふぁ", "fa"), ("ふぃ", "fi"), ("ふぇ", "fe"), ("ふぉ", "fo"), ("てぃ", "thi"), ("でぃ", "dhi"),
        ("でゅ", "dhu"), ("うぃ", "wi"), ("うぇ", "we"), ("うぉ", "who"), ("ゔぁ", "va"), ("ゔぃ", "vi"), ("ゔぇ", "ve"), ("ゔぉ", "vo"),
        ("とぅ", "twu"), ("どぅ", "dwu"), ("ちぃ", "cyi"), ("いぇ", "ye"),
        ("あ", "a"), ("い", "i"), ("う", "u"), ("え", "e"), ("お", "o"), ("か", "ka"), ("き", "ki"), ("く", "ku"), ("け", "ke"),
        ("こ", "ko"), ("さ", "sa"), ("し", "shi"), ("す", "su"), ("せ", "se"), ("そ", "so"), ("た", "ta"), ("ち", "chi"),
        ("つ", "tsu"), ("て", "te"), ("と", "to"), ("な", "na"), ("に", "ni"), ("ぬ", "nu"), ("ね", "ne"), ("の", "no"),
        ("は", "ha"), ("ひ", "hi"), ("ふ", "fu"), ("へ", "he"), ("ほ", "ho"), ("ま", "ma"), ("み", "mi"), ("む", "mu"),
        ("め", "me"), ("も", "mo"), ("や", "ya"), ("ゆ", "yu"), ("よ", "yo"), ("ら", "ra"), ("り", "ri"), ("る", "ru"),
        ("れ", "re"), ("ろ", "ro"), ("わ", "wa"), ("を", "wo"), ("が", "ga"), ("ぎ", "gi"), ("ぐ", "gu"), ("げ", "ge"),
        ("ご", "go"), ("ざ", "za"), ("じ", "ji"), ("ず", "zu"), ("ぜ", "ze"), ("ぞ", "zo"), ("だ", "da"), ("ぢ", "di"),
        ("づ", "du"), ("で", "de"), ("ど", "do"), ("ば", "ba"), ("び", "bi"), ("ぶ", "bu"), ("べ", "be"), ("ぼ", "bo"),
        ("ぱ", "pa"), ("ぴ", "pi"), ("ぷ", "pu"), ("ぺ", "pe"), ("ぽ", "po"), ("ゔ", "vu"), ("ぁ", "la"), ("ぃ", "li"),
        ("ぅ", "lu"), ("ぇ", "le"), ("ぉ", "lo"), ("ゃ", "lya"), ("ゅ", "lyu"), ("ょ", "lyo"), ("ゎ", "lwa"), ("ー", "-"),
        ("、", ","), ("。", "."), ("！", "!"), ("？", "?"), ("〜", "~"),
    ];
    let c: Vec<char> = kana.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == 'ん' {
            // 次が母音・な行・や行・ん・終わりなら nn
            let next = c.get(i + 1).copied();
            let need = match next {
                None => true,
                Some(n) => "あいうえおなにぬねのやゆよん".contains(n) || !('ぁ'..='ゖ').contains(&n),
            };
            out.push_str(if need { "nn" } else { "n" });
            i += 1;
            continue;
        }
        let sokuon = c[i] == 'っ';
        let j = if sokuon { i + 1 } else { i };
        let two: String = c[j..(j + 2).min(c.len())].iter().collect();
        let one: String = c[j..(j + 1).min(c.len())].iter().collect();
        let (r, n) = if let Some((_, r)) = T.iter().find(|(k, _)| *k == two && two.chars().count() == 2) {
            (*r, 2)
        } else if let Some((_, r)) = T.iter().find(|(k, _)| *k == one) {
            (*r, 1)
        } else if sokuon {
            ("ltu", 0)
        } else {
            return String::new();
        };
        if sokuon {
            if n == 0 {
                out.push_str(r);
                i += 1;
                continue;
            }
            out.push(r.chars().next().unwrap());
        }
        out.push_str(r);
        i = j + n;
    }
    out
}

/// いろいろな文を打って、打っている間の見え方を測る。TZK_FEEL=読み<TAB>表記 の TSV。
/// `cargo test --release -p tzk-core live_feel_bench -- --ignored --nocapture`
#[test]
#[ignore]
fn live_feel_bench() {
    let path = std::env::var("TZK_FEEL").expect("TZK_FEEL");
    let text = std::fs::read_to_string(&path).unwrap();
    let rows: Vec<(String, String)> = text
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(a, b)| (a.trim().to_string(), b.trim().to_string()))
        .filter(|(a, _)| a.chars().count() >= 6)
        .collect();
    let detail = std::env::var("TZK_FEEL_SHOW").is_ok();
    for reuse in [false, true] {
        crate::compose::NO_REUSE.store(!reuse, std::sync::atomic::Ordering::Relaxed);
        let (mut ms, mut n_ok, mut n, mut flick, mut far, mut back_sum, mut keys) = (Vec::new(), 0, 0, 0, 0, 0usize, 0);
        let mut bad: Vec<String> = Vec::new();
        for (rd, want) in &rows {
            let keys_s = romaji_of(rd);
            if keys_s.is_empty() {
                continue;
            }
            n += 1;
            let mut r = Rig::new();
            let mut prev: Vec<char> = Vec::new();
            for ch in keys_s.chars() {
                let t = std::time::Instant::now();
                r.key(Key::Char(ch));
                ms.push(t.elapsed().as_secs_f64() * 1000.0);
                keys += 1;
                let now: Vec<char> = r.view().text.chars().collect();
                let same = prev.iter().zip(now.iter()).take_while(|(a, b)| a == b).count();
                // 打ちかけの字 (末尾2字) より前が書き換わった回数
                if prev.len() > 2 && same + 2 < prev.len() {
                    flick += 1;
                    let b = prev.len() - same;
                    back_sum += b;
                    if b >= 6 {
                        far += 1;
                    }
                    if detail && reuse && b >= 5 {
                        println!("  書き換え: {} → {}", prev.iter().collect::<String>(), now.iter().collect::<String>());
                    }
                }
                prev = now;
            }
            let got = r.view().text;
            if &got == want {
                n_ok += 1;
            } else if bad.len() < 15 {
                bad.push(format!("  {want}\n→ {got}"));
            }
        }
        ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p = |q: f64| ms[((ms.len() as f64 - 1.0) * q) as usize];
        println!(
            "{}: {}文 {}打  1打 中央{:.1}ms 95%{:.1}ms 最大{:.1}ms  書き換え {:.1}回/100打 (6字以上前まで {:.2}回/100打, 平均{:.1}字前まで)  表記が合った {}/{} ({:.0}%)",
            if reuse { "使い回しあり" } else { "使い回しなし" },
            n,
            keys,
            p(0.5),
            p(0.95),
            p(1.0),
            flick as f64 * 100.0 / keys as f64,
            far as f64 * 100.0 / keys as f64,
            if flick > 0 { back_sum as f64 / flick as f64 } else { 0.0 },
            n_ok,
            n,
            n_ok as f64 * 100.0 / n as f64
        );
        if detail {
            println!("{}", bad.join("\n"));
        }
    }
}

/// zenzaiと比べるための書き出し。TZK_CMP=読み<TAB>表記 を打ち、TZK_CMP_OUT に
/// 読み<TAB>ローマ字<TAB>ライブ変換の表記<TAB>スペースで出る候補 (|区切り、上位10) を書く。
#[test]
fn group_cands_off_by_default() {
    let mut r = Rig::new();
    assert!(!r.cfg.group_cands);
    r.cfg.live = false;
    r.typ("natsumesouseki");
    r.key(Key::Space);
    r.key(Key::Space);
    let cv = r.view().cands.unwrap();
    assert!(!cv.grouped);
    assert!(cv.items.iter().all(|c| c.kind == CandKind::Normal), "{:?}", cv.items);
}

#[test]
fn group_cands_genre_headers() {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.cfg.group_cands = true;
    r.typ("natsumesouseki");
    r.key(Key::Space);
    r.key(Key::Space);
    let cv = r.view().cands.unwrap();
    assert!(cv.grouped);
    let headers: Vec<(&str, usize)> =
        cv.items.iter().enumerate().filter(|(_, c)| c.kind == CandKind::Header).map(|(i, c)| (c.text.as_str(), i)).collect();
    assert!(headers.iter().any(|(h, _)| *h == "文学"), "{:?}", cv.items);
    for (g, i) in headers {
        let after = &cv.items[i + 1..];
        let n = after.iter().take_while(|c| c.note.starts_with(g)).count();
        assert!(n > 0, "見出し『{g}』の下に候補が無い: {:?}", cv.items);
    }
    // Space・矢印での選択は見出し行を飛ばす
    for _ in 0..(cv.items.len() * 2) {
        let v = r.view();
        let cv = v.cands.as_ref().unwrap();
        assert_ne!(cv.items[cv.sel].kind, CandKind::Header, "見出しを選択: {:?}", cv.items[cv.sel]);
        r.key(Key::Space);
    }
}

#[test]
fn group_cands_emoji_folder() {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.cfg.group_cands = true;
    r.typ("neko");
    r.key(Key::Space);
    r.key(Key::Space);
    let cv = r.view().cands.unwrap();
    assert!(cv.grouped);
    let folder_i = cv.items.iter().position(|c| c.kind == CandKind::Folder && c.text.starts_with("顔文字（")).expect("フォルダ項目が無い");
    let folder = &cv.items[folder_i];
    let n = folder.children.len();
    assert!(n >= 2);
    assert!(!cv.items.iter().any(|c| c.kind == CandKind::Normal && matches!(c.note.as_str(), "絵文字" | "顔文字")));
    assert!(!cv.items.iter().any(|c| c.kind == CandKind::CloseFolder));
    let parent_len = cv.items.len();
    // Spaceでフォルダ項目まで選んでも開かず、次で次の候補へ
    for _ in 0..(parent_len * 2) {
        if r.view().cands.as_ref().unwrap().sel == folder_i {
            break;
        }
        r.key(Key::Space);
    }
    assert_eq!(r.view().cands.as_ref().unwrap().sel, folder_i);
    assert_eq!(r.view().cands.as_ref().unwrap().items.len(), parent_len);
    r.key(Key::Space);
    let v = r.view();
    let cv = v.cands.as_ref().unwrap();
    assert_ne!(cv.sel, folder_i);
    assert_eq!(cv.items.len(), parent_len);
    assert!(!cv.items.iter().any(|c| c.kind == CandKind::CloseFolder));
    // Enterで開き、←で閉じて元に戻る
    for _ in 0..(parent_len * 2) {
        if r.view().cands.as_ref().unwrap().sel == folder_i {
            break;
        }
        r.key(Key::Space);
    }
    r.key(Key::Enter);
    let cv = r.view().cands.unwrap();
    assert_eq!(cv.sel, 0);
    assert_eq!(cv.items.len(), n + 1);
    assert!(cv.items.last().map(|c| c.kind == CandKind::CloseFolder && c.text == "フォルダを閉じる").unwrap_or(false));
    r.key(Key::Left);
    let v = r.view();
    let cv = v.cands.unwrap();
    assert_eq!(cv.sel, folder_i);
    assert_eq!(cv.items.len(), parent_len);
    assert!(!cv.items.iter().any(|c| c.kind == CandKind::CloseFolder));
    // →で開き、Escで閉じる
    r.key(Key::Right);
    assert!(r.view().cands.unwrap().items.iter().any(|c| c.kind == CandKind::CloseFolder));
    r.key(Key::Escape);
    assert_eq!(r.view().cands.unwrap().items.len(), parent_len);
    // ↓で開き、「フォルダを閉じる」を選んでEnterで閉じる
    r.key(Key::Down);
    assert!(r.view().cands.unwrap().items.iter().any(|c| c.kind == CandKind::CloseFolder));
    r.key(Key::Up);
    let cv = r.view().cands.unwrap();
    assert_eq!(cv.items[cv.sel].kind, CandKind::CloseFolder);
    r.key(Key::Enter);
    let v = r.view();
    let cv = v.cands.unwrap();
    assert_eq!(cv.sel, folder_i);
    assert_eq!(cv.items.len(), parent_len);
}

#[test]
fn group_cands_folder_digit_commit() {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.cfg.group_cands = true;
    r.typ("neko");
    r.key(Key::Space);
    r.key(Key::Space);
    let cv = r.view().cands.unwrap();
    let folder_i = cv.items.iter().position(|c| c.kind == CandKind::Folder).unwrap();
    for _ in 0..(cv.items.len() * 2) {
        if r.view().cands.as_ref().unwrap().sel == folder_i {
            break;
        }
        r.key(Key::Space);
    }
    r.key(Key::Enter);
    let first = r.view().cands.as_ref().unwrap().items[0].text.clone();
    r.key(Key::Char('1'));
    assert_eq!(r.view().text, first);
    r.key(Key::Enter);
    assert_eq!(r.out, first);
    assert!(r.c.is_empty());
}

#[test]
fn group_cands_digit_skips_headers() {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.cfg.group_cands = true;
    r.typ("natsumesouseki");
    r.key(Key::Space);
    r.key(Key::Space);
    let cv = r.view().cands.unwrap();
    let header = cv.items.iter().position(|c| c.kind == CandKind::Header).unwrap();
    // 見出し行の次に並ぶ候補が、見出しのぶんを詰めた番号で選べる
    let k = (0..9usize).find(|&k| cv.digit_item(k) == Some(header + 1)).unwrap();
    let target = cv.items[header + 1].text.clone();
    r.key(Key::Char((b'1' + k as u8) as char));
    assert_eq!(r.view().text, target);
    r.key(Key::Enter);
    assert_eq!(r.out, target);
}

#[test]
fn group_cands_flag_only_on_conversion() {
    let mut r = Rig::new();
    r.cfg.group_cands = true;
    r.typ("konnichi");
    r.key(Key::Tab);
    let cv = r.view().cands.unwrap();
    assert_eq!(cv.title, "予測");
    assert!(!cv.grouped);
    assert!(cv.items.iter().all(|c| c.kind == CandKind::Normal));
}

#[test]
#[ignore]
fn compare_dump() {
    let src = std::fs::read_to_string(std::env::var("TZK_CMP").unwrap()).unwrap();
    // TZK_EXT=読み<TAB>…<TAB>…<TAB>候補|候補 (zenzの書き出し) があれば、エンジンの候補をそれに差し替える (擬似Mac版)
    let pseudo = std::env::var("TZK_EXT").ok().map(|p| {
        let t = std::fs::read_to_string(p).unwrap();
        crate::compose::EXT_CANDS.with(|m| {
            let mut m = m.borrow_mut();
            for l in t.lines() {
                let c: Vec<&str> = l.split('\t').collect();
                if c.len() >= 4 && !c[3].is_empty() {
                    m.insert(c[0].to_string(), c[3].split('|').map(|s| s.to_string()).collect());
                }
            }
        });
    });
    let mut out = String::new();
    for l in src.lines() {
        let rd = l.split('\t').next().unwrap_or("").trim();
        let keys = match l.split('\t').nth(1) { Some(k) if k.is_ascii() && !k.is_empty() => k.to_string(), _ => romaji_of(rd) };
        if keys.is_empty() {
            continue;
        }
        let mut r = Rig::new();
        if pseudo.is_some() {
            r.cfg.typo_fix = 0;
        }
        r.typ(&keys);
        let live = r.view().text;
        r.key(Key::Space);
        let mut cands: Vec<String> = Vec::new();
        for _ in 0..2 {
            if let Some(cv) = r.view().cands {
                cands = cv.items.iter().take(10).map(|c| if c.note.is_empty() { c.text.clone() } else { format!("{}@{}", c.text, c.note) }).collect();
                break;
            }
            r.key(Key::Space);
        }
        out.push_str(&format!("{rd}\t{keys}\t{live}\t{}\n", cands.join("|")));
    }
    std::fs::write(std::env::var("TZK_CMP_OUT").unwrap(), out).unwrap();
}

#[test]
fn english_word_to_katakana() {
    let mut r = Rig::new();
    r.typ("top");
    assert_eq!(r.view().text, "トップ");
    r.key(Key::Enter);
    assert_eq!(r.out, "トップ");
    // 読み切れるローマ字はそのまま変換する
    let mut r = Rig::new();
    r.typ("toppu");
    assert_eq!(r.view().text, "トップ");
    let mut r = Rig::new();
    r.typ("kyouha");
    assert_eq!(r.view().text, "今日は");
}



fn reconv_rig(wait_ms: u32) -> Rig {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.cfg.reconvert_wait_ms = wait_ms;
    {
        let mut e = engine().lock().unwrap();
        let left = String::new();
        let mut s = Services { engine: Some(&mut e), data: data(), hist: &mut r.hist, table: &r.table, cfg: &r.cfg, user: &r.user, left: &left, right: "", typed: None, zenz: r.zenz.as_mut(), zenz_defer: false };
        r.c.reconvert("きょうはいいてんきです", &mut s);
    }
    assert_eq!(r.view().text, "今日はいい天気です");
    r
}

/// 再変換した時だけ、候補の最後に「書き換えする」の行が出る。決めても確定しない (パネルは文書に出す側が開く)
#[test]
fn reconvert_has_rewrite_row() {
    let mut r = reconv_rig(1000);
    r.cfg.paraphrase = true;
    r.key(Key::Space);
    let cv = r.view().cands.unwrap();
    assert_eq!(cv.items.last().map(|c| (c.text.as_str(), c.kind)), Some((REWRITE, CandKind::Rewrite)));
    r.key_m(Key::Char('e'), Mods { shift: false, ctrl: true });
    let cv = r.view().cands.unwrap();
    assert_eq!(cv.items[cv.sel].kind, CandKind::Rewrite);
    r.key(Key::Enter);
    r.key(Key::Right);
    assert!(r.out.is_empty() && r.view().cands.is_some());
    // ふつうに打った時は出ない
    let mut r = Rig::new();
    r.cfg.paraphrase = true;
    r.typ("kyou");
    r.key(Key::Space);
    assert!(r.view().cands.unwrap().items.iter().all(|c| c.kind != CandKind::Rewrite));
}

/// 候補を選んだ後の普通のキーは全文を確定して次の文へ。選ばずに待ってから打っても同じ
#[test]
fn reconvert_char_commits_whole() {
    let mut r = reconv_rig(60_000);
    r.key(Key::Space);
    r.typ("a");
    assert_eq!(r.out, "今日はいい天気です");
    assert_eq!(r.view().text, "あ");
    let mut r = reconv_rig(0);
    r.typ("a");
    assert_eq!(r.out, "今日はいい天気です");
    assert_eq!(r.view().text, "あ");
}

/// 変換し直してすぐに打つと、変換し直した表記のまま後ろに足せる
#[test]
fn reconvert_type_at_once() {
    let mut r = reconv_rig(60_000);
    r.typ("yo");
    assert_eq!((r.out.as_str(), r.view().text.as_str()), ("", "今日はいい天気ですよ"));
}

/// 矢印で動いた後は、表記のまま文中に挿入できる
#[test]
fn reconvert_move_then_insert() {
    let mut r = reconv_rig(60_000);
    r.key(Key::Left);
    r.key(Key::Left);
    assert_eq!(r.view().text, "今日はいい天気です");
    r.typ("a");
    assert_eq!(r.out, "");
    assert_eq!(r.view().text, "今日はいい天気あです");
}

/// 削除だけした後: 待ち時間の内なら挿入、過ぎたら全文を確定して次の文
#[test]
fn reconvert_delete_then_wait() {
    let mut r = reconv_rig(60_000);
    r.key(Key::Backspace);
    assert_eq!(r.view().text, "今日はいい天気で");
    r.typ("a");
    assert_eq!(r.out, "");
    assert_eq!(r.view().text, "今日はいい天気であ");

    let mut r = reconv_rig(0);
    r.key(Key::Backspace);
    std::thread::sleep(std::time::Duration::from_millis(5));
    r.typ("a");
    assert_eq!(r.out, "今日はいい天気で");
    assert_eq!(r.view().text, "あ");

    // 文の途中で消した後は、待ってから打っても入る
    let mut r = reconv_rig(0);
    r.key(Key::Left);
    r.key(Key::Left);
    r.key(Key::Backspace);
    r.typ("a");
    assert_eq!((r.out.as_str(), r.view().text.as_str()), ("", "今日はいい天あです"));
}

/// 文中に打ち足している間は、打つたびに待ち時間を数え直す。過ぎてから打つと、全文を確定して次の文へ
#[test]
fn reconvert_typing_wait() {
    let mut r = reconv_rig(60_000);
    r.key(Key::Backspace);
    for _ in 0..4 {
        r.c.reconv_rest(30_000);
        r.typ("a");
    }
    assert_eq!((r.out.as_str(), r.view().text.as_str()), ("", "今日はいい天気でああああ"));
    // 待ち時間の内なら、手を止めた後も文に入る
    r.c.reconv_rest(50_000);
    r.typ("a");
    r.key(Key::Backspace);
    assert_eq!((r.out.as_str(), r.view().text.as_str()), ("", "今日はいい天気でああああ"));
    // 候補を選んでいる間は数えない。そのまま打つと文の中へ入る
    r.key(Key::Space);
    let shown = r.view().text;
    r.c.reconv_rest(300_000);
    r.typ("i");
    assert_eq!((r.out.as_str(), r.view().text), ("", shown.clone() + "い"));
    // 候補を閉じてから数え直す
    r.key(Key::Space);
    r.c.reconv_rest(300_000);
    while r.view().cands.is_some() {
        r.key(Key::Escape);
    }
    let shown = r.view().text;
    r.typ("u");
    assert_eq!((r.out.as_str(), r.view().text), ("", shown.clone() + "う"));
    r.c.reconv_rest(300_000);
    r.typ("e");
    assert_eq!((r.out.as_str(), r.view().text.as_str()), ((shown + "う").as_str(), "え"));
}

/// 長いカタカナ語は、打っている途中でも英語の表記に変わらない
#[test]
fn long_katakana_stays() {
    let mut r = Rig::new();
    r.typ("konpyu-ta-sofuto");
    assert!(r.view().text.starts_with("コンピューター"), "{}", r.view().text);
    r.typ("wea");
    assert_eq!(r.view().text, "コンピューターソフトウェア");
}

/// 文中に打ち足している間の待ち時間は、設定の2倍で3秒まで
#[test]
fn reconvert_typing_wait_length() {
    use std::time::Duration;
    for (set, want) in [(0, 0), (1000, 2000), (1400, 2800), (2000, 3000), (3000, 3000), (5000, 5000)] {
        assert_eq!(crate::compose::typing_wait(Duration::from_millis(set)), Duration::from_millis(want));
    }
}

/// 文節の区切りを動かした後は、選んだ文節の後ろに打ち足せる。元の表記は残る
#[test]
fn reconvert_insert_after_clause() {
    let mut r = reconv_rig(60_000);
    r.key(Key::Space);
    r.key_m(Key::Char('i'), Mods { shift: false, ctrl: true });
    let v = r.view();
    r.typ("a");
    assert_eq!(r.out, "");
    let got = r.view().text;
    assert_eq!(got.replacen('あ', "", 1), v.text);
    assert!(!got.ends_with('あ'), "{got}");
}




/// 本家2.797と同じく、読み全体がジャンル辞書の語ならSpaceの候補の1番目に注釈つきで出す (VMで確かめた並び)。
/// ライブ変換には混ぜない
#[test]
fn genre_word_first_like_official() {
    for (keys, want, genre) in [("housoushi", "方相氏", "方相氏・追儺"), ("ami", "Amy", "合成音声"), ("akutagawaryuunosuke", "芥川竜之介", "文学")] {
        let mut r = Rig::new();
        r.typ(keys);
        let live = r.view().text;
        assert_ne!(live, want, "{keys}: ライブ変換に混ざった");
        r.key(Key::Space);
        r.key(Key::Space);
        let items = r.view().cands.unwrap().items;
        assert_eq!(items[0].text, want, "{keys}: {items:?}");
        assert!(items[0].note.starts_with(genre), "{keys}: {:?}", items[0]);
    }
}

/// ライブ変換の後にSpaceを押した時の候補の文字。
fn listed(r: &mut Rig, keys: &str) -> Vec<String> {
    r.typ(keys);
    r.key(Key::Space);
    r.view().cands.unwrap().items.into_iter().map(|c| c.text).collect()
}

/// 妖怪辞書の語も、読みが一致したら1番目に出る。短い読みで普通の変換を置き換えることはない
#[test]
fn yokai_words() {
    for (keys, want) in [("tukumogami", "付喪神"), ("ipponndatara", "一本だたら"), ("nue", "鵺")] {
        let mut r = Rig::new();
        let items = listed(&mut r, keys);
        assert_eq!(items[0], want, "{keys}: {items:?}");
        assert!(r.view().cands.unwrap().items[0].note.starts_with("妖怪"));
    }
    // ライブ変換には混ぜない。Spaceを押した時は、本家と同じくこちらが先に出る
    for (keys, word) in [("kara", "何羅"), ("hou", "鵬"), ("tennkenn", "天犬")] {
        let mut r = Rig::new();
        r.typ(keys);
        assert_ne!(r.view().text, word);
        r.key(Key::Space);
        assert_eq!(r.view().text, word);
    }
    // 日付の読みでは、普通の変換と日付が先
    let mut r = Rig::new();
    let items = listed(&mut r, "kyou");
    assert_eq!(items[0], "今日");
    assert_eq!(r.view().cands.unwrap().items[1].note, "日付");
    assert!(items.contains(&"蟜".to_string()));
}

/// 長い読みや英字で終わる読みでも、ジャンル辞書の語は1回目のスペースで出る (本家2.877の記録)
#[test]
fn long_genre_words_come_first() {
    for (keys, want) in [
        ("uxeiw", "www"),
        ("huraddouzzumonnsuta-", "フラッドウッズモンスター"),
        ("takahasinorokubeenotanukituki", "高橋の六兵衛の狸憑き"),
        ("mousoukannsyoudaisyourennmei", "妄想感傷代償連盟"),
        ("bokuranozyuurokubittosennsou", "ぼくらの16bit戦争"),
        ("sakamotoryuumonnbunnko", "阪本龍門文庫"),
        ("mari-esupurireonnwarurasu", "マリー・エスプリ・レオン・ワルラス"),
        ("tatesyakainoninngennkannkei", "タテ社会の人間関係"),
        ("bunnkaisonnsyoukougunn", "文化依存症候群"),
        ("kotomatiyokotyou", "ことまち横丁"),
        ("tekitou", "擲桃"),
    ] {
        let mut r = Rig::new();
        r.typ(keys);
        r.key(Key::Space);
        assert_eq!(r.view().text, want, "{keys}");
        // 旧字体の形 (ことまち橫丁) は、辞書の語のすぐ後ろに出さない
        r.key(Key::Space);
        assert!(!r.view().text.contains('橫'), "{keys}");
    }
    let mut r = Rig::new();
    r.cfg.show_genre = false;
    r.typ("sakamotoryuumonnbunnko");
    r.key(Key::Space);
    assert_eq!(r.view().text, "坂本龍門文庫");
}

/// 記号を打って変換すると、ほかの形が並ぶ (本家2.877の記録。・・・→… はWindowsの標準のIMEと同じ)
#[test]
fn symbols_convert_to_other_forms() {
    for (keys, want) in [
        ("[]", &["「」", "【】", "『』", "＜＞", "（）", "《》", "［］"][..]),
        ("/", &["・", "･", "•", "…", "‥", "、", "。", "，", "．"]),
        (".", &["。", "．", "…", "."]),
        ("///", &["・・・", "…", "……"]),
        ("...", &["。。。", "…", "……"]),
        ("!", &["！", "!"]),
        ("zl", &["→", "←", "↑", "↓"]),
        ("&", &["＆", "&"]),
        ("souka///", &["そうか・・・", "そうか…", "そうか……"]),
        ("kyou[]", &["今日「」", "今日【】", "今日『』"]),
    ] {
        let mut r = Rig::new();
        let items = listed(&mut r, keys);
        assert_eq!(items[..want.len().min(items.len())], *want, "{keys}");
        if keys == "[]" {
            assert_eq!(r.view().cands.unwrap().items[0].note, "");
        }
        // ライブ変換を切っている時は、変換・一覧を開く・次の候補
        let mut r = Rig::new();
        r.cfg.live = false;
        r.typ(keys);
        r.key(Key::Space);
        r.key(Key::Space);
        r.key(Key::Space);
        assert_eq!(r.view().text, want[1], "{keys}");
    }
}

/// 選んだ記号は次から先に出る。打っている間の形は変えない
#[test]
fn picked_symbol_is_remembered() {
    let mut r = Rig::new();
    r.typ("///");
    r.key(Key::Space);
    r.key(Key::Space);
    assert_eq!(r.view().text, "…");
    r.key(Key::Enter);
    r.typ("///");
    assert_eq!(r.view().text, "・・・");
    r.key(Key::Space);
    assert_eq!(r.view().text, "…");
}

/// 郵便番号の住所は1番目で、半角と全角の数字、漢数字と続く (本家2.877で住所の検索をオンにした時の記録)
#[test]
fn address_comes_first() {
    let mut r = Rig::new();
    r.cfg.show_postal = true;
    let items = listed(&mut r, "1000001");
    assert_eq!(items[..5], ["東京都千代田区千代田", "1000001", "１０００００１", "百万一", "壱佰萬壱"], "{items:?}");
}

/// 数字と、英語の数の読みの候補 (本家2.877)
#[test]
fn number_candidates() {
    let mut r = Rig::new();
    let items = listed(&mut r, "123");
    assert_eq!(items[..8], ["百二十三", "壱佰弐拾参", "一二三", "壱弐参", "CXXIII", "ＣＸＸＩＩＩ", "１２３", "123"], "{items:?}");
    assert_eq!(r.view().cands.unwrap().items[1].note, "数字表記（大字）");
    r.key(Key::Enter);
    assert_eq!(r.out, "百二十三");
    assert!(r.hist.get("123").is_empty());

    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("wann");
    r.key(Key::Space);
    let first = r.view().text;
    assert_ne!(first, "１");
    r.key(Key::Space);
    let items: Vec<String> = r.view().cands.unwrap().items.into_iter().map(|c| c.text).collect();
    assert_eq!(items[..4], ["１", "Ｉ", "一", "壱"], "{items:?}");
    let at = |s: &str| items.iter().position(|x| x == s).unwrap_or_else(|| panic!("{s}: {items:?}"));
    assert!(at(&first) < at("Ⅰ") && at("Ⅰ") < at("①") && at("①") < at("one") && at("one") < at("話"), "{items:?}");

    // 設定で切れる
    let mut r = Rig::new();
    r.cfg.show_numbers = false;
    let items = listed(&mut r, "wann");
    assert!(!items.contains(&"壱".to_string()), "{items:?}");
}

/// 顔文字・ギリシャ文字は、普通の変換を1画面ほど並べた後に出る (本家2.877)
#[test]
fn faces_after_conversions() {
    for (keys, word, face) in [("neko", "猫", "(=^・^=)"), ("arufa", "アルファ", "α"), ("arigatou", "有難う", "m(_ _)m")] {
        let mut r = Rig::new();
        let items = listed(&mut r, keys);
        let at = |s: &str| items.iter().position(|x| x == s).unwrap_or_else(|| panic!("{s}: {items:?}"));
        assert!(at(word) < at(face) && at(face) <= 24, "{items:?}");
        assert_eq!(items.iter().filter(|s| *s == face).count(), 1);
    }
}

/// 候補を選んでいる間のTabとShift+Tab (本家2.877)
#[test]
fn tab_moves_in_list() {
    let mut r = Rig::new();
    r.typ("kannji");
    r.key(Key::Space);
    let sel = |r: &Rig| r.view().cands.unwrap().sel;
    assert_eq!(sel(&r), 0);
    r.key(Key::Tab);
    r.key(Key::Tab);
    assert_eq!(sel(&r), 2);
    r.key_m(Key::Tab, SHIFT);
    r.key_m(Key::Tab, SHIFT);
    let n = r.view().cands.unwrap().items.len();
    r.key_m(Key::Tab, SHIFT);
    assert_eq!((sel(&r), r.view().cands.unwrap().items.len()), (0, n));
    // ライブ変換を切っている時の、変換した形だけを見せている間はスペースと同じ
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("kannji");
    r.key(Key::Space);
    r.key(Key::Tab);
    assert_eq!(r.view().cands.unwrap().sel, 0);
    assert!(r.view().cands.unwrap().items.len() > 5);
}

/// 新字体を優先する (本家2.877): 旧字体の語は後ろへ回し、3回選ぶか、順位を上げるか、登録したら普通の語と同じに扱う
#[test]
fn new_kanji_first() {
    let at = |items: &[String], s: &str| items.iter().position(|x| x == s).unwrap_or_else(|| panic!("{s}: {items:?}"));
    let mut r = Rig::new();
    let items = listed(&mut r, "sawada");
    assert!(at(&items, "沢田") < at(&items, "澤田"), "{items:?}");
    let pick = |r: &mut Rig| {
        r.out.clear();
        r.typ("sawada");
        r.key(Key::Space);
        for _ in 0..200 {
            if r.view().text == "澤田" {
                break;
            }
            r.key(Key::Space);
        }
        r.key(Key::Enter);
        assert_eq!(r.out, "澤田");
        r.out.clear();
    };
    let first = |r: &mut Rig| {
        r.typ("sawada");
        r.key(Key::Space);
        let t = r.view().text;
        r.key(Key::Escape);
        r.key(Key::Escape);
        r.key(Key::Escape);
        assert!(r.view().text.is_empty());
        t
    };
    let mut r = Rig::new();
    for n in 1..=3 {
        pick(&mut r);
        assert_eq!(r.hist.count("さわだ", "澤田"), n);
        let t = first(&mut r);
        assert_eq!(t == "澤田", n >= 3, "{n}回");
    }
    // 切れば、1回で覚える
    let mut r = Rig::new();
    r.cfg.new_kanji = false;
    pick(&mut r);
    assert_eq!(first(&mut r), "澤田");
    // 順位を上げた語
    let mut r = Rig::new();
    r.hist.set_rank("さわだ", "澤田", 1);
    assert_eq!(first(&mut r), "澤田");
}

/// 再変換した文を、F6やCtrl+Jでひらがなにして、そのまま確定できる (本家2.877)
#[test]
fn reconvert_then_hiragana() {
    for f6 in [true, false] {
        for space in [true, false] {
            let mut r = reconv_rig(1000);
            if space {
                r.key(Key::Space);
            }
            if f6 {
                r.key(Key::F(6));
            } else {
                r.key_m(Key::Char('j'), Mods { shift: false, ctrl: true });
            }
            assert_eq!(r.view().text, "きょうはいいてんきです");
            r.key(Key::Enter);
            assert_eq!(r.out, "きょうはいいてんきです", "f6={f6} space={space}");
        }
    }
}

#[test]
fn typo_does_not_override_dictionary_word() {
    // ついな は辞書の語。打ち間違いの直しで ちなちゃん にしない。
    let keeps = |s: &str| s.contains("つい") || s.contains("追儺") || s.contains("ツイナ");
    for mode in [1u8, 2] {
        let mut r = Rig::new();
        r.cfg.typo_fix = mode;
        // 顔文字の付いた読みなので、顔文字は切って見る
        r.cfg.show_kaomoji = false;
        r.typ("tuinatyann");
        let live = r.view().text.clone();
        assert!(!live.contains("ちな"), "mode {mode}: {live}");
        assert!(keeps(&live), "mode {mode}: {live}");
        r.key(Key::Space);
        let c = r.view().cands.unwrap();
        assert!(!c.items.iter().any(|i| i.text.starts_with("ちな")), "mode {mode}: {:?}", c.items);
        assert_eq!(c.items[0].text, "ついなちゃん", "mode {mode}: {:?}", c.items);
        r.key(Key::Enter);
        assert!(!r.out.contains("ちな"), "mode {mode}: {}", r.out);
        assert!(keeps(&r.out), "mode {mode}: {}", r.out);
    }
}

#[test]
fn typo_does_not_override_user_dictionary_word() {
    let mut r = Rig::new();
    r.cfg.typo_fix = 2;
    r.user.push(UserWord { reading: "ついな".into(), surface: "追儺".into(), kind: "名詞".into(), pack: String::new() });
    r.typ("tuinatyann");
    assert!(!r.view().text.contains("ちな"), "{}", r.view().text);
    r.key(Key::Enter);
    assert!(!r.out.contains("ちな"), "{}", r.out);
}

fn open_zenz() -> Option<tzk_zenz::Zenz> {
    // ARM64のビルドにはzenzの計算が入っていない
    if cfg!(target_arch = "aarch64") {
        return None;
    }
    let path = root().join("assets").join("zenz").join("ggml-model-Q5_K_M.gguf");
    if !path.is_file() {
        println!("モデルがないのでテストを飛ばす: {}", path.display());
        return None;
    }
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8) as i32;
    Some(tzk_zenz::Zenz::open(&path, threads).expect("モデルを開けない"))
}

#[test]
fn zenz_converts_sentence() {
    let Some(z) = open_zenz() else { return };
    let mut r = Rig::new();
    r.cfg.zenz = true;
    r.zenz = Some(z);
    r.typ("kyouhaiitenkidesu");
    assert_eq!(r.view().text, "今日はいい天気です");
    r.key(Key::Space);
    r.key(Key::Enter);
    assert_eq!(r.out, "今日はいい天気です");
}

#[test]
fn zenz_uses_left_context() {
    let Some(z) = open_zenz() else { return };
    let mut r = Rig::new();
    r.cfg.zenz = true;
    r.zenz = Some(z);
    r.typ("isyade");
    r.key(Key::Enter);
    assert_eq!(r.out, "医者で");
    // 「を」はwoで打つ (haonuitaでは「はおぬいた」になる)
    r.typ("hawonuita");
    assert_eq!(r.view().text, "歯を抜いた");
    r.key(Key::Enter);
    assert_eq!(r.out, "医者で歯を抜いた");
}

#[test]
fn zenz_does_not_override_calc_postal_user_word() {
    let Some(z) = open_zenz() else { return };
    let mut r = Rig::new();
    r.cfg.zenz = true;
    r.zenz = Some(z);
    // 計算の答えは2番目、郵便番号の住所は数字の書き方の後ろ (本家の一覧にはどちらも無い)
    r.typ("12tasu32");
    r.key(Key::Space);
    assert_eq!(r.view().cands.unwrap().items[1].text, "44");
    r.key(Key::Escape);
    r.key(Key::Escape);
    r.typ("1000001");
    r.key(Key::Space);
    let c = r.view().cands.unwrap();
    assert!(c.items[..9].iter().any(|c| c.text == "東京都千代田区千代田"), "{:?}", c.items);
    r.key(Key::Escape);
    r.key(Key::Escape);
    // ユーザー辞書: 登録した表記を 1 位に (zenz の greedy な文にしない)
    r.user.push(UserWord { reading: "ついなきょう".into(), surface: "追儺経".into(), kind: "名詞".into(), pack: String::new() });
    {
        let mut e = engine().lock().unwrap();
        e.user_add("ついなきょう", "追儺経", "はしら", "柱", 1500, false);
    }
    r.typ("tuinakyou");
    r.key(Key::Space);
    let shown = r.view().text.clone();
    {
        let mut e = engine().lock().unwrap();
        e.user_clear();
    }
    assert_eq!(shown, "追儺経");
    r.key(Key::Enter);
    assert_eq!(r.out, "追儺経");
}




/// ライブ変換のままEnterで確定した時に、打ちかけの字が消えない。
#[test]
fn enter_keeps_pending_letters_in_live() {
    for (pack, keys, want) in [(true, "ka", "かABC"), (false, "ka", "かABC")] {
        let mut r = Rig::new();
        r.cfg.live = true;
        if pack {
            r.table = Table::mac_default();
            r.table.add_tuinazik_pack();
        }
        r.typ(keys);
        for c in ['A', 'B', 'C'] {
            r.key_m(Key::Char(c), Mods { shift: true, ..Default::default() });
        }
        let shown = r.view().text;
        r.key(Key::Enter);
        assert_eq!((shown.as_str(), r.out.as_str()), (want, want), "pack={pack}");
    }
    for s in ["kan", "kak", "nihon", "kakaky"] {
        let mut r = Rig::new();
        r.cfg.live = true;
        r.typ(s);
        let shown = r.view().text;
        r.key(Key::Enter);
        let want = shown.strip_suffix('n').map(|x| format!("{x}ん")).unwrap_or(shown);
        assert_eq!(r.out, want, "{s}");
    }
}

#[test]
fn deferred_typing_matches_sync_zenz() {
    let Some(z) = open_zenz() else { return };
    let mut r = Rig::new();
    r.cfg.zenz = true;
    r.zenz = Some(z);
    let cases: [(&str, &str); 14] = [
        ("", "kyouhaiitenkidesu"),
        ("", "isyade"),
        ("医者で", "hawonuita"),
        ("", "ashitanoasamoraisan"),
        ("", "watashihagakuseidesu"),
        ("", "korewapenndesu"),
        ("", "dokonikaeruga"),
        ("", "konnniyori"),
        ("", "arigatougozaimasu"),
        ("", "nyuuryokushiteimasu"),
        ("", "nihongonobunshou"),
        ("", "shigotooouwaru"),
        ("", "mainichigakkouniiku"),
        ("", "kanojohatoshoshitsu"),
    ];
    for (ctx, keys) in cases {
        r.reset_state();
        r.out.push_str(ctx);
        r.typ(keys);
        let sync_live = r.view().text;
        r.key(Key::Enter);
        let sync_out = r.out.clone();

        r.reset_state();
        r.out.push_str(ctx);
        r.typ_defer(keys);
        let _ = r.refine_now();
        let defer_live = r.view().text;
        r.key(Key::Enter);
        let defer_out = r.out.clone();
        assert_eq!(defer_live, sync_live, "live {keys:?} ctx={ctx:?}");
        assert_eq!(defer_out, sync_out, "commit {keys:?} ctx={ctx:?}");
    }
}

#[test]
fn refined_surfaces_stay_on_next_key() {
    let Some(z) = open_zenz() else { return };
    let mut r = Rig::new();
    r.cfg.zenz = true;
    r.zenz = Some(z);
    let cases = [
        "kyouhaiitenkidesu",
        "isyade",
        "ashitanoasamoraisan",
        "watashihagakuseidesu",
        "korewapenndesu",
        "dokonikaeruga",
        "nyuuryokushiteimasu",
        "nihongonobunshou",
        "kanojohatoshoshitsu",
    ];
    let mut found = false;
    for keys in cases {
        r.reset_state();
        r.typ_defer(keys);
        let engine_live = r.view().text;
        let _ = r.refine_now();
        let refined = r.view().text;
        if refined == engine_live {
            continue;
        }
        found = true;
        let refined_segs = r.c.live_segs().to_vec();
        r.key_defer(Key::Char('a'));
        let segs = r.c.live_segs().to_vec();
        let mut kept = 0;
        for (i, (rd, sf)) in segs.iter().enumerate() {
            let Some((rr, rs)) = refined_segs.get(i) else { break };
            if rd != rr {
                break;
            }
            assert_eq!(sf, rs, "refined surface lost at {i} ({keys})");
            kept += 1;
        }
        assert!(kept > 0, "no refined prefix kept for {keys}");
        let shown = r.view().text;
        assert!(!shown.is_empty(), "shown empty for {keys}");
        break;
    }
    assert!(found, "zenz refined none of the cases");
}

#[test]
fn deferred_stale_job_is_ignored() {
    let Some(z) = open_zenz() else { return };
    let mut r = Rig::new();
    r.cfg.zenz = true;
    r.zenz = Some(z);
    // 次のキーが来たら捨てる
    r.typ_defer("kyouhaiitenkidesu");
    let job = r.make_job().expect("job");
    let sel = r.select_job(&job);
    r.key_defer(Key::Char('a'));
    let before = r.view().text;
    assert!(!r.apply_selected(&job, &sel));
    assert_eq!(r.view().text, before);
    // Enter の後は捨てる
    r.reset_state();
    r.typ_defer("kyouhaiitenkidesu");
    let job = r.make_job().expect("job");
    let sel = r.select_job(&job);
    r.key(Key::Enter);
    let committed = r.out.clone();
    assert!(!r.apply_selected(&job, &sel));
    assert_eq!(r.out, committed);
    // 変換中は捨てる
    r.reset_state();
    r.typ_defer("kyouhaiitenkidesu");
    let job = r.make_job().expect("job");
    let sel = r.select_job(&job);
    r.key(Key::Space);
    assert!(r.c.is_converting());
    let conv = r.view();
    assert!(!r.apply_selected(&job, &sel));
    assert!(r.c.is_converting());
    assert_eq!(r.view(), conv);
}

#[test]
fn zenz_select_cancel_returns_none_promptly() {
    let Some(mut z) = open_zenz() else { return };
    let nbest = vec![
        "今日はいい天気です".to_string(),
        "今日は良い天気です".to_string(),
        "今日はいい天気ですね".to_string(),
    ];
    let cancel = AtomicBool::new(true);
    let t = Instant::now();
    let got = z.select_within("", "", "きょうはいいきです", &nbest, 5, None, Some(&cancel));
    let ms = t.elapsed().as_millis();
    println!("select_cancel: {got:?} {ms}ms");
    assert!(got.is_none());
    assert!(ms < 100, "cancel took {ms}ms");
}

#[test]
fn deferred_typing_time_is_like_zenz_off() {
    let Some(z) = open_zenz() else { return };
    let keys = "kyouhaiitenkidesu";
    let n = keys.chars().count() as f64;
    let mut warm = Rig::new();
    warm.cfg.zenz = false;
    warm.typ("korewapenndesu");
    let mut off = Rig::new();
    off.cfg.zenz = false;
    let t = Instant::now();
    off.typ(keys);
    let off_ms = t.elapsed().as_secs_f64() * 1000.0;
    let mut r = Rig::new();
    r.cfg.zenz = true;
    r.zenz = Some(z);
    let t = Instant::now();
    r.typ_defer(keys);
    let defer_ms = t.elapsed().as_secs_f64() * 1000.0;
    assert!(r.c.take_refine_wanted());
    println!("per-key ms: zenz off {:.2}, deferred {:.2}", off_ms / n, defer_ms / n);
}



/// 打ちかけのnは、本家の表では見えているまま、Windows向けの表では「ん」で確定する。
#[test]
fn pending_n_on_enter() {
    for (exact, want) in [(true, "かn"), (false, "かん")] {
        let mut r = Rig::new();
        r.table = if exact { Table::mac_default_exact() } else { Table::mac_default() };
        r.cfg.live = false;
        r.typ("kan");
        r.key(Key::Enter);
        assert_eq!(r.out, want);
    }
}

/// 記録の書き方 (<S-left>・<C-b>・<space>) のキー。
fn token(t: &str) -> Option<(Key, Mods)> {
    let mut m = Mods::default();
    let Some(mut name) = t.strip_prefix('<').and_then(|x| x.strip_suffix('>')) else {
        let c = t.chars().next()?;
        m.shift = c.is_ascii_uppercase();
        return Some((Key::Char(c), m));
    };
    while name.len() > 2 && name.as_bytes()[1] == b'-' {
        match name.as_bytes()[0] {
            b'S' => m.shift = true,
            b'C' => m.ctrl = true,
            _ => return None,
        }
        name = &name[2..];
    }
    let k = match name {
        "space" => Key::Space,
        "bs" => Key::Backspace,
        "del" => Key::Delete,
        "esc" => Key::Escape,
        "enter" | "ret" => Key::Enter,
        "left" => Key::Left,
        "right" => Key::Right,
        "up" => Key::Up,
        "down" => Key::Down,
        "home" => Key::Home,
        "end" => Key::End,
        "pgup" => Key::PageUp,
        "pgdn" => Key::PageDown,
        "tab" => Key::Tab,
        _ => match (name.strip_prefix('F').and_then(|n| n.parse().ok()), name.chars().next()) {
            (Some(n), _) => Key::F(n),
            (None, Some(c)) if name.chars().count() == 1 => Key::Char(c),
            _ => return None,
        },
    };
    Some((k, m))
}

fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        let mut t = c.to_string();
        if c == '<' {
            t.extend(it.by_ref().take_while(|c| *c != '>'));
            t.push('>');
        }
        out.push(t);
    }
    out
}

/// 1打ごとの見え方を、Macの記録と同じ形 (確定した文|未確定の文|1|選んでいる所の始まり,長さ) に。
fn record(r: &mut Rig, keys: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for t in tokens(keys) {
        let before = r.out.len();
        if t != "<wait>" {
            let (k, m) = token(&t)?;
            r.key_m(k, m);
        }
        let v = r.view();
        let (at, len) = match v.spans.iter().find(|s| s.kind == SpanKind::Focus) {
            Some(s) => (s.start, s.len),
            None => (v.caret, 0),
        };
        out.push(format!("{}|{}|1|{at},{len}", &r.out[before..], v.text));
    }
    Some(out)
}

/// 1打ごとの見え方の形 (data/mac_select.tsv の3列目)。
fn shape(committed: bool, v: &View) -> String {
    let n = u16len(&v.text);
    let s = match v.spans.iter().find(|s| s.kind == SpanKind::Focus) {
        Some(f) => format!("S{}{}", if f.start > 0 { "<" } else { "" }, if f.start + f.len < n { ">" } else { "" }),
        None if n == 0 => "0".into(),
        None if v.caret == 0 => "|_".into(),
        None if v.caret == n => "_|".into(),
        None => "_|_".into(),
    };
    format!("{}{s}", if committed { "+" } else { "" })
}

/// 候補を選ぶキーが、本家の記録と同じ動きをするか (4組に分けて並べて流す)。
fn mac_select(part: usize) {
    ENGINE_NO.set(part);
    let mut bad = Vec::new();
    let all: Vec<&str> = include_str!("../data/mac_select.tsv").lines().filter(|l| !l.starts_with('#')).collect();
    assert!(all.len() > 500);
    for l in all.iter().skip(part).step_by(4) {
        let mut f = l.split('\t');
        let (live, keys, want) = (f.next().unwrap(), f.next().unwrap(), f.next().unwrap());
        let mut r = Rig::new();
        r.cfg.live = live == "1";
        r.table = Table::mac_default_exact();
        let mut got = Vec::new();
        for t in tokens(keys) {
            let before = r.out.len();
            let (k, m) = token(&t).unwrap();
            r.key_m(k, m);
            if t.len() > 1 || !got.is_empty() {
                got.push(shape(r.out.len() > before, &r.view()));
            }
        }
        let got = got.join(" ");
        if got != want {
            bad.push(format!("{keys}\n  本家 {want}\n  今   {got}"));
        }
    }
    assert!(bad.is_empty(), "{}本\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn mac_select_1() {
    mac_select(0);
}

#[test]
fn mac_select_2() {
    mac_select(1);
}

#[test]
fn mac_select_3() {
    mac_select(2);
}

#[test]
fn mac_select_4() {
    mac_select(3);
}

#[test]
fn fuzz_voice() {
    fuzz(1, true);
}

/// でたらめなキーの並びで、落ちないことと、見えている形が崩れないことを確かめる。TZK_FUZZ=回数で増やせる
fn fuzz(part: u64, voice: bool) {
    ENGINE_NO.set(part as usize);
    let runs: u64 = std::env::var("TZK_FUZZ").ok().and_then(|s| s.parse().ok()).unwrap_or(40);
    for i in 0..runs {
        let seed = i * 4 + part;
        let mut x = seed.wrapping_mul(0x9E3779B97F4A7C15) ^ 0x1234_5678_9ABC_DEF1;
        let mut rnd = move |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) % n
        };
        let mut r = Rig::new();
        r.cfg.live = rnd(3) != 0;
        r.cfg.atok_keys = rnd(5) == 0;
        r.cfg.group_cands = rnd(3) == 0;
        r.cfg.latin = rnd(3) == 0;
        r.cfg.show_english = rnd(4) == 0;
        r.cfg.show_synonyms = rnd(4) == 0;
        r.cfg.space2 = rnd(4) == 0;
        r.cfg.typo_fix = rnd(3) as u8;
        r.cfg.punct_commit = rnd(4) == 0;
        if rnd(3) == 0 {
            r.table = Table::mac_default_exact();
        }
        const WORDS: [&str; 22] = [
            "kyou", "ha", "ame", "watasi", "no", "neko", "10", "12+3", "1000001", "tenki", "arufa", "nn", "n", "k", "sh", "iphone", "A", "!", "?", ",", ".", "arigatou",
        ];
        // 声で入れた文 (長い文・短い文)
        const HEARD: [&str; 4] = [
            "結末/けつまつ//結末>月末>げつまつ>900/結末に>月末は>げつまつわ>2000|に/に/k|道具/どうぐ//道具>寓話>ぐうわ>700/道具>同僚>どうりょう>800|の/の/k|経験/けいけん//経験>点検>てんけん>300|を/を/k|し/し/k|ます/ます/k/ます>ました>ました>400|。/。/k",
            "経験/けいけん//経験>点検>てんけん>300|中/ちゅう|です/です/k/です>でした>でした>600",
            "道具/どうぐ|は/は/k|経験/けいけん//経験>点検>てんけん>300|で/で/k|結末/けつまつ//結末>今日>きょう>900|ですか/ですか/k|？/？/k",
            "雨/あめ//雨>飴>あめえ>300|です/です/k|\n/\n|道具/どうぐ//道具>同僚>どうりょう>800|が/が/k",
        ];
        let mut log = String::new();
        for _ in 0..30 {
            if voice && r.c.is_empty() {
                let h = rnd(4) as usize;
                log += &format!(" 声{h}");
                r.hear(HEARD[h]);
                r.key(Key::Space);
            }
            // 打ちかけの文や、選んでいる途中にも声を足す
            if voice && rnd(9) == 0 {
                let h = rnd(4) as usize;
                log += &format!(" 声{h}");
                r.hear(HEARD[h]);
            }
            let before = r.view();
            let conv = before.cands.is_some();
            let shift = Mods { shift: true, ctrl: false };
            let ctrl = Mods { shift: false, ctrl: true };
            let (k, m) = match rnd(if conv { 40 } else { 60 }) {
                0..=3 => (Key::Space, Mods::default()),
                4 => (Key::Space, shift),
                5 | 6 => (Key::Down, Mods::default()),
                7 | 8 => (Key::Up, Mods::default()),
                9 | 10 => (Key::Right, Mods::default()),
                11 | 12 => (Key::Left, Mods::default()),
                13 | 14 => (Key::Left, shift),
                15 | 16 => (Key::Right, shift),
                17 => (Key::Enter, Mods::default()),
                18 | 19 => (Key::Escape, Mods::default()),
                20 | 21 => (Key::Backspace, Mods::default()),
                22 => (Key::Delete, Mods::default()),
                23 => (Key::PageDown, Mods::default()),
                24 => (Key::PageUp, Mods::default()),
                25 => (Key::Tab, Mods::default()),
                26 => (Key::F(6 + rnd(5) as u8), Mods::default()),
                27..=31 => (Key::Char((b'a' + rnd(26) as u8) as char), ctrl),
                32 => (Key::Char(';'), ctrl),
                33 => (Key::Char((b'0' + rnd(10) as u8) as char), Mods::default()),
                34 => (Key::Up, Mods { shift: true, ctrl: true }),
                35 => (Key::Delete, ctrl),
                36 => {
                    log += " extra";
                    r.extra(rnd(2) == 0);
                    continue;
                }
                37 => (if rnd(2) == 0 { Key::Home } else { Key::End }, Mods::default()),
                38 if voice => (Key::Delete, shift),
                _ => {
                    let w = WORDS[rnd(WORDS.len() as u64) as usize];
                    log += &format!(" {w}");
                    r.typ(w);
                    continue;
                }
            };
            log += &format!(" {}{}{k:?}", if m.ctrl { "C-" } else { "" }, if m.shift { "S-" } else { "" });
            let out = r.out.clone();
            r.key_m(k, m);
            let v = r.view();
            let at = || format!("seed {seed} live {} :{log}\n前[{}] 後[{}]", r.cfg.live, before.text, v.text);
            let len = v.text.encode_utf16().count();
            assert!(v.caret <= len && v.anchor <= len, "カーソルの位置 {} {} / {len} {}", v.caret, v.anchor, at());
            let mut end = 0;
            for s in &v.spans {
                assert!(s.start >= end && s.start + s.len <= len, "区間 {:?} {}", v.spans, at());
                end = s.start + s.len;
            }
            if let Some(c) = &v.cands {
                assert!(c.sel < c.items.len() && c.top <= c.sel && c.sel < c.top + c.page_size, "選んでいる行 {} {} / {} {}", c.sel, c.top, c.items.len(), at());
                assert!(!v.text.is_empty(), "一覧だけが残った {}", at());
            }
            // Enterは、見えている形をそのまま確定する (打ちかけのnを「ん」にする表があるので、英字を含む時は見ない)
            let predict = before.cands.as_ref().filter(|c| c.kind == ListKind::Predict);
            if let (Key::Enter, Some(c)) = (k, predict) {
                let fixed: String = String::from_utf16_lossy(&before.text.encode_utf16().take(before.anchor).collect::<Vec<_>>());
                assert_eq!(r.out[out.len()..], format!("{fixed}{}", c.items[c.sel].text), "予測を確定した形 {}", at());
            } else if k == Key::Enter && m == Mods::default() && r.c.is_empty() && !before.text.contains(|c: char| c.is_ascii_alphabetic()) {
                assert_eq!(r.out[out.len()..].replace('\n', NEW_LINE), before.text, "確定した形 {}", at());
            }
            // 選んでいる間の移動では、読みは変わらない
            let moves = matches!(k, Key::Space | Key::Up | Key::Down | Key::Left | Key::Right | Key::PageUp | Key::PageDown | Key::Escape) && !m.ctrl;
            // (声の1段目に戻る時は、元の読みに戻る)
            if conv && predict.is_none() && moves && v.cands.is_some() && r.out == out && !voice {
                assert_eq!(v.reading, before.reading, "読み {}", at());
            }
        }
    }
}

#[test]
fn fuzz_1() {
    fuzz(0, false);
}

#[test]
fn fuzz_2() {
    fuzz(1, false);
}

#[test]
fn fuzz_3() {
    fuzz(2, false);
}

#[test]
fn fuzz_4() {
    fuzz(3, false);
}

/// 選ぶ時のキーごとの時間。TZK_ZENZ=1で、zenzの選び直しが済んだ後と、済む前のスペースも測る
#[test]
#[ignore]
fn select_bench() {
    let zenz = std::env::var("TZK_ZENZ").is_ok();
    let texts = ["kyou", "migihaji", "kyouhaamedesu", "watasihakyouhaisyaniikimasu", "asitanokaiginosiryouwosakuseisitekudasaitotanomaremasita",
        "kinouhatotemotenkigayokattanodekouennisanponiittearukimawatteimasitagaotouga"];
    let mut sums: std::collections::BTreeMap<&str, Vec<f64>> = Default::default();
    for (i, keys) in texts.iter().enumerate() {
        for early in [false, true] {
            if early && !zenz {
                continue;
            }
            let mut r = Rig::new();
            r.typ("a");
            r.key(Key::Escape);
            if zenz {
                r.cfg.zenz = true;
                r.zenz = open_zenz();
                r.typ_defer(keys);
                if !early {
                    r.refine_now();
                }
            } else {
                r.typ(keys);
            }
            let steps: [(&str, Key, Mods); 5] = [
                (if early { "1:Space(選び直す前)" } else { "1:Space" }, Key::Space, Mods::default()),
                ("2:次の候補", Key::Space, Mods::default()),
                ("3:→", Key::Right, Mods::default()),
                ("4:Shift+←", Key::Left, Mods { shift: true, ..Default::default() }),
                ("5:Enter", Key::Enter, Mods::default()),
            ];
            let mut line = format!("{i} {:>2}字", r.c.last_reading_len());
            for (name, k, m) in steps {
                let t = std::time::Instant::now();
                r.key_m(k, m);
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                line += &format!("  {name} {ms:.1}");
                sums.entry(name).or_default().push(ms);
            }
            println!("{line}");
        }
    }
    for (k, v) in sums {
        println!("{k}: 平均{:.1}ms 最大{:.1}ms", v.iter().sum::<f64>() / v.len() as f64, v.iter().cloned().fold(0.0, f64::max));
    }
}

/// 読みごとの一覧を見る。TZK_KEYS=打鍵をスペースで区切った並び
#[test]
#[ignore]
fn list_dump() {
    for keys in std::env::var("TZK_KEYS").unwrap().split(' ') {
        let mut r = Rig::new();
        if std::env::var("TZK_ZENZ").is_ok() {
            r.cfg.zenz = true;
            r.zenz = open_zenz();
            r.typ_defer(keys);
            print!("{} → ", r.view().text);
            r.refine_now();
        } else {
            r.typ(keys);
        }
        let live = r.view().text;
        r.key(Key::Space);
        let c = r.view().cands.map(|c| c.items).unwrap_or_default();
        println!("{keys} [{live}] {}", c.iter().map(|c| format!("{}{}", c.text, c.used)).collect::<Vec<_>>().join(" "));
    }
}

/// Macの記録と同じ打鍵を流して、同じ形で書き出す。TZK_SEQS=打鍵の並び (1行1本)、TZK_SEQS_OUT=書き出し先、TZK_LIVE=0でライブ変換オフ
#[test]
#[ignore]
fn mac_keys_dump() {
    let src = std::fs::read_to_string(std::env::var("TZK_SEQS").unwrap()).unwrap();
    let mut out = String::new();
    for l in src.lines().map(|l| l.split('\t').next().unwrap_or("")).filter(|l| !l.is_empty()) {
        let mut r = Rig::new();
        r.cfg.live = std::env::var("TZK_LIVE").as_deref() != Ok("0");
        r.cfg.atok_keys = std::env::var("TZK_ATOK").is_ok();
        r.table = Table::mac_default_exact();
        if let Some(v) = record(&mut r, l) {
            out.push_str(&format!("{l}\t{}\n", v.join("\t")));
        }
    }
    std::fs::write(std::env::var("TZK_SEQS_OUT").unwrap(), out).unwrap();
}

/// 順位を変えた語の一覧は登録した順。段を変えても順は変わらず、標準に戻すと消える。
#[test]
fn ranked_list_keeps_order() {
    let mut h = crate::store::History::memory();
    h.set_rank("ねこ", "猫", -1);
    h.set_rank("いぬ", "犬", 1);
    h.set_rank("とり", "鳥", 2);
    h.set_rank("ねこ", "猫", -2);
    let list = |h: &crate::store::History| h.ranked().iter().map(|(r, s, n)| format!("{r}{s}{n}")).collect::<Vec<_>>();
    assert_eq!(list(&h), ["ねこ猫-2", "いぬ犬1", "とり鳥2"]);
    h.set_rank("いぬ", "犬", 0);
    assert_eq!(list(&h), ["ねこ猫-2", "とり鳥2"]);
}

/// 打ちかけの読みごとに、予測に出る語を並べる。
/// `cargo test --release -p tzk-core prediction_dump -- --ignored --nocapture`
#[test]
#[ignore]
fn prediction_dump() {
    let mut e = engine().lock().unwrap();
    for reading in "きょう きょうは おは おはよ あり ありが おつ おつか よろ よろし かん かんじ かいぎ しりょ でん でんし わた わたし おも おもし たの たのし べん べんきょ しご しごと ありがとうご おねが すみま もうし にほ にほん がっこ せんせ こん こんど あし あした むず むずか ていねい さくせ かくに れんら おく おくり つか つかい できま わか わかり".split(' ') {
        let a = Instant::now();
        let v = e.complete_words(reading, 8, 8);
        println!("{reading} {:.2}ms: {}", a.elapsed().as_secs_f64() * 1000.0, v.iter().map(|x| x.1.as_str()).collect::<Vec<_>>().join(" "));
    }
}

// ---------------------------------------------------------------- 本家2.873の追従

const SHIFT: Mods = Mods { shift: true, ctrl: false };
const CTRL_SHIFT: Mods = Mods { shift: true, ctrl: true };

/// かなの直後の「"」で、濁点 → 半濁点 → 外す、と回る。
#[test]
fn voicing_cycle() {
    let quote = Key::Char('"');
    let turns = |r: &mut Rig, n: usize| -> Vec<String> {
        (0..n)
            .map(|_| {
                r.key_m(quote, SHIFT);
                r.view().reading
            })
            .collect()
    };
    for (all, typed, want) in [
        (true, "ka", &["が", "か\u{309a}", "か", "が"][..]),
        (true, "a", &["あ\u{3099}", "あ\u{309a}", "あ"]),
        (true, "kyouha", &["きょうば", "きょうぱ", "きょうは"]),
        (true, "nannde", &["なんて\u{309a}", "なんて", "なんで"]),
        (false, "ka", &["か\u{309a}", "か"]),
        (false, "kyouha", &["きょうば", "きょうぱ", "きょうは"]),
    ] {
        let mut r = Rig::new();
        r.cfg.voicing_all = all;
        r.typ(typed);
        assert_eq!(turns(&mut r, want.len()), want, "{typed} {all}");
        assert_eq!(r.out, "");
    }
    // ⌫は、濁点と付いている字をまとめて消す
    let mut r = Rig::new();
    r.typ("ka");
    r.key_m(quote, SHIFT);
    r.key_m(quote, SHIFT);
    r.typ("i");
    assert_eq!(r.view().reading, "か\u{309a}い");
    r.key(Key::Backspace);
    r.key(Key::Backspace);
    assert!(r.c.is_empty());
    // カーソルは、濁点と付いている字の間に止まらない
    let mut r = Rig::new();
    r.typ("ika");
    turns(&mut r, 2);
    r.key_m(Key::Char('b'), Mods { shift: false, ctrl: true });
    r.typ("u");
    assert_eq!(r.view().reading, "いうか\u{309a}");
}

/// 「"」がそのまま入る時: 打ちかけの文が無い・かなの後ではない・設定がオフ。
#[test]
fn voicing_cycle_leaves_plain_quotes() {
    let quote = Key::Char('"');
    let mut r = Rig::new();
    r.key_m(quote, SHIFT);
    assert_eq!(r.view().text, "”");
    for (on, typed, want) in [(true, "ka.", "か。”"), (true, "ka-", "かー”"), (true, "k", "k”"), (false, "ka", "か”")] {
        let mut r = Rig::new();
        r.cfg.live = false;
        r.cfg.voicing = on;
        r.typ(typed);
        r.key_m(quote, SHIFT);
        assert_eq!(r.view().text, want, "{typed}");
    }
}

/// 候補で選んだ直後のヰ・ゝなどは、その字に濁点が付く。
#[test]
fn voicing_cycle_on_chosen() {
    for (typed, chosen, want) in [
        ("odoriji", "ゝ", ["ゞ", "ゝ\u{309a}", "ゝ", "ゞ"]),
        ("i", "ヰ", ["ヸ", "ヰ\u{309a}", "ヰ", "ヸ"]),
        ("e", "ヱ", ["ヹ", "ヱ\u{309a}", "ヱ", "ヹ"]),
    ] {
        let mut r = Rig::new();
        r.typ(typed);
        for _ in 0..60 {
            r.key(Key::Space);
            if r.view().text == chosen {
                break;
            }
        }
        assert_eq!(r.view().text, chosen);
        for w in want {
            r.key_m(Key::Char('"'), SHIFT);
            assert_eq!(r.view().text, w, "{chosen}");
        }
        r.key(Key::Enter);
        assert_eq!(r.out, want[3]);
    }
}

/// 踊り字は一覧の前に並び、その後ろに普通の候補が続く。
#[test]
fn iteration_marks() {
    let marks = ["ゝ", "ゞ", "ヽ", "ヾ", "々"];
    for (typed, want) in [("odoriji", &marks[..]), ("kurikaesi", &marks[..]), ("dou", &["〃"]), ("onaji", &["々"])] {
        let mut r = Rig::new();
        r.typ(typed);
        r.key(Key::Space);
        let c = r.view().cands.unwrap();
        let got: Vec<&str> = c.items.iter().take_while(|c| c.note == "踊り字").map(|c| c.text.as_str()).collect();
        assert_eq!(got, want, "{typed}");
        let n = r.view().reading.chars().count();
        assert!(c.items.iter().skip(want.len()).all(|c| c.used != n || !want.contains(&c.text.as_str())), "{typed}");
        assert_eq!(c.sel, 0);
    }
}

/// 1番目の候補から↑で、歴史的仮名遣い、文字種の形の順に出る。文字種のキーは今までの形を選ぶ。
#[test]
fn old_kana_above_forms() {
    for (typed, want) in [
        ("ui", ["ゐ", "ヰ", "うい", "ウイ"]),
        ("ue", ["ゑ", "ヱ", "うえ", "ウエ"]),
    ] {
        let mut r = Rig::new();
        r.typ(typed);
        r.key(Key::Space);
        for w in want {
            r.key(Key::Up);
            assert_eq!(r.view().text, w);
        }
        for _ in 0..7 {
            r.key(Key::Up);
        }
        assert_eq!(r.view().text, typed);
        r.key(Key::Up);
        assert_eq!(r.view().text, typed);
        r.key(Key::PageDown);
        r.key(Key::PageUp);
        assert_eq!(r.view().cands.unwrap().sel, 0);
        r.key(Key::F(7));
        assert_eq!(r.view().text, want[3]);
        r.key(Key::F(8));
        assert_eq!(r.view().text, crate::text::to_half_katakana(want[3]));
    }
    // 選んだヰに濁点が付く
    let mut r = Rig::new();
    r.typ("ui");
    r.key(Key::Space);
    r.key(Key::Up);
    r.key(Key::Up);
    r.key_m(Key::Char('"'), SHIFT);
    assert_eq!(r.view().text, "ヸ");
}

/// 候補を選んだ直後の「ー」は、確定せずに語の続きになる。
#[test]
fn long_mark_joins_chosen() {
    for live in [true, false] {
        for spaces in 1..=3 {
            let mut r = Rig::new();
            r.cfg.live = live;
            r.typ("pasuki");
            for _ in 0..spaces {
                r.key(Key::Space);
            }
            r.typ("-");
            assert_eq!(r.out, "", "{live} {spaces}");
            assert_eq!(r.view().reading, "ぱすきー", "{live} {spaces}");
            // ほかの字は今までどおり確定してから入る
            r.key(Key::Space);
            r.typ("a");
            assert!(!r.out.is_empty());
            assert_eq!(r.view().reading, "あ");
        }
    }
}

/// Ctrl+Shift+Spaceで、確定せずに文の途中へ空白が入る。
#[test]
fn space_inside_composition() {
    let mut r = Rig::new();
    assert!(!r.key_m(Key::Space, CTRL_SHIFT));
    r.typ("kyouha");
    r.key_m(Key::Space, CTRL_SHIFT);
    assert_eq!(r.view().text, "今日は\u{3000}");
    r.typ("haredesu");
    assert_eq!(r.view().text, "今日は\u{3000}晴れです");
    assert_eq!(r.out, "");
    r.key(Key::Enter);
    assert_eq!(r.out, "今日は\u{3000}晴れです");
    // 候補を選んでいる時は、選んだ文節のすぐ後ろに入り、選んだ字は変わらない
    let mut r = Rig::new();
    r.typ("kyouhatenkigaiidesune");
    r.key(Key::Space);
    r.key(Key::Space);
    let chosen = {
        let v = r.view();
        let c = v.cands.unwrap();
        c.items[c.sel].text.clone()
    };
    r.key_m(Key::Space, CTRL_SHIFT);
    let v = r.view();
    assert_eq!(v.text, format!("{chosen}\u{3000}天気がいいですね"));
    assert_eq!(v.caret, u16len(&chosen) + 1);
    assert!(v.cands.is_none());
    r.key_m(Key::Char(' '), CTRL_SHIFT);
    assert_eq!(r.view().text, format!("{chosen}\u{3000} 天気がいいですね"));
    r.key(Key::Enter);
    assert_eq!(r.out, format!("{chosen}\u{3000} 天気がいいですね"));
}

/// 「けいせん」の候補の8番目から、罫線の128字が並ぶ。まとめる設定なら1つのフォルダになる。
#[test]
fn ruled_lines() {
    let open = |r: &mut Rig| {
        r.typ("keisen");
        r.key(Key::Space);
        r.view().cands.unwrap()
    };
    let mut r = Rig::new();
    let c = open(&mut r);
    let lines: Vec<&Cand> = c.items.iter().filter(|c| c.note == "罫線").collect();
    assert_eq!(lines.len(), 128);
    assert!(c.items[..7].iter().all(|c| c.note != "罫線"));
    assert!(c.items[7..135].iter().map(|c| c.text.chars().next().unwrap()).eq('\u{2500}'..='\u{257f}'));
    // 選んだ字は学習して、次は罫線の先頭に出る
    for _ in 0..9 {
        r.key(Key::Space);
    }
    let v = r.view().text;
    assert_eq!(v, "│");
    r.key(Key::Enter);
    let c = open(&mut r);
    assert_eq!((c.items[7].text.as_str(), c.items[8].text.as_str(), c.items[9].text.as_str()), ("│", "─", "━"));

    let mut r = Rig::new();
    r.cfg.group_cands = true;
    let c = open(&mut r);
    assert_eq!((c.items[7].text.as_str(), c.items[7].kind, c.items[7].children.len()), ("罫線（128件）", CandKind::Folder, 128));
}

/// 絵文字は1件でもフォルダに入る。
#[test]
fn single_emoji_folder() {
    let mut r = Rig::new();
    r.cfg.group_cands = true;
    r.typ("iine");
    r.key(Key::Space);
    let c = r.view().cands.unwrap();
    assert_eq!((c.items[1].text.as_str(), c.items[1].kind), ("絵文字（1件）", CandKind::Folder));
}

/// zenzがオンでも、濁点を付けた字は打ったままの字で出る
#[test]
fn zenz_keeps_voiced_kana() {
    let Some(z) = open_zenz() else { return };
    let mut r = Rig::new();
    r.cfg.zenz = true;
    r.zenz = Some(z);
    for (typed, n, want) in [("ka", 2, "か\u{309a}"), ("a", 1, "あ\u{3099}"), ("ko", 2, "こ\u{309a}"), ("tu", 2, "つ\u{309a}")] {
        r.reset_state();
        r.typ(typed);
        for _ in 0..n {
            r.key_m(Key::Char('"'), SHIFT);
        }
        assert_eq!(r.view().text, want);
        r.typ("naa");
        assert!(r.view().text.starts_with(want), "{}", r.view().text);
        r.key(Key::Space);
        assert!(r.view().text.starts_with(want), "{}", r.view().text);
    }
}

/// 「表記/読み/品詞|…」を聞き取った語にする。品詞は k = 助詞・助動詞、省けば名詞。
/// その後ろに、聞き違いの候補「置き換わる表記>表記>読み>差」を / で続ける
fn heard(s: &str) -> Vec<Heard> {
    let id = |p: &str| (1..3000).find(|&i| (crate::pos::class(i) == b'1') == (p == "k") && crate::pos::class(i) != b'2' && crate::pos::class(i) != b'4').unwrap();
    s.split('|')
        .map(|w| {
            let v: Vec<&str> = w.split('/').collect();
            let p = id(v.get(2).copied().unwrap_or(""));
            let other = |s: &&str| {
                let f: Vec<&str> = s.split('>').collect();
                Misheard { was: f[0].into(), text: f[1].into(), reading: f[2].into(), cost: f[3].parse().unwrap() }
            };
            Heard { text: v[0].into(), reading: v.get(1).unwrap_or(&v[0]).to_string(), lid: p, rid: p, others: v.iter().skip(3).map(other).collect() }
        })
        .collect()
}

/// 聞き取った文は、聞き取った表記のまま未確定になる。文節ごとに選び直せて、Enterで確定する
#[test]
fn heard_text_is_editable() {
    let mut r = Rig::new();
    r.hear("明日/あした|は/は/k|雨/あめ|が/が/k|降り/ふり|ます/ます/k|。/。/k");
    assert_eq!(r.view().text, "明日は雨が降ります。");
    assert_eq!(r.view().reading, "あしたはあめがふります。");
    // スペースで最初の文節の候補が開き、先頭は聞き取った表記
    r.key(Key::Space);
    let v = r.view();
    assert_eq!(v.text, "明日は雨が降ります。");
    assert!(v.cands.is_some());
    r.key(Key::Enter);
    r.key(Key::Enter);
    assert_eq!(r.out, "明日は雨が降ります。");
}

fn rows(r: &Rig) -> Vec<String> {
    r.view().cands.unwrap().items.iter().map(|c| c.text.clone()).collect()
}

/// 声で入れた文は2段で選ぶ。1段目はどの語として聞き取ったか、2段目はその語の変換の候補。後ろの文はそのまま残る
#[test]
fn misheard_words_are_offered() {
    const LONG: &str = "結末/けつまつ//結末>月末>げつまつ>900/結末>血祭り>ちまつり>5000/結末に>月末は>げつまつわ>2000/結末>月松>げつまつ>3000|に/に/k|道具/どうぐ//道具>同僚>どうりょう>700|の/の/k|経験/けいけん//経験>点検>てんけん>300|を/を/k|し/し/k|ます/ます/k";
    let mut r = Rig::new();
    r.hear(LONG);
    r.key(Key::Space);
    // 1段目は聞き取りの候補だけ。近い順で、助詞の付いた文節の形になる。同じ読みは1つだけ
    assert_eq!(rows(&r), ["結末に", "月末に", "月末は", "血祭りに"]);
    let v = r.view().cands.unwrap();
    assert!(v.items.iter().all(|c| c.note.is_empty()) && v.foot.starts_with("『けつまつに』"), "{v:?}");
    // 先がある印は1段目だけに出す
    assert_eq!(v.kind, ListKind::Heard);
    r.key(Key::Space);
    assert_eq!(r.view().text, "月末に道具の経験をします");
    assert_eq!(r.view().cands.unwrap().title, "げつまつに");
    // Enterで2段目。その語の読みの変換になり、1番目は選んだ語
    r.key(Key::Enter);
    assert_eq!(r.view().cands.unwrap().kind, ListKind::Convert);
    assert_eq!((r.out.as_str(), r.view().text.as_str()), ("", "月末に道具の経験をします"));
    let two = rows(&r);
    assert!(two[0] == "月末に" && two.len() > 3 && !two.contains(&"結末に".to_string()) && !two.contains(&"月末は".to_string()), "{two:?}");
    assert_eq!(r.view().cands.unwrap().foot, "");
    // Escと←では、1段目に戻る
    for k in [Key::Escape, Key::Left] {
        r.key(k);
        assert_eq!((rows(&r).len(), r.view().cands.unwrap().sel), (4, 1));
        assert_eq!(r.view().text, "月末に道具の経験をします");
        r.key(Key::Enter);
        assert_eq!(rows(&r), two);
    }
    // 次の文節は、その文節の1段目から始まる
    r.key(Key::Right);
    assert_eq!(rows(&r), ["道具の", "同僚の"]);
    // 1段目のまま次の文節へも進める
    r.key(Key::Right);
    assert_eq!(rows(&r), ["経験をします", "点検をします"]);
    // 戻っても、選んだ形が残っている
    r.key(Key::Left);
    r.key(Key::Left);
    assert_eq!((r.view().text.as_str(), rows(&r)), ("月末に道具の経験をします", two));
    r.key(Key::Right);
    r.key(Key::Right);
    // 数字キーは、1段目でも2段目でも見えている行に決める
    r.key(Key::Char('2'));
    assert_eq!((r.out.as_str(), r.view().text.as_str()), ("", "月末に道具の点検をします"));
    assert_eq!(rows(&r)[0], "点検をします");
    r.key(Key::Enter);
    assert_eq!(r.out, "月末に道具の点検をします");
    assert_eq!(r.c.last_reading(), "げつまつにどうぐのてんけんをします");
    // 聞き違えた読みには学習しない
    assert!(r.hist.get("けつまつに").is_empty() && r.hist.get("けいけんをします").is_empty());
}

/// 語を選び直した後でも、先頭に戻るキーで元の聞き取りに戻る
#[test]
fn misheard_words_go_back_to_the_head() {
    let mut r = Rig::new();
    // 2つ目の語は、読みの字数が変わらない
    r.hear("結末/けつまつ//結末>月末>げつまつ>900|に/に/k|道具/どうぐ//道具>寓話>ぐうわ>700|の/の/k|経験/けいけん//経験>点検>てんけん>300|を/を/k|し/し/k|ます/ます/k");
    r.key(Key::Space);
    r.key(Key::Char('2'));
    r.key(Key::Right);
    r.key(Key::Char('2'));
    assert_eq!(r.view().text, "月末に寓話の経験をします");
    r.key_m(Key::Char('a'), Mods { shift: false, ctrl: true });
    assert_eq!(r.view().text, "結末に道具の経験をします");
    assert_eq!((rows(&r), r.view().cands.unwrap().sel), (vec!["結末に".to_string(), "月末に".into()], 0));
    r.key(Key::Enter);
    r.key(Key::Enter);
    assert_eq!((r.out.as_str(), r.c.last_reading()), ("結末に道具の経験をします", "けつまつにどうぐのけいけんをします"));
}

/// 短い文は、文全体で選ぶ
#[test]
fn misheard_words_in_short_text() {
    const SHORT: &str = "経験/けいけん//経験>点検>てんけん>300|中/ちゅう|です/です/k/です>でした>でした>600";
    let mut r = Rig::new();
    r.hear(SHORT);
    r.key(Key::Space);
    assert_eq!(rows(&r), ["経験中です", "点検中です", "経験中でした"]);
    // 1段目は端で回る (かなや英数の形は2段目に出る)
    r.key(Key::Up);
    assert_eq!(r.view().text, "経験中でした");
    r.key(Key::Down);
    r.key(Key::PageUp);
    assert_eq!((rows(&r).len(), r.view().text.as_str()), (3, "経験中です"));
    r.key(Key::Down);
    r.key(Key::Enter);
    r.key(Key::Enter);
    assert_eq!((r.out.as_str(), r.c.last_reading()), ("点検中です", "てんけんちゅうです"));

    // 1段目で続けて打つと、見えている形で確定する
    let mut r = Rig::new();
    r.hear(SHORT);
    r.key(Key::Space);
    r.key(Key::Space);
    r.typ("ne");
    assert_eq!((r.out.as_str(), r.c.last_reading()), ("点検中です", "てんけんちゅうです"));

    // 文字種のキーは、選んでいる語の読みを変える
    let mut r = Rig::new();
    r.hear(SHORT);
    r.key(Key::Space);
    r.key(Key::Space);
    r.key(Key::F(7));
    assert_eq!(r.view().text, "テンケンチュウデス");
    r.key(Key::Escape);
    assert_eq!(rows(&r).len(), 3);

    // 2段目で選んだ物は、その語の読みで学習する
    let mut r = Rig::new();
    r.hear("経験/けいけん//経験>点検>てんけん>300");
    r.key(Key::Space);
    r.key(Key::Char('2'));
    r.key(Key::Space);
    let picked = r.view().text;
    // 決めた語が1番目に残る (同じ読みの妖怪辞書の「天犬」を先に出さない)
    assert_eq!(r.view().cands.unwrap().items[0].text, "点検");
    r.key(Key::Enter);
    assert_eq!(r.out, picked);
    assert!(r.hist.get("てんけん").contains(&picked) && r.hist.get("けいけん").is_empty());
}

/// 迷いの無かった所や、読みを変えた所では、1段目を出さずに変換の候補を出す
#[test]
fn sure_words_skip_the_first_step() {
    let mut r = Rig::new();
    r.hear("経験/けいけん");
    r.key(Key::Space);
    assert!(rows(&r).len() > 2 && r.view().cands.unwrap().foot.is_empty());
    r.key(Key::Enter);
    assert_eq!(r.out, "経験");

    let mut r = Rig::new();
    r.hear("経験/けいけん//経験>点検>てんけん>300");
    r.key(Key::Escape);
    r.key(Key::Backspace);
    r.key(Key::Space);
    if let Some(v) = r.view().cands {
        assert!(v.foot.is_empty() && v.items.iter().all(|c| c.text != "点検"));
    }
}

const KEIKEN: &str = "経験/けいけん//経験>点検>てんけん>300|を/を/k|し/し/k|ます/ます/k";

/// 打ちかけの文に足した声も、声の文に打ち足した時も、読みに戻して2段で選び直せる
#[test]
fn heard_text_in_typed_text_is_converted_again() {
    // 打ちかけ + 声
    let mut r = Rig::new();
    r.typ("sorede");
    r.hear(KEIKEN);
    let v = r.view();
    assert_eq!((v.text.as_str(), v.reading.as_str()), ("それで経験をします", "それでけいけんをします"));
    r.key(Key::Space);
    assert_eq!(rows(&r), ["それで経験をします", "それで点検をします"]);
    r.key(Key::Char('2'));
    let two = rows(&r);
    assert!(two[0] == "それで点検をします" && two.len() > 3 && !two.contains(&"それで経験をします".to_string()), "{two:?}");
    r.key(Key::Enter);
    assert_eq!((r.out.as_str(), r.c.last_reading()), ("それで点検をします", "それでてんけんをします"));

    // 声 + 打ち足し。続けて打った字も一緒に変換する
    let mut r = Rig::new();
    r.hear(KEIKEN);
    r.typ("ne");
    r.key(Key::Space);
    assert_eq!(rows(&r), ["経験をしますね", "点検をしますね"]);
    r.key(Key::Enter);
    assert!(rows(&r).len() > 2 && rows(&r)[0] == "経験をしますね", "{:?}", rows(&r));

    // 声 + 声
    let mut r = Rig::new();
    r.hear(KEIKEN);
    r.hear("道具/どうぐ//道具>同僚>どうりょう>700|です/です/k");
    r.key(Key::Space);
    assert_eq!(rows(&r), ["経験をします", "点検をします"]);
    r.key(Key::Right);
    assert_eq!(rows(&r), ["道具です", "同僚です"]);
    r.key(Key::Char('2'));
    r.key(Key::Enter);
    assert_eq!((r.out.as_str(), r.c.last_reading()), ("経験をします同僚です", "けいけんをしますどうりょうです"));
}

/// 前に打ってあった字は、見えていた表記のまま読みを控える
#[test]
fn typed_text_before_the_voice_keeps_its_reading() {
    let mut r = Rig::new();
    r.typ("kyouhaiitenkidesukara");
    let typed = r.view().text;
    r.hear(KEIKEN);
    assert_eq!(r.view().text, format!("{typed}経験をします"));
    r.key(Key::Space);
    assert_eq!(r.view().text, format!("{typed}経験をします"));
    assert_eq!(r.view().reading, "きょうはいいてんきですからけいけんをします");
    // 文節は、助詞を付けた形に分かれる
    let mut parts = Vec::new();
    while r.view().cands.is_some() {
        parts.push(r.view().cands.unwrap().title);
        r.key(Key::Right);
    }
    assert_eq!((parts.first().map(String::as_str), parts.last().map(String::as_str)), (Some("きょうは"), Some("けいけんをします")), "{parts:?}");
    r.key(Key::Enter);
    assert_eq!((r.out.as_str(), r.c.last_reading()), (format!("{typed}経験をします").as_str(), "きょうはいいてんきですからけいけんをします"));
}

/// 文の途中に足した時は、カーソルの前までの候補を出す。後ろの字も残る
#[test]
fn heard_text_in_the_middle_is_converted_again() {
    let mut r = Rig::new();
    r.typ("anodesu");
    for _ in 0..2 {
        r.key_m(Key::Char('b'), CTRL);
    }
    r.hear(KEIKEN);
    let shown = r.view().text;
    assert!(shown.starts_with("あの") && shown.ends_with("経験をしますです"), "{shown}");
    r.key(Key::Space);
    assert_eq!(r.view().text, shown);
    let v = rows(&r);
    assert!(v.len() == 2 && v[0].ends_with("経験をします") && v[1].ends_with("点検をします"), "{v:?}");
    r.key(Key::Space);
    assert_eq!(r.view().text, shown.replace("経験", "点検"));
    // Escでは、見えていた形に戻る
    r.key(Key::Escape);
    assert_eq!(r.view().text, shown);
    r.key(Key::Enter);
    assert_eq!(r.out, shown);
}

/// 選ぶのをやめても、消しても、動いても、空白を入れても、聞き取った表記のまま残る
#[test]
fn heard_text_keeps_its_shape_while_editing() {
    const RARE: &str = "敬虔/けいけん//敬虔>点検>てんけん>300|名/な/|鴉/からす|が/が/k|鳴く/なく|日/ひ|の/の/k|弛み/たるみ";
    const TEXT: &str = "敬虔名鴉が鳴く日の弛み";
    for live in [true, false] {
        let start = |prefix: &str| {
            let mut r = Rig::new();
            r.cfg.live = live;
            r.typ(prefix);
            r.hear(RARE);
            r
        };
        for prefix in ["", "aa"] {
            let shown = format!("{}{TEXT}", if prefix.is_empty() { "" } else { "ああ" });
            let mut r = start(prefix);
            r.key(Key::Space);
            if r.view().cands.is_none() {
                r.key(Key::Space);
            }
            assert_eq!(r.view().text, shown);
            r.key(Key::Escape);
            assert_eq!(r.view().text, shown, "Esc {live}");
            r.typ("ne");
            assert_eq!(r.view().text, format!("{shown}ね"), "Escの後 {live}");

            let mut r = start(prefix);
            r.key_m(Key::Char('h'), CTRL);
            assert_eq!(format!("{}み", r.view().text), shown, "Ctrl+H {live}");
            r.key(Key::Backspace);
            r.key(Key::Space);
            assert!(r.view().text.starts_with(shown.strip_suffix("弛み").unwrap()), "{} {live}", r.view().text);

            let mut r = start(prefix);
            r.key_m(Key::Char('a'), CTRL);
            assert_eq!((r.view().text, r.view().caret), (shown.clone(), 0), "Ctrl+A {live}");

            let mut r = start(prefix);
            r.key_m(Key::Space, Mods { shift: true, ctrl: true });
            assert_eq!(r.view().text, format!("{shown}　"), "空白 {live}");
            r.typ("ne");
            r.key(Key::Enter);
            assert_eq!(r.out, format!("{shown}　ね"));

            // 待ってから長音を打つと、文の続きになる
            let mut r = start(prefix);
            r.c.reconv_rest(9000);
            r.typ("-");
            if prefix.is_empty() {
                assert_eq!(r.view().text, format!("{shown}ー"), "{live}");
            }
        }
    }
    // 候補を選んでいる時の空白は、選んだ文節のすぐ後ろに入る
    let mut r = Rig::new();
    r.hear("結末/けつまつ//結末>月末>げつまつ>900|に/に/k|道具/どうぐ|の/の/k|経験/けいけん|を/を/k|し/し/k|ます/ます/k");
    r.key(Key::Space);
    r.key(Key::Down);
    r.key_m(Key::Space, Mods { shift: true, ctrl: true });
    assert_eq!((r.view().text.as_str(), r.view().caret), ("月末に　道具の経験をします", 4));
    // 文節の削除でも、残りは聞き取った表記のまま
    let mut r = Rig::new();
    r.hear("結末/けつまつ//結末>月末>げつまつ>900|に/に/k|敬虔/けいけん//敬虔>点検>てんけん>300|な/な/k|鴉/からす|が/が/k|鳴く/なく");
    r.key(Key::Space);
    r.key_m(Key::Delete, SHIFT);
    assert_eq!(r.view().text, "敬虔な鴉が鳴く");
    assert_eq!(rows(&r)[1], "点検な鴉が鳴く");
    r.key_m(Key::Char('z'), CTRL);
    assert_eq!(r.view().text, "結末に敬虔な鴉が鳴く");
    r.key(Key::Space);
    assert_eq!(rows(&r)[..2], ["結末に", "月末に"]);
}

/// 声で入れた改行は、確定するまで印で見せる。変換し直しても消えない
#[test]
fn spoken_new_lines_are_kept() {
    let line = || Heard { text: "\n".into(), reading: "\n".into(), ..Default::default() };
    for (typed, spaces) in [("", 0), ("", 1), ("", 2), ("sorede", 1), ("sorede", 2), ("kyouhaiitenkidesukara", 1)] {
        let mut r = Rig::new();
        r.typ(typed);
        let before = r.view().text;
        let mut words = heard("晴れ/はれ//晴れ>腫れ>はれえ>300|です/です/k");
        words.push(line());
        words.extend(heard("雨/あめ//雨>飴>あめえ>300|です/です/k"));
        r.hear_words(&words);
        let shown = format!("{before}晴れです⏎雨です");
        assert_eq!(r.view().text, shown);
        for _ in 0..spaces {
            r.key(Key::Space);
        }
        assert_eq!(r.view().text.matches('⏎').count(), 1, "{}", r.view().text);
        while !r.c.is_empty() {
            r.key(Key::Enter);
        }
        assert_eq!(r.out.matches('\n').count(), 1, "{}", r.out);
        assert!((spaces > 1 || r.out.starts_with(&before)) && r.out.ends_with("です"), "{}", r.out);
    }
}

/// 語の途中を直した所だけが、読みの控えを失う
#[test]
fn edited_heard_words_are_typed_again() {
    let mut r = Rig::new();
    r.hear(KEIKEN);
    for _ in 0..5 {
        r.key(Key::Left);
    }
    assert_eq!(r.view().caret, 1);
    r.typ("i");
    assert_eq!((r.view().text.as_str(), r.view().reading.as_str()), ("経い験をします", "経い験をします"));
    r.key(Key::Backspace);
    assert_eq!((r.view().text.as_str(), r.view().reading.as_str()), ("経験をします", "けいけんをします"));
    r.key(Key::Enter);
    assert_eq!((r.out.as_str(), r.c.last_reading()), ("経験をします", "けいけんをします"));
}

/// 文節を選んでからやめ、待ってから打つと、選んだ文節ごと確定する
#[test]
fn chosen_clauses_are_kept_when_the_next_text_starts() {
    let mut r = Rig::new();
    r.typ("sorede");
    r.hear("結末/けつまつ|に/に/k|道具/どうぐ|の/の/k|経験/けいけん|を/を/k|し/し/k|ます/ます/k");
    r.key(Key::Space);
    r.key(Key::Right);
    r.key(Key::Escape);
    r.c.reconv_rest(9000);
    r.typ("a");
    assert_eq!((r.out.as_str(), r.view().text.as_str()), ("それで結末に道具の経験をします", "あ"));
    assert_eq!(r.c.last_reading(), "それでけつまつにどうぐのけいけんをします");
}

/// 打っている途中の文があれば、カーソルの所に入る
#[test]
fn heard_text_goes_to_the_caret() {
    let mut r = Rig::new();
    r.typ("kyouha");
    assert_eq!(r.view().text, "今日は");
    r.hear("晴れ/はれ|です/です/k");
    assert_eq!(r.view().text, "今日は晴れです");
    r.key(Key::Enter);
    assert_eq!(r.out, "今日は晴れです");

    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("aiu");
    r.key_m(Key::Char('b'), Mods { shift: false, ctrl: true });
    r.hear("山/やま");
    assert_eq!(r.view().text, "あい山う");
    assert_eq!(r.view().caret, 3);
    // 続けて打った字も、その後ろに入る
    r.typ("ka");
    assert_eq!(r.view().text, "あい山かう");
}

// ---------------------------------------------------------------- 本家2.874の追従

const CTRL: Mods = Mods { shift: false, ctrl: true };
const QUOTE: Key = Key::Char('"');

impl Rig {
    /// 確定の取り消しで戻した時の、入力の芯の側 (文書から消すのはTSF側)。
    fn restore(&mut self, words: &[(&str, &str)]) {
        let words: Vec<(String, String)> = words.iter().map(|(s, r)| (s.to_string(), r.to_string())).collect();
        let mut e = engine().lock().unwrap();
        let left = self.out.clone();
        let mut s = Services { engine: Some(&mut e), data: data(), hist: &mut self.hist, table: &self.table, cfg: &self.cfg, user: &self.user, left: &left, right: "", typed: None, zenz: None, zenz_defer: false };
        self.c.restore(&words, &mut s);
    }
    /// 一覧で want を選ぶ。
    fn choose(&mut self, want: &str) {
        for _ in 0..80 {
            self.key(Key::Space);
            if self.view().text == want {
                return;
            }
        }
        panic!("『{want}』が候補に無い");
    }
}

/// 選んだ候補の終わりが々・かななら、その字に濁点が付く。違えば読みに付く。
#[test]
fn voicing_on_the_chosen_surface() {
    for (typed, chosen, all, want) in [
        ("hitobito", "人々", false, ["人々\u{3099}", "人々\u{309a}", "人々"]),
        ("hitobito", "人びと", true, ["人びど", "人びと\u{309a}", "人びと"]),
        ("hitobitoga", "人々が", true, ["人々か\u{309a}", "人々か", "人々が"]),
        ("samazama", "様々", true, ["様々\u{3099}", "様々\u{309a}", "様々"]),
        ("onaji", "々", true, ["々\u{3099}", "々\u{309a}", "々"]),
    ] {
        let mut r = Rig::new();
        r.cfg.voicing_all = all;
        r.typ(typed);
        r.choose(chosen);
        for w in want {
            r.key_m(QUOTE, SHIFT);
            assert_eq!(r.view().text, w, "{typed}");
        }
        r.key_m(QUOTE, SHIFT);
        let now = r.view().text;
        let mut q = Rig { c: std::mem::take(&mut r.c), ..Rig::new() };
        q.key(Key::Enter);
        assert_eq!(q.out, now, "{typed}");
    }
    // 漢字で終わる候補では、読みに付く
    let mut r = Rig::new();
    r.cfg.voicing_all = true;
    r.typ("dou");
    r.choose("動");
    r.key_m(QUOTE, SHIFT);
    assert_eq!(r.view().text, "どゔ");
    // 付けた字は、⌫で一緒に消える。スペースでは、付けた形から選び直せる
    let mut r = Rig::new();
    r.typ("hitobito");
    r.choose("人々");
    r.key_m(QUOTE, SHIFT);
    r.key(Key::Space);
    assert_eq!(r.view().text, "人々\u{3099}");
    r.key(Key::Escape);
    r.key(Key::Backspace);
    assert_eq!(r.view().reading, "人");
}

/// 打っている途中に付けた時は、次のキーまで読みのまま見せる。
#[test]
fn voicing_shows_the_reading_until_the_next_key() {
    let mut r = Rig::new();
    r.cfg.voicing_all = true;
    r.typ("hitobito");
    assert_eq!(r.view().text, "人々");
    r.key_m(QUOTE, SHIFT);
    assert_eq!(r.view().text, "ひとびど");
    r.key_m(QUOTE, SHIFT);
    r.key_m(QUOTE, SHIFT);
    assert_eq!(r.view().text, "ひとびと");
    r.typ("ga");
    assert_eq!(r.view().text, "人々が");
    let mut r = Rig::new();
    r.typ("hitobito");
    r.key_m(QUOTE, SHIFT);
    let shown = r.view().text;
    r.key(Key::Enter);
    assert_eq!(r.out, shown);
}

/// 「きのう」などの日付は2番目から並ぶ。候補をまとめる設定では、2番目が「日付」のフォルダになる。
#[test]
fn dates_come_after_the_first_candidate() {
    for (typed, reading) in [("kinou", "きのう"), ("asita", "あした"), ("kyou", "きょう"), ("raigetu", "らいげつ"), ("kotosi", "ことし"), ("getuyoubi", "げつようび")] {
        let want = crate::dates::relative_candidates(reading);
        assert!(!want.is_empty());
        let mut r = Rig::new();
        r.typ(typed);
        r.key(Key::Space);
        let c = r.view().cands.unwrap();
        assert_ne!(c.items[0].note, "日付", "{typed}");
        assert_eq!(c.sel, 0);
        let got: Vec<&str> = c.items[1..=want.len()].iter().map(|c| c.text.as_str()).collect();
        assert_eq!(got, want, "{typed}");
        // 1番目から↑で出るのは、文字種の形
        r.key(Key::Up);
        assert_eq!(r.view().text, reading);

        let mut r = Rig::new();
        r.cfg.group_cands = true;
        r.typ(typed);
        r.key(Key::Space);
        let c = r.view().cands.unwrap();
        let at = c.items.iter().position(|c| c.kind == CandKind::Folder).unwrap();
        assert_eq!((at, c.items[at].text.as_str()), (1, format!("日付（{}件）", want.len()).as_str()), "{typed}");
        assert!(c.items[at].children.iter().all(|c| c.note == "日付"));
        // スペースではフォルダに入らず、↓で開く
        r.key(Key::Down);
        r.key(Key::Down);
        assert_eq!(r.view().text, want[0], "{typed}");
    }
    let mut r = Rig::new();
    r.cfg.show_dates = false;
    r.typ("kinou");
    r.key(Key::Space);
    assert!(r.view().cands.unwrap().items.iter().all(|c| c.note != "日付"));
}

/// 文節の削除: 選んでいる所から1文節ずつ消える。Ctrl+Zで1つずつ戻る。
#[test]
fn cut_clauses_while_selecting() {
    for key in [Key::Backspace, Key::Delete] {
        let mut r = Rig::new();
        r.typ("kyouhaiitennkidesune");
        r.key(Key::Space);
        let first = r.view().spans[0].len;
        let text = r.view().text;
        r.key_m(key, SHIFT);
        assert_eq!(r.view().text, text.chars().skip(first).collect::<String>());
        assert!(r.c.is_converting());
        let rest = r.view().reading;
        r.key_m(key, SHIFT);
        while !r.c.is_empty() {
            r.key_m(key, SHIFT);
        }
        assert_eq!(r.out, "");
        // 全部消した後でも戻せる
        assert!(r.c.can_uncut());
        let mut last = String::new();
        while r.c.can_uncut() {
            assert!(r.key_m(Key::Char('z'), CTRL));
            assert!(!r.c.is_converting());
            last = r.view().reading;
            if last.chars().count() < 9 {
                assert!(rest.ends_with(&last), "{rest} {last}");
            }
        }
        assert_eq!(last, "きょうはいいてんきですね");
        assert_eq!(r.view().text, "今日はいい天気ですね");
        r.key_m(Key::Char('z'), CTRL);
        assert_eq!(r.view().text, "今日はいい天気ですね");
    }
}

/// 打っている途中では、カーソルの後ろの1文節が消える。カーソルが終わりにあれば何も消えない。
#[test]
fn cut_clauses_while_typing() {
    let mut r = Rig::new();
    r.typ("kyouhaiitennkidesune");
    r.key_m(Key::Backspace, SHIFT);
    assert_eq!(r.view().text, "今日はいい天気ですね");
    r.key_m(Key::Char('a'), CTRL);
    r.key_m(Key::Delete, SHIFT);
    let v = r.view();
    assert!(v.text.ends_with("天気ですね") && v.text.chars().count() < 10, "{}", v.text);
    assert_eq!(v.caret, 0);
    r.key_m(Key::Char('z'), CTRL);
    assert_eq!((r.view().reading.as_str(), r.view().caret), ("きょうはいいてんきですね", 0));
    // 消した後に打つと、もう戻せない
    r.key_m(Key::Delete, SHIFT);
    r.typ("a");
    let text = r.view().text;
    assert!(!r.c.can_uncut());
    r.key_m(Key::Char('z'), CTRL);
    assert_eq!(r.view().text, text);
    r.key(Key::Backspace);
    r.key_m(Key::Char('z'), CTRL);
    assert_ne!(r.view().reading, "きょうはいいてんきですね");
    // ライブ変換がオフでも、変換した形を見せている間とかなのままの間は消えない
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("kyouhaiitennkidesune");
    r.key_m(Key::Backspace, SHIFT);
    assert_eq!(r.view().text, "きょうはいいてんきですね");
    r.key(Key::Space);
    r.key_m(Key::Backspace, SHIFT);
    assert_eq!(r.view().text, "今日はいい天気ですね");
}

/// 選び終えた文節は残る。
#[test]
fn cut_keeps_the_clauses_already_chosen() {
    let mut r = Rig::new();
    r.typ("watasihagakkouniikimasu");
    r.key(Key::Space);
    r.key(Key::Right);
    let chosen = r.view().spans[0].len;
    let done: String = r.view().text.chars().take(chosen).collect();
    while r.c.is_converting() {
        r.key_m(Key::Delete, SHIFT);
    }
    assert_eq!(r.view().text, done);
    r.key_m(Key::Delete, SHIFT);
    assert_eq!(r.view().text, done);
    r.key(Key::Enter);
    assert_eq!(r.out, done);
}

/// 確定の取り消し: 戻した形のまま見せ、Enterで確定、Escでも消えない。スペースと←で選び直せる。
#[test]
fn undone_commit() {
    let start = || {
        let mut r = Rig::new();
        // 既定の1秒だと、重いPCでは「すぐに打った」つもりの字が間に合わない
        r.cfg.reconvert_wait_ms = 60_000;
        r.restore(&[("経", "きょう")]);
        assert_eq!((r.view().text.as_str(), r.view().caret, r.view().reading.as_str()), ("経", 1, "きょう"));
        assert!(r.c.is_undone());
        r
    };
    for k in [Key::Enter, Key::Escape] {
        let mut r = start();
        r.key(k);
        assert!(r.c.is_empty());
        assert_eq!(r.out, "経");
        assert_eq!(r.c.last_reading(), "きょう");
    }
    for k in [Key::Space, Key::Left] {
        let mut r = start();
        r.key(k);
        let c = r.view().cands.unwrap();
        assert_eq!((c.sel, c.items[0].text.as_str(), c.items[1].note.as_str()), (0, "経", "日付"));
        assert!(c.items.iter().all(|c| c.kind != CandKind::Rewrite));
        assert!(!r.c.is_undone());
        // 選んでいる間のCtrl+Backspaceでは変わらない。Escで戻した形に戻る
        r.key_m(Key::Backspace, CTRL);
        assert_eq!(r.view().text, "経");
        r.key(Key::Escape);
        assert!(r.c.is_undone());
        assert_eq!(r.view().text, "経");
        r.key(Key::Enter);
        assert_eq!(r.out, "経");
    }
    // 選び終えた後は、いつもの入力と同じ (次の字で全部を確定する)
    let mut r = start();
    r.key(Key::Space);
    r.key(Key::Right);
    assert!(!r.c.is_undone());
    r.c.reconv_rest(61_000);
    r.typ("ha");
    r.key(Key::Enter);
    assert!(r.out.starts_with('経'), "{}", r.out);
    // ⌫は、読みの終わりの1字を消して変換し直す
    let mut r = start();
    r.key(Key::Backspace);
    assert_eq!(r.view().reading, "きょ");
    assert!(!r.c.is_undone());
    // 直した後のCtrl+Backspaceで、文が消えない
    r.key_m(Key::Backspace, CTRL);
    assert_eq!(r.view().reading, "きょ");
    // Delete・文節の削除・もう一度の取り消しでは変わらない
    let mut r = start();
    for (k, m) in [(Key::Delete, Mods::default()), (Key::Delete, SHIFT), (Key::Backspace, SHIFT), (Key::Backspace, CTRL), (Key::Char('z'), CTRL)] {
        r.key_m(k, m);
        assert_eq!(r.view().text, "経");
        assert!(r.c.is_undone());
    }
    // すぐに打った字は後ろに付き、手を止めてから打つと、確定して次の文になる
    r.typ("ha");
    assert_eq!((r.view().text.as_str(), r.out.as_str()), ("経は", ""));
    let mut r = start();
    r.c.reconv_rest(61_000);
    r.typ("ha");
    assert_eq!((r.view().reading.as_str(), r.out.as_str()), ("は", "経"));
}

/// 長い文も、戻した形の全部が1番目に来る。読みの分からない所は、辞書から推定する。
#[test]
fn undone_sentence_and_guessed_readings() {
    let mut r = Rig::new();
    r.user = vec![UserWord { reading: "ちゅいな".into(), surface: "鎮菜".into(), kind: String::new(), pack: String::new() }];
    r.restore(&[("これは元からある文です", ""), ("今日", "きょう")]);
    assert!(r.view().reading.starts_with("これはもとからある") && r.view().reading.ends_with("ですきょう"));
    r.key(Key::Space);
    assert_eq!(r.view().cands.unwrap().items[0].text, "これは元からある文です今日");
    r.key(Key::Enter);
    assert_eq!(r.out, "これは元からある文です今日");
    for (text, want) in [
        ("今日の天気は", "きょうのてんきは"),
        ("明日は雨です。", "あしたはあめです。"),
        ("abc ", "abc "),
        ("学校へ行きました", "がっこうへいきました"),
        ("東京都に住んでいる", "とうきょうとにすんでいる"),
        ("鎮菜は食べる", "ちゅいなはたべる"),
        ("コンピュータの使い方", "こんぴゅーたのつかいかた"),
        ("𠮟る", "しかる"),
        ("変換エンジンを換装した", "へんかんえんじんをかんそうした"),
        ("一人で映画を見に行った", "ひとりでえいがをみにいった"),
        ("明日の朝は早い", "あしたのあさははやい"),
        ("人々が集まる", "ひとびとがあつまる"),
        ("お金が足りない", "おかねがたりない"),
        ("音声入力を試す", "おんせいにゅうりょくをためす"),
        ("設定を開いて閉じる", "せっていをひらいてとじる"),
    ] {
        let mut r = Rig { user: r.user.clone(), ..Rig::new() };
        r.restore(&[(text, "")]);
        assert_eq!((r.view().text.as_str(), r.view().reading.as_str()), (text, want));
    }
}

/// 打っている途中のCtrl+Backspaceは、今までどおり読みを全部消す。候補を選んでいる間は、学習を忘れる。
#[test]
fn ctrl_backspace_stays_the_same_while_typing() {
    let mut r = Rig::new();
    r.typ("kyou");
    r.key_m(Key::Backspace, CTRL);
    assert!(r.c.is_empty());
    let mut r = Rig::new();
    r.typ("kyou");
    r.key(Key::Space);
    r.key_m(Key::Backspace, CTRL);
    assert_eq!(r.view().cands.unwrap().foot, "学習語ではありません");
}
