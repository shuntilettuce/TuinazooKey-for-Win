//! 本物のエンジンとデータで、キーを打った時の動きを確かめる。

use crate::compose::*;
use crate::data::Data;
use crate::romaji::Table;
use crate::store::{History, UserWord};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use tzk_kkc::Engine;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn engine() -> &'static Mutex<Engine> {
    static E: OnceLock<Mutex<Engine>> = OnceLock::new();
    E.get_or_init(|| {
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
}

impl Rig {
    fn new() -> Rig {
        Rig { c: Composer::new(), hist: History::memory(), table: Table::standard(), cfg: Config::default(), user: Vec::new(), out: String::new() }
    }
    fn key_m(&mut self, k: Key, m: Mods) -> bool {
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
        };
        let r = self.c.key(k, m, &mut s);
        if let Some(t) = self.c.take_commit() {
            self.out.push_str(&t);
        }
        r
    }
    fn key(&mut self, k: Key) -> bool {
        self.key_m(k, Mods::default())
    }
    fn typ(&mut self, s: &str) {
        for ch in s.chars() {
            self.key(Key::Char(ch));
        }
    }
    fn view(&self) -> View {
        self.c.view(&self.cfg)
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
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("watashinonamaehanakanodesu");
    r.key(Key::Space);
    let v = r.view();
    assert!(v.text.ends_with("名前は中野です"), "{}", v.text);
    assert!(v.spans.len() >= 3, "{:?}", v.spans);
    assert_eq!(v.spans[0].kind, SpanKind::Focus);
    assert!(v.cands.is_none());
    r.key(Key::Right);
    let v = r.view();
    assert_eq!(v.spans[1].kind, SpanKind::Focus);
    // 2回目のSpaceで候補の一覧を出す
    r.key(Key::Space);
    let v = r.view();
    assert!(v.cands.is_some());
    assert_eq!(v.cands.as_ref().unwrap().sel, 1);
    r.key(Key::Enter);
    assert!(!r.out.is_empty());
}

#[test]
fn resize_clause_reconverts() {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("kokodehakimonowonugu");
    r.key(Key::Space);
    let before = r.view();
    let first_len = before.spans[0].len;
    r.key_m(Key::Right, Mods { shift: true, ctrl: false });
    let after = r.view();
    assert_ne!(after.spans[0].len, first_len, "{:?} / {:?}", before, after);
    assert_eq!(after.reading, before.reading);
}

#[test]
fn escape_returns_to_reading() {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("kanji");
    r.key(Key::Space);
    assert_ne!(r.view().text, "かんじ");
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
    r.key(Key::Char('3'));
    assert_eq!(r.out, third);
}

#[test]
fn learning_moves_choice_first() {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("hashi");
    r.key(Key::Space);
    let top = r.view().text;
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
    r.key(Key::F(10));
    assert_eq!(r.view().text, "tokyo");
    r.key(Key::F(10));
    assert_eq!(r.view().text, "TOKYO");
    r.key(Key::F(10));
    assert_eq!(r.view().text, "Tokyo");
    r.key(Key::F(8));
    assert_eq!(r.view().text, "ﾄｷｮ");
}

#[test]
fn tuinazookey_candidates() {
    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("tuina");
    r.key(Key::Space);
    r.key(Key::Space);
    let items = r.view().cands.unwrap().items;
    let t: Vec<&str> = items.iter().map(|c| c.text.as_str()).collect();
    assert!(t.iter().take(4).any(|s| *s == "追儺"), "{t:?}");

    let mut r = Rig::new();
    r.cfg.live = false;
    r.typ("12tasu32");
    r.key(Key::Space);
    r.key(Key::Space);
    let items = r.view().cands.unwrap().items;
    assert_eq!(items[0].text, "44", "{items:?}");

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

#[test]
fn prediction_with_tab() {
    let mut r = Rig::new();
    r.typ("konnichi");
    r.key(Key::Tab);
    let v = r.view();
    let items = v.cands.unwrap().items;
    assert!(items.iter().any(|c| c.text == "こんにちは"), "{items:?}");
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
    r.key(Key::Left);
    r.key(Key::Left);
    r.typ("i");
    assert_eq!(r.view().text, "あいかさ");
    assert_eq!(r.view().caret, 2);
    r.key(Key::Delete);
    assert_eq!(r.view().text, "あいさ");
}

#[test]
fn punct_commit_splits_sentences() {
    let mut r = Rig::new();
    r.cfg.punct_commit = true;
    r.typ("kyouhaiitenkidesu.");
    // 。で確定し、続きは新しい入力になる
    assert_eq!(r.out, "今日はいい天気です。");
    assert!(r.c.is_empty());
    r.typ("ashita");
    assert!(!r.c.is_empty());
}

#[test]
fn punct_commit_leaders() {
    // 「…」でも区切る (既定)
    let mut r = Rig::new();
    r.cfg.punct_commit = true;
    r.typ("soukaz.");
    assert!(r.out.contains('…'), "{}", r.out);
    assert!(r.c.is_empty(), "「…」で確定していない");
    // 切ったら確定しない
    let mut r = Rig::new();
    r.cfg.punct_commit = true;
    r.cfg.punct_commit_leaders = false;
    r.typ("soukaz.");
    assert!(!r.c.is_empty(), "「…」で確定してしまった");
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
    // 「もしかして」はこちらのコードで作る (エンジンの誤字訂正は切ってある)。
    // ユーザ辞書の語から、読みが1字違いの物を候補にする。
    let word = UserWord { reading: "ねこ".into(), surface: "猫".into(), kind: "名詞".into() };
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
fn shift_letter_continues_alphabet() {
    // Shift+英字の後は、英字が続く間そのまま半角で入る (ATOK風)
    let mut r = Rig::new();
    r.key_m(Key::Char('A'), Mods { shift: true, ctrl: false });
    r.typ("bc");
    assert_eq!(r.view().text, "Abc");
    // 切ると、次の英字はかな入力に戻る (Mac版と同じ)
    let mut r = Rig::new();
    r.cfg.alpha_run = false;
    r.key_m(Key::Char('A'), Mods { shift: true, ctrl: false });
    r.typ("a");
    assert_eq!(r.view().text, "Aあ");
}

#[test]
fn punctuation_ends_alphabet_run() {
    let mut r = Rig::new();
    r.key_m(Key::Char('A'), Mods { shift: true, ctrl: false });
    r.typ(".");
    r.typ("a");
    // 「。」の後はかなに戻る
    assert!(r.view().text.ends_with('あ'), "{}", r.view().text);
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
