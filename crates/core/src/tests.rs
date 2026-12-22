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
    zenz: Option<tzk_zenz::Zenz>,
}

impl Rig {
    fn new() -> Rig {
        let mut cfg = Config::default();
        // 昔の試験の期待値を変えないよう、Rig では既定で zenz を切る
        cfg.zenz = false;
        Rig { c: Composer::new(), hist: History::memory(), table: Table::standard(), cfg, user: Vec::new(), out: String::new(), zenz: None }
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
            typed: None,
            zenz: self.zenz.as_mut(),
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
    fn insert(&mut self, text: &str) {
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
        };
        self.c.insert_text(text, &mut s);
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
fn punct_ellipsis_setting() {
    // 既定では「…」で区切らない
    let mut r = Rig::new();
    r.cfg.punct_commit = true;
    r.typ("soukaz.");
    assert!(!r.c.is_empty(), "「…」で確定してしまった");
    // オンなら「…」で区切って確定する
    let mut r = Rig::new();
    r.cfg.punct_commit = true;
    r.cfg.punct_commit_leaders = true;
    r.typ("soukaz.");
    assert!(r.out.contains('…'), "{}", r.out);
    assert!(r.c.is_empty(), "「…」で確定していない");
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
fn inserted_text_is_unconfirmed_and_commits() {
    let mut r = Rig::new();
    r.insert("今日はいい天気");
    assert_eq!(r.view().text, "今日はいい天気");
    assert!(!r.c.is_empty());
    r.key(Key::Enter);
    assert_eq!(r.out, "今日はいい天気");
    assert!(r.c.is_empty());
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

#[test]
fn fork_merges_clause_boundary_and_shift_restores() {
    // きょうは|いい|いえ の「いい|いえ」をまとめた別経路 (fork) が「良い家」を出す
    let mut r = Rig::new();
    r.typ("きょうはいいいえ");
    r.key(Key::Space);
    assert_eq!(r.view().spans.len(), 3);
    r.key(Key::Right);
    r.key(Key::Space);
    let v = r.view();
    assert_eq!(v.spans.len(), 2);
    assert_eq!(v.text, "今日は良い家");
    // Shift+→ でまとめる前の文節に戻す
    r.key_m(Key::Right, Mods { shift: true, ..Default::default() });
    let v = r.view();
    assert_eq!(v.spans.len(), 3);
    assert_eq!(v.text, "今日はいい家");
}

impl Rig {
    fn extra(&mut self, english: bool) -> bool {
        let mut e = engine().lock().unwrap();
        let left = self.out.clone();
        let mut s = Services { engine: Some(&mut e), data: data(), hist: &mut self.hist, table: &self.table, cfg: &self.cfg, user: &self.user, left: &left, right: "", typed: None, zenz: self.zenz.as_mut() };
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
    assert!(items.iter().any(|c| c.text == "最高" && c.note == "もしかして"), "{items:?}");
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
    r.typ("neko");
    r.key(Key::Space);
    assert_eq!(r.view().text, "猫");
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
    let folder_i = cv.items.iter().position(|c| c.kind == CandKind::Folder).expect("フォルダ項目が無い");
    let folder = &cv.items[folder_i];
    assert!(folder.text.starts_with("絵文字・顔文字（"), "{}", folder.text);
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
        let mut s = Services { engine: Some(&mut e), data: data(), hist: &mut r.hist, table: &r.table, cfg: &r.cfg, user: &r.user, left: &left, right: "", typed: None, zenz: r.zenz.as_mut() };
        r.c.reconvert("きょうはいいてんきです", &mut s);
    }
    assert_eq!(r.view().text, "今日はいい天気です");
    r
}

/// 本家2.797の再変換: 候補を選んだ後の普通のキーは全文を確定して次の文へ
#[test]
fn reconvert_char_commits_whole() {
    let mut r = reconv_rig(1000);
    r.typ("a");
    assert_eq!(r.out, "今日はいい天気です");
    assert_eq!(r.view().text, "あ");
}

/// 矢印で動いた後は、表記のまま文中に挿入できる
#[test]
fn reconvert_move_then_insert() {
    let mut r = reconv_rig(1000);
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

#[test]
fn typo_does_not_override_dictionary_word() {
    // ついな は辞書の語。打ち間違いの直しで ちなちゃん にしない。
    let keeps = |s: &str| s.contains("つい") || s.contains("追儺") || s.contains("ツイナ");
    for mode in [1u8, 2] {
        let mut r = Rig::new();
        r.cfg.typo_fix = mode;
        r.typ("tuinatyann");
        let live = r.view().text.clone();
        assert!(!live.contains("ちな"), "mode {mode}: {live}");
        assert!(keeps(&live), "mode {mode}: {live}");
        r.key(Key::Space);
        let one = r.view().text.clone();
        assert!(!one.contains("ちな"), "mode {mode}: {one}");
        assert!(keeps(&one), "mode {mode}: {one}");
        r.key(Key::Space);
        let v = r.view();
        if let Some(c) = &v.cands {
            assert!(!c.items.iter().any(|i| i.text.starts_with("ちな")), "mode {mode}: {:?}", c.items);
            if mode == 1 {
                assert_eq!(c.items.first().map(|i| i.text.as_str()), Some("ついなちゃん"), "mode {mode}: {:?}", c.items);
            }
        }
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
    // 計算: 答えを 1 位に
    r.typ("12tasu32");
    r.key(Key::Space);
    assert_eq!(r.view().text, "44");
    r.key(Key::Enter);
    assert_eq!(r.out, "44");
    r.out.clear();
    // 郵便番号: 住所を 1 位に
    r.typ("1000001");
    r.key(Key::Space);
    assert_eq!(r.view().text, "東京都千代田区千代田");
    r.key(Key::Enter);
    assert_eq!(r.out, "東京都千代田区千代田");
    r.out.clear();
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
