//! プロセスの中で共有するもの: エンジン・同梱データ・学習・設定・ローマ字の表。
//!
//! エンジンは初めて使う時に裏のスレッドで開く。開き終わるまでは、かなのまま入力できる。

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use tzk_core::data::Data;
use tzk_core::romaji::Table;
use tzk_core::store::{self, History, UserWord};
use tzk_core::{Config, Engine, Zenz};

pub fn dll_dir() -> PathBuf {
    let d = PathBuf::from(crate::dll_path()).parent().map(|p| p.to_path_buf()).unwrap_or_default();
    own_version_dir(&d, env!("CARGO_PKG_VERSION")).unwrap_or(d)
}

/// `app\<前の版>` から読み込まれた時の、自分の版のフォルダ (`app\<自分の版>`)。
/// Windowsの登録が指すフォルダは名前が最初に入れた版のままで、DLLだけが新しいことがある。隣の本体は前の版なので使わない。
fn own_version_dir(dll_dir: &std::path::Path, version: &str) -> Option<PathBuf> {
    let x86 = dll_dir.file_name()?.eq_ignore_ascii_case("x86");
    let root = if x86 { dll_dir.parent()? } else { dll_dir };
    let app = root.parent()?;
    if root.file_name()? == version || !app.file_name()?.eq_ignore_ascii_case("app") {
        return None;
    }
    let own = app.join(version);
    own.join("tuinazookey-host.exe").exists().then_some(own)
}

/// 同梱物の置き場所。DLLの隣の `assets`・`data` を探し、無ければ上の階層を探す (開発中のビルド)。
pub fn bundle_dir(name: &str) -> PathBuf {
    let mut d = dll_dir();
    for _ in 0..6 {
        let p = d.join(name);
        if p.is_dir() {
            return p;
        }
        if !d.pop() {
            break;
        }
    }
    dll_dir().join(name)
}

/// ユーザーの設定と学習の置き場所 (%LOCALAPPDATA%\TuinazooKey\user)。
/// 旧 %APPDATA%\TuinazookeyWin からは初回に写す (tzk_install が行う)。
pub fn user_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("TZK_USER_DIR") {
        return PathBuf::from(d);
    }
    tzk_install::user_dir()
}

pub fn cache_dir() -> PathBuf {
    if std::env::var_os("TZK_USER_DIR").is_some() {
        // 試験はユーザーフォルダの中に置く (実物のキャッシュを汚さない)
        return PathBuf::from(std::env::var_os("TZK_USER_DIR").unwrap()).join("cache");
    }
    tzk_install::cache_dir()
}

pub fn log(msg: &str) {
    // TZK_DEBUGが設定されている時だけ書く (普段はどのアプリにもファイルを作らない)
    static ON: OnceLock<bool> = OnceLock::new();
    // %TEMP%\tuinazookey.debugがあっても書く (実機のアプリで調べる時)
    if !*ON.get_or_init(|| std::env::var_os("TZK_DEBUG").is_some() || std::env::temp_dir().join("tuinazookey.debug").exists()) {
        return;
    }
    use std::io::Write;
    let p = std::env::temp_dir().join("tuinazookey.log");
    // 10MBを超えたら作り直す (調べる印のファイルを置いたままでも溜まり続けないように)
    static CHECKED: OnceLock<()> = OnceLock::new();
    CHECKED.get_or_init(|| {
        if std::fs::metadata(&p).map(|m| m.len() > 10 << 20).unwrap_or(false) {
            let _ = std::fs::remove_file(&p);
        }
    });
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "[{}] {}", std::process::id(), msg);
    }
}

// ------------------------------------------------------------------ エンジン

enum Slot {
    Idle,
    Loading,
    Ready(Engine),
    Failed,
}

static ENGINE: Mutex<Slot> = Mutex::new(Slot::Idle);

/// 選べるモデル: (設定の値, 表示, ファイル)。どれもshuntelligence Open v2。
pub const MODELS: [(&str, &str, &str); 2] = [
    ("standard", "標準 (S9)", "shuntelligence-open-S9.bin"),
    // 軽いモデルは打ち間違いの直しを学んだXS6 (PureXS2は直しが無い)。前の設定の値 purexs もXS6にする
    ("light", "軽い (XS6)", "shuntelligence-open-XS6.bin"),
];

/// 設定の「変換モデル」の値。前の設定の値 purexs はXS6にする。無ければzenz
fn model_setting() -> String {
    match crate::settings::get("model").filter(|v| !v.is_empty()) {
        Some(v) if v == "purexs" => "light".into(),
        Some(v) => v,
        None => "zenz".into(),
    }
}

/// 変換モデルにzenzを選んでいるか。zenzはshuntelligence (S9) が出した候補から選び直す
pub fn zenz_selected() -> bool {
    model_setting() == "zenz"
}

pub fn model_name() -> String {
    let cur = model_setting();
    MODELS.iter().find(|m| m.0 == cur).unwrap_or(&MODELS[0]).2.into()
}

/// 裏のスレッドでエンジンを開く (まだなら)。
pub fn warm_up() {
    {
        let mut g = ENGINE.lock().unwrap();
        if !matches!(*g, Slot::Idle) {
            return;
        }
        *g = Slot::Loading;
    }
    std::thread::spawn(|| {
        let assets = bundle_dir("assets");
        let t = std::time::Instant::now();
        let lex = assets.join("kkc_lex_clean.bin");
        // 索引は辞書の大きさごとに分ける (版をまたいで古い索引を使わない)
        let size = std::fs::metadata(&lex).map(|m| m.len()).unwrap_or(0);
        let idx = cache_dir().join(format!("lex-{size:x}.idx"));
        let r = Engine::open(&lex, &assets.join(model_name()), Some(&idx));
        let mut g = ENGINE.lock().unwrap();
        match r {
            Ok(mut e) => {
                // 辞書を読む前の印を控える。読んでいる間に辞書が変わったら、次の頼みで取り込む。
                let stamps = file_stamps();
                if let Ok(v) = std::fs::read_to_string(assets.join("kkc_variants_clean.tsv")) {
                    e.set_variants(&v);
                }
                add_words(&mut e);
                mark_stamps(stamps);
                log(&format!("engine ready in {:?} model={}", t.elapsed(), model_name()));
                *g = Slot::Ready(e);
            }
            Err(err) => {
                log(&format!("engine failed: {err}"));
                *g = Slot::Failed;
            }
        }
    });
    // 同梱データも裏で読む
    std::thread::spawn(|| {
        let d = data();
        // 意味パネルで引くもの (初めて引く時に止まらないように)
        if crate::settings::bool_of("show_meaning", true) {
            let _ = d.english("");
            let _ = d.synonyms("");
            let _ = crate::recognize::stroke_count('一');
        }
    });
}

/// 配っている辞書に無いが、よく打つ語 (TuinazooKeyが足す)。読み・表記
const ADDED_WORDS: &[(&str, &str)] = &[("おーぷんえーあい", "OpenAI"), ("おーぷんえいあい", "OpenAI")];

/// ユーザー辞書の語をエンジンに入れる (文の途中でも変換できるように)。ジャンル辞書の語は候補の一覧にだけ足す
fn add_words(e: &mut Engine) {
    e.user_clear();
    // 「ユーザ辞書の単語は、読みが一致する部分から変換して表示する」がオフなら、読み全体の時だけ出す
    let whole = !crate::settings::bool_of("user_dict_partial", true);
    for w in user_words().into_iter().chain(system_words()) {
        // 日付や乱数のひな形は、変換するたびに中身が変わるので、候補の一覧を作る時に入れる
        if tzk_core::template::has(&w.surface) {
            continue;
        }
        let ok = match w.kind.as_str() {
            "名詞" | "" => e.user_add(&w.reading, &w.surface, "はしら", "柱", 1500, whole),
            "人名" => e.user_add(&w.reading, &w.surface, "たなか", "田中", 1500, whole),
            "地名" => e.user_add(&w.reading, &w.surface, "とうきょう", "東京", 1500, whole),
            "短縮よみ" => e.user_add(&w.reading, &w.surface, "はしら", "柱", 3000, true),
            _ => false,
        };
        if !ok {
            e.user_add(&w.reading, &w.surface, "ねこ", "猫", 1500, whole);
        }
    }
    for (r, s) in ADDED_WORDS {
        e.user_add(r, s, "はしら", "柱", 0, false);
    }
}

/// エンジンを使う。まだ開けていなければNoneを渡す。
pub fn with_engine<R>(f: impl FnOnce(Option<&mut Engine>) -> R) -> R {
    let mut g = match ENGINE.try_lock() {
        Ok(g) => g,
        Err(std::sync::TryLockError::WouldBlock) => {
            // 裏で開いている最中: 待たずにかなで進める
            return f(None);
        }
        Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
    };
    match &mut *g {
        Slot::Ready(e) => f(Some(e)),
        _ => f(None),
    }
}

/// ユーザー辞書を変えた後に呼ぶ。
pub fn reload_words() {
    if let Ok(mut g) = ENGINE.lock() {
        if let Slot::Ready(e) = &mut *g {
            add_words(e);
        }
    }
}

/// このプロセスのエンジンを閉じる (本体につなぎ直した後。メモリを本体の1つに戻す)。
/// 開いている最中なら何もしない。
/// このプロセスでエンジンを開いているか (試験用)。
pub fn engine_loaded() -> bool {
    ENGINE.lock().map(|g| matches!(*g, Slot::Ready(_) | Slot::Loading)).unwrap_or(false)
}

pub fn unload_engine() {
    if let Ok(mut g) = ENGINE.lock() {
        if matches!(*g, Slot::Ready(_) | Slot::Failed) {
            *g = Slot::Idle;
            log("engine unloaded (host is back)");
        }
    }
}

/// モデルを変えた後に呼ぶ。
pub fn reload_engine() {
    if let Ok(mut g) = ENGINE.lock() {
        *g = Slot::Idle;
    }
    warm_up();
}

// ------------------------------------------------------------------ zenz (AI変換)

// Zenz は単一スレッドで使う前提なので、Mutex の中で1つだけ持つ。
struct ZenzWrap(Zenz);
unsafe impl Send for ZenzWrap {}

enum ZenzSlot {
    Idle,
    Ready(ZenzWrap),
    Failed,
}

static ZENZ: Mutex<ZenzSlot> = Mutex::new(ZenzSlot::Idle);

/// zenz のモデルの置き場所 (`assets/zenz/ggml-model-Q5_K_M.gguf`)。
pub fn zenz_path() -> PathBuf {
    bundle_dir("assets").join("zenz").join("ggml-model-Q5_K_M.gguf")
}

/// zenz のスレッド数。計算の節目ごとに全部のスレッドがそろうのを待つので、ほかのアプリとコアを
/// 取り合うと急に遅くなる。論理コアの半分までにする
fn zenz_threads() -> i32 {
    std::thread::available_parallelism()
        .map(|n| n.get() / 2)
        .unwrap_or(2)
        .clamp(1, 8) as i32
}

/// 本体の側: zenz を使う。まだなら初めて使う時に開き、開けない時はこのプロセスでは
/// 二度と試さない (log は1回だけ)。enabled が false なら開かずに None を渡す。
pub fn with_zenz<R>(enabled: bool, f: impl FnOnce(Option<&mut Zenz>) -> R) -> R {
    if !enabled {
        return f(None);
    }
    let mut g = ZENZ.lock().unwrap_or_else(|p| p.into_inner());
    match &mut *g {
        ZenzSlot::Failed => f(None),
        ZenzSlot::Ready(z) => f(Some(&mut z.0)),
        ZenzSlot::Idle => {
            let path = zenz_path();
            if !path.is_file() {
                log(&format!("zenz: model missing: {}", path.display()));
                *g = ZenzSlot::Failed;
                return f(None);
            }
            let t = std::time::Instant::now();
            match Zenz::open(&path, zenz_threads()) {
                Ok(z) => {
                    log(&format!("zenz ready in {:?}", t.elapsed()));
                    *g = ZenzSlot::Ready(ZenzWrap(z));
                    match &mut *g {
                        ZenzSlot::Ready(z) => f(Some(&mut z.0)),
                        _ => unreachable!(),
                    }
                }
                Err(err) => {
                    log(&format!("zenz open failed: {err}"));
                    *g = ZenzSlot::Failed;
                    f(None)
                }
            }
        }
    }
}

/// キーの返事の中で zenz を使う。ほかの仕事が使っていて空かない時は、待ち続けずに None を渡す。
pub fn with_zenz_soon<R>(enabled: bool, f: impl FnOnce(Option<&mut Zenz>) -> R) -> R {
    const WAIT_MS: u128 = 300;
    let t = std::time::Instant::now();
    while enabled && matches!(ZENZ.try_lock(), Err(std::sync::TryLockError::WouldBlock)) {
        if t.elapsed().as_millis() > WAIT_MS {
            log("zenz: busy, engine only");
            return f(None);
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    with_zenz(enabled, f)
}

pub fn unload_zenz() {
    if let Ok(mut g) = ZENZ.lock() {
        if matches!(*g, ZenzSlot::Ready(_) | ZenzSlot::Failed) {
            *g = ZenzSlot::Idle;
            log("zenz unloaded (host is back)");
        }
    }
}

// ------------------------------------------------------------------ データ・学習・設定

pub fn data() -> &'static Data {
    static D: OnceLock<Data> = OnceLock::new();
    D.get_or_init(|| {
        let mut d = Data::load(&bundle_dir("data"));
        // 設定でダウンロードした住所の表
        if let Ok(mut f) = d.postal_file.lock() {
            *f = Some(crate::postal::user_path());
        }
        // 自分の顔文字 (顔文字.txt: 読みTAB顔文字TAB …。前の版のkaomoji.txtも読む) を足す
        let body = [kaomoji_path(), user_dir().join("kaomoji.txt")].iter().filter_map(|p| std::fs::read_to_string(p).ok()).collect::<Vec<_>>().join("\n");
        if !body.is_empty() {
            for line in body.lines().map(|l| l.trim_start_matches('\u{feff}')) {
                if line.starts_with('#') {
                    continue;
                }
                let mut it = line.split('\t');
                let (Some(r), rest) = (it.next(), it) else { continue };
                let faces: Vec<String> = rest.filter(|s| !s.trim().is_empty()).map(|s| s.trim().to_string()).collect();
                if !r.trim().is_empty() && !faces.is_empty() {
                    d.kaomoji.entry(r.trim().to_string()).or_default().extend(faces);
                }
            }
        }
        d
    })
}

pub fn history() -> &'static Mutex<History> {
    static H: OnceLock<Mutex<History>> = OnceLock::new();
    H.get_or_init(|| Mutex::new(History::open(&user_dir().join("history.tsv"))))
}

pub fn user_dict_path() -> PathBuf {
    user_dir().join("user_dict.tsv")
}

pub fn user_words() -> Vec<UserWord> {
    store::load_user_dict(&user_dict_path())
}

/// ユーザ辞書の語 (もしかして用)。ファイルが変わっていなければ前の物を返す。
pub fn user_words_cached() -> Vec<UserWord> {
    static CACHE: Mutex<Option<(Stamp, Vec<UserWord>)>> = Mutex::new(None);
    let stamp = path_stamp(&user_dict_path());
    let mut g = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((s, v)) = g.as_ref() {
        if *s == stamp {
            return v.clone();
        }
    }
    let v = store::load_user_dict(&user_dict_path());
    *g = Some((stamp, v.clone()));
    v
}

pub fn save_user_words(words: &[UserWord]) {
    let _ = store::save_user_dict(&user_dict_path(), words);
    reload_words();
}

/// 履歴学習の設定 (学習する・停止・無視)。
fn learning() -> tzk_core::preset::Learn {
    tzk_core::preset::Learn::from_value(crate::settings::get("learning").as_deref())
}

pub fn config() -> Config {
    use crate::settings::{bool_of, int_of};
    let mut c = Config::default();
    c.live = bool_of("live", true);
    c.live_stable = bool_of("live_stable", true);
    let learn = learning();
    c.learn = learn == tzk_core::preset::Learn::On;
    c.hide_learned = learn == tzk_core::preset::Learn::Ignore;
    c.predict = bool_of("prediction", true);
    c.punct = int_of("punct", if bool_of("punct_comma", false) { 1 } else { 0 }) as u8;
    c.atok_keys = bool_of("atok_keys", false);
    c.page_size = int_of("page_size", 9).clamp(3, 9) as usize;
    c.reconvert_wait_ms = int_of("reconvert_wait_ms", 1000).clamp(0, 5000) as u32;
    c.show_emoji = bool_of("show_emoji", true);
    c.show_kaomoji = bool_of("show_kaomoji", true);
    c.show_genre = bool_of("show_genre", true);
    c.show_variants = bool_of("show_variants", true);
    c.new_kanji = bool_of("new_kanji", true);
    c.show_letters = bool_of("show_letters", true);
    c.show_numbers = bool_of("show_numbers", true);
    c.show_calc = bool_of("show_calc", true);
    c.show_postal = bool_of("show_postal", false);
    c.show_dates = bool_of("show_dates", true);
    c.typo = bool_of("typo", true);
    c.typo_fix = crate::settings::int_of("typo_fix", 1).clamp(0, 2) as u8;
    c.latin = bool_of("latin", false);
    c.layout = keyboard_layout();
    c.punct_commit = bool_of("punct_commit", false);
    c.punct_commit_comma = bool_of("punct_commit_comma", true);
    c.punct_commit_marks = bool_of("punct_commit_marks", true);
    c.punct_commit_leaders = bool_of("punct_commit_leaders", false);
    c.half_space = bool_of("half_space", false);
    c.demote_emoji = bool_of("demote_emoji", true);
    c.show_english = bool_of("show_english", false);
    c.show_synonyms = bool_of("show_synonyms", false);
    c.group_cands = bool_of("group_cands", false);
    c.voicing = bool_of("voicing", true);
    c.voicing_all = bool_of("voicing_all", true);
    c.space2 = c.punct_commit && bool_of("space2", false);
    c.zenz = zenz_selected();
    c.zenz_limit = int_of("zenz_limit", 5).clamp(1, 10) as usize;
    c.paraphrase = bool_of("ai_paraphrase", true) && crate::ai::enabled();
    // 配信モード: 学習せず、学習した候補と予測を出さない
    if bool_of("stream_mode", false) {
        c.learn = false;
        c.predict = false;
        c.hide_learned = true;
    }
    c
}

/// 設定の「キーボード配列」。
pub fn keyboard_layout() -> tzk_core::keymap::Layout {
    tzk_core::keymap::Layout::from_setting(crate::settings::int_of("dvorak", 0) as i32)
}

/// いまの入力の表の名前: "standard"・同梱の表の名前・"kana_jis"・"kana_us"。
pub fn table_name() -> String {
    match crate::settings::get("kana_input").as_deref() {
        Some("jis") => return "kana_jis".into(),
        Some("us") => return "kana_us".into(),
        _ => {}
    }
    crate::settings::get("input_table").filter(|s| !s.is_empty()).unwrap_or_else(|| "standard".into())
}

fn make_base_table(name: &str) -> Table {
    match name {
        "standard" => Table::standard(),
        "kana_jis" | "kana_us" => Table::from_pairs(&tzk_core::keymap::kana_table()),
        "custom" => Table::from_pairs(&custom_pairs()),
        n if n.starts_with("custom") => Table::from_pairs(&custom_pairs()),
        n => bundled_tables().iter().find(|(x, _)| x == n).map(|(_, p)| Table::from_pairs(p)).unwrap_or_else(Table::standard),
    }
}

/// 入門パックを重ねる元の表。標準は、Windowsだけの綴りを足す前のMac版の表に重ねる。
fn pack_base_table(name: &str) -> Table {
    if name == "standard" { Table::mac_default() } else { make_base_table(name) }
}

/// いまの打鍵方式の表。設定が変わるまで作り直さない (1000行の表を毎打鍵つくらない)。
pub fn table() -> Arc<Table> {
    static CACHE: Mutex<Option<(String, Arc<Table>)>> = Mutex::new(None);
    let raw = table_name();
    let mut name = raw.clone();
    // カスタムの表は、書き換えたら読み直す
    if raw == "custom" {
        let t = std::fs::metadata(custom_table_path()).and_then(|m| m.modified()).ok();
        name = format!("custom{t:?}");
    }
    let pack = crate::settings::bool_of("tuinazik_pack", true) && tzk_core::romaji::tuinazik_pack_applies(&raw);
    let key = if pack { format!("{name}|pack") } else { name };
    let mut c = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((n, t)) = c.as_ref() {
        if *n == key {
            return t.clone();
        }
    }
    let t = Arc::new(if pack {
        let mut base = pack_base_table(&raw);
        base.add_tuinazik_pack();
        base
    } else {
        make_base_table(&raw)
    });
    *c = Some((key, t.clone()));
    t
}

/// 今の打鍵方式に TUINAZIK入門パックで足される綴りと出力。
pub fn tuinazik_pack_pairs() -> Vec<(String, String)> {
    let name = table_name();
    if !tzk_core::romaji::tuinazik_pack_applies(&name) {
        return Vec::new();
    }
    let base = pack_base_table(&name);
    let pack = tzk_core::romaji::tuinazik_pack();
    pack.iter()
        .filter(|(k, _)| !base.has_base_key(k))
        .cloned()
        .collect()
}

/// かな入力のキーボード (かな入力でなければNone)。
pub fn kana_layout() -> Option<tzk_core::keymap::KanaLayout> {
    match crate::settings::get("kana_input").as_deref() {
        Some("jis") => Some(tzk_core::keymap::KanaLayout::Jis),
        Some("us") => Some(tzk_core::keymap::KanaLayout::Us),
        _ => None,
    }
}

pub fn bundled_tables() -> &'static Vec<(String, Vec<(String, String)>)> {
    static T: OnceLock<Vec<(String, Vec<(String, String)>)>> = OnceLock::new();
    T.get_or_init(tzk_core::romaji::bundled_tables)
}

/// 表の名前の表示名。
pub fn table_label(name: &str) -> &'static str {
    match name {
        "standard" => "デフォルト",
        "tuinazik" => "TUINAZIK",
        "azik" => "AZIK",
        "custom" => "カスタム",
        "act" => "ACT",
        "mozc" => "Mozc",
        "msime" => "MS-IME",
        "kotoeri" => "ことえり",
        "kawasemi" => "かわせみ",
        "egbridge" => "EGBRIDGE",
        "vje" => "VJE",
        "atok" => "ATOK",
        "mac" => "Mac",
        "kana_jis" => "かな入力（JIS）",
        "kana_us" => "かな入力（US）",
        _ => "",
    }
}

/// プリセットを当てる (設定を書き換える)。
pub fn apply_preset(p: &tzk_core::preset::Preset) {
    use crate::settings::set;
    use tzk_core::preset::TableChoice;
    let b = |on: bool| if on { "1" } else { "0" };
    match p.table {
        TableChoice::Keep => {}
        TableChoice::Standard => set("input_table", "standard"),
        TableChoice::Named(n) => set("input_table", n),
    }
    if p.table != TableChoice::Keep {
        set("kana_input", "");
    }
    set("live", b(p.live));
    set("live_stable", b(p.stable));
    set("learning", p.learn.value());
    set("typo", b(p.typo));
    set("show_emoji", b(p.emoji));
    set("show_kaomoji", b(p.emoji));
    set("atok_keys", b(p.atok_keys));
    set("dvorak", b(p.dvorak));
    set("punct_commit", b(p.punct_commit));
    // →キーで意味パネルへ移るのは「TuinazooKey標準」だけ (ほかでは→キーを文節の操作に使う)
    set("dict_arrow", b(p.id == tzk_core::preset::PRESETS[0].id));
    set("preset", p.id);
}

/// いまの設定に合うプリセット。
pub fn current_preset() -> Option<&'static tzk_core::preset::Preset> {
    use crate::settings::bool_of;
    let table = crate::settings::get("input_table").filter(|s| !s.is_empty()).unwrap_or_else(|| "standard".into());
    let cur = tzk_core::preset::Current {
        table: &table,
        live: bool_of("live", true),
        stable: bool_of("live_stable", true),
        learn: learning(),
        punct_commit: bool_of("punct_commit", false),
        typo: bool_of("typo", true),
        emoji: bool_of("show_emoji", true),
        atok_keys: bool_of("atok_keys", false),
        dvorak: matches!(crate::settings::int_of("dvorak", 0), 1 | 5),
    };
    if crate::settings::get("kana_input").map(|k| !k.is_empty()).unwrap_or(false) {
        return None;
    }
    // 最後に当てたものが合っていればそれ、そうでなければ最初に合うもの
    let last = crate::settings::get("preset").unwrap_or_default();
    let all = &tzk_core::preset::PRESETS;
    all.iter().find(|p| p.id == last && p.matches(&cur)).or_else(|| all.iter().find(|p| p.matches(&cur)))
}

/// 学習 (選んだ候補と順位) を消す。前の記録はhistory.tsv.bakに残す。
pub fn clear_learning() -> bool {
    let path = user_dir().join("history.tsv");
    let mut h = history().lock().unwrap_or_else(|p| p.into_inner());
    if path.exists() && std::fs::rename(&path, path.with_extension("tsv.bak")).is_err() {
        return false;
    }
    *h = History::open(&path);
    true
}

/// 自分の顔文字のファイル (Mac版と同じ名前)。
pub fn kaomoji_path() -> PathBuf {
    user_dir().join("顔文字.txt")
}

/// 住所の表を読み直す (ダウンロードした後)。
pub fn reload_postal() {
    data().reload_postal();
}

// ------------------------------------------------------------------ システムのユーザ辞書

/// Mac版の「システムのユーザ辞書」(macOSのユーザ辞書) に当たる物。Windows版はMicrosoft IMEのユーザー辞書を
/// テキストに書き出したファイル (読みTAB語句TAB品詞) を読み込む。読み込んだ語はsystem_dict.tsvに置く。
pub fn system_dict_path() -> PathBuf {
    user_dir().join("system_dict.tsv")
}

pub fn system_words() -> Vec<UserWord> {
    store::load_user_dict(&system_dict_path())
}

pub fn system_dict_status() -> String {
    match crate::settings::get("system_dict_name").filter(|s| !s.is_empty()) {
        Some(name) if system_dict_path().exists() => format!("{}（{}件）", name, system_words().len()),
        _ => "未設定".into(),
    }
}

/// Microsoft IMEのユーザー辞書のテキスト (UTF-16かUTF-8) を読み込む。読めた語の数を返す。
pub fn import_system_dict(path: &std::path::Path) -> Option<usize> {
    let bytes = std::fs::read(path).ok()?;
    let text = if bytes.starts_with(&[0xff, 0xfe]) {
        let u: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&u)
    } else {
        String::from_utf8_lossy(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes)).into_owned()
    };
    let mut words = Vec::new();
    for line in text.lines() {
        if line.starts_with('!') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 2 || f[0].trim().is_empty() || f[1].trim().is_empty() {
            continue;
        }
        let kind = match f.get(2).map(|s| s.trim()).unwrap_or("") {
            k if k.starts_with("人名") || k == "姓" || k == "名" => "人名",
            k if k.starts_with("地名") => "地名",
            k if k.contains("短縮") => "短縮よみ",
            _ => "名詞",
        };
        words.push(UserWord { reading: tzk_core::text::to_hiragana(f[0].trim()), surface: f[1].trim().to_string(), kind: kind.into(), ..Default::default() });
    }
    if words.is_empty() {
        return None;
    }
    store::save_user_dict(&system_dict_path(), &words).ok()?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    crate::settings::set("system_dict_name", &name);
    reload_words();
    Some(words.len())
}

pub fn reset_system_dict() {
    let _ = std::fs::remove_file(system_dict_path());
    crate::settings::set("system_dict_name", "");
    reload_words();
}

/// カスタム入力テーブル (Mac版と同じ「ローマ字TABひらがな」の行)。
pub fn custom_table_path() -> PathBuf {
    user_dir().join("custom_table.tsv")
}

pub fn custom_pairs() -> Vec<(String, String)> {
    parse_pairs(&std::fs::read_to_string(custom_table_path()).unwrap_or_default())
}

/// 「キーTAB出力」の行を読む (# の行と空の行は飛ばす。Google日本語入力の3列目は捨てる)。
pub fn parse_pairs(body: &str) -> Vec<(String, String)> {
    body.trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let mut it = l.split('\t');
            let k = it.next()?.to_string();
            let v = it.next()?.to_string();
            (!k.is_empty() && !v.is_empty()).then_some((k, v))
        })
        .collect()
}

pub fn save_custom_pairs(p: &[(String, String)]) {
    let _ = std::fs::create_dir_all(user_dir());
    let body: String = p.iter().map(|(k, v)| format!("{k}\t{v}\n")).collect();
    let _ = std::fs::write(custom_table_path(), body);
}

/// ダウンロードフォルダ。
pub fn downloads_dir() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Downloads")
}

/// 本体の側: エンジンを使う。ほかのアプリが使っている間は待つ (開いている最中ならNone)。
pub fn with_engine_wait<R>(f: impl FnOnce(Option<&mut Engine>) -> R) -> R {
    sync_files();
    let mut g = ENGINE.lock().unwrap_or_else(|p| p.into_inner());
    match &mut *g {
        Slot::Ready(e) => f(Some(e)),
        _ => f(None),
    }
}

type Stamp = Option<(std::time::SystemTime, u64)>;

/// ファイルの印。中身ではなく、更新時刻と大きさで見る。
fn path_stamp(p: &std::path::Path) -> Stamp {
    std::fs::metadata(p).ok().and_then(|m| Some((m.modified().ok()?, m.len())))
}

/// 今の辞書とモデルの印。
fn file_stamps() -> (Stamp, Stamp, String, bool) {
    (path_stamp(&user_dict_path()), path_stamp(&system_dict_path()), model_name(), crate::settings::bool_of("user_dict_partial", true))
}

/// エンジンが読んだ辞書・モデルの印。読んだ時点の印を残し、次の頼みで比べる。
fn mark_stamps(s: (Stamp, Stamp, String, bool)) {
    *LAST.lock().unwrap_or_else(|p| p.into_inner()) = Some(s);
}

static LAST: Mutex<Option<(Stamp, Stamp, String, bool)>> = Mutex::new(None);

/// 本体の側: ほかのプロセス (設定のウィンドウなど) で変えた辞書とモデルを取り込む。
fn sync_files() {
    let now = file_stamps();
    let mut g = LAST.lock().unwrap_or_else(|p| p.into_inner());
    let prev = g.replace(now.clone());
    let Some(prev) = prev else { return };
    drop(g);
    if prev.2 != now.2 {
        log(&format!("host: model changed to {}", now.2));
        reload_engine();
    } else if prev.0 != now.0 || prev.1 != now.1 || prev.3 != now.3 {
        log("host: dictionary changed");
        reload_words();
    }
}

/// 変換プロフィール (設定の「変換プロフィール」) を左の文脈の前に足す。
/// 変換エンジンに文脈として渡すだけ。エンジンは左の文脈の後ろの方を使うので、
/// 本文が長い時はプロフィールは効かなくなる。
pub fn with_profile(left: &str) -> String {
    let p = crate::settings::get("profile").unwrap_or_default();
    let p = p.trim();
    if p.is_empty() {
        return left.to_string();
    }
    let end = if p.ends_with(['。', '.', '！', '？']) { "" } else { "。" };
    format!("{p}{end}{left}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_folder_uses_own_version() {
        let app = std::env::temp_dir().join(format!("tzk-own-{}", std::process::id())).join("app");
        std::fs::create_dir_all(app.join("0.2.5")).unwrap();
        std::fs::write(app.join("0.2.5/tuinazookey-host.exe"), "").unwrap();
        let own = Some(app.join("0.2.5"));
        assert_eq!(own_version_dir(&app.join("0.1.1"), "0.2.5"), own);
        assert_eq!(own_version_dir(&app.join("0.1.1").join("x86"), "0.2.5"), own);
        // 自分の版のフォルダ・その版が無い時・appの外 (開発中のビルド) は、いまの場所のまま
        assert_eq!(own_version_dir(&app.join("0.2.5").join("x86"), "0.2.5"), None);
        assert_eq!(own_version_dir(&app.join("0.1.1"), "0.2.6"), None);
        assert_eq!(own_version_dir(&app.parent().unwrap().join("dist"), "0.2.5"), None);
        let _ = std::fs::remove_dir_all(app.parent().unwrap());
    }
}
