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
            typed: None,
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
        let mut s = Services { engine: Some(&mut e), data: data(), hist: &mut self.hist, table: &self.table, cfg: &self.cfg, user: &self.user, left: &left, right: "", typed: None };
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
