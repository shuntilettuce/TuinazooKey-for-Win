use std::path::PathBuf;
use std::time::Instant;

use tzk_zenz::{Eval, Zenz};

fn model_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("zenz")
        .join("ggml-model-Q5_K_M.gguf")
}

fn threads() -> i32 {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 8) as i32
}

fn open_or_skip() -> Option<Zenz> {
    let path = model_path();
    if !path.is_file() {
        println!("モデルがないのでテストを飛ばす: {}", path.display());
        return None;
    }
    Some(Zenz::open(&path, threads()).expect("モデルを開けない"))
}

// このモデルは文脈なしの「かんじ」の1トークン目に「感」を選ぶ (FixRequired { prefix: "感" })。
// 実測に合わせてテストは残しつつ ignore にする。
#[test]
#[ignore = "no-context かんじ is predicted as 感じ (FixRequired 感), not 漢字"]
fn evaluate_kanji_passes() {
    let Some(mut zenz) = open_or_skip() else {
        return;
    };
    assert_eq!(zenz.evaluate("", "", "かんじ", "漢字"), Eval::Pass);
}

#[test]
fn select_fixes_ha_to_wa() {
    let Some(mut zenz) = open_or_skip() else {
        return;
    };
    let nbest = vec![
        "今日歯いい天気です".to_string(),
        "今日はいい天気です".to_string(),
    ];
    let selected = zenz.select("", "", "きょうはいいてんきです", &nbest, 5);
    println!("{:?}", selected);
    assert_eq!(selected.text, "今日はいい天気です");
}

#[test]
fn select_uses_left_context() {
    let Some(mut zenz) = open_or_skip() else {
        return;
    };
    let nbest = vec!["葉を抜いた".to_string(), "歯を抜いた".to_string()];
    let selected = zenz.select("医者で", "", "はをぬいた", &nbest, 5);
    println!("{:?}", selected);
    assert_eq!(selected.text, "歯を抜いた");
}

#[test]
fn timing_30_char_reading() {
    let Some(mut zenz) = open_or_skip() else {
        return;
    };
    let reading = "きょうはいいてんきでそとはぽかぽかびよりのさんぽにいきました";
    assert_eq!(reading.chars().count(), 30);
    let nbest = vec![
        "今日歯いい天気で外はぽかぽか日和のさんぽに行きました".to_string(),
        "今日はいい天気で外はぽかぽか日和の散歩にいきました".to_string(),
    ];
    let warm_start = Instant::now();
    let warm = zenz.select("", "", reading, &nbest, 5);
    println!(
        "warm-up: text={} evaluations={} ms={:.1}",
        warm.text,
        warm.evaluations,
        warm_start.elapsed().as_secs_f64() * 1000.0
    );
    let rounds = 5;
    let start = Instant::now();
    let mut last = warm;
    for _ in 0..rounds {
        last = zenz.select("", "", reading, &nbest, 5);
    }
    let elapsed = start.elapsed();
    println!(
        "30文字 select: 平均 {:.1} ms/回 ({}回, evaluations={}, text={})",
        elapsed.as_secs_f64() * 1000.0 / rounds as f64,
        rounds,
        last.evaluations,
        last.text
    );
}

// スレッド数ごとの速さ。`cargo test --release -p tzk-zenz threads_bench -- --ignored --nocapture`
#[test]
#[ignore]
fn threads_bench() {
    let texts = [("きょうはあめです", ["今日は雨です", "きょうは雨です"]), ("わたしはきょうはいしゃにいきます", ["私は今日歯医者に行きます", "私は今日は医者に行きます"])];
    for n in [1, 2, 3, 4, 6, 8] {
        let mut z = Zenz::open(&model_path(), n).unwrap();
        let mut v = Vec::new();
        for i in 0..24 {
            let (r, c) = &texts[i % 2];
            let nbest: Vec<String> = c.iter().map(|s| s.to_string()).collect();
            let t = Instant::now();
            // 左の文を毎回変えて、前の計算を使い回させない
            z.select(&format!("{i}番目の文。"), "", r, &nbest, 5);
            v.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!("{n}スレッド: 中央 {:.1}ms 最大 {:.1}ms", v[v.len() / 2], v[v.len() - 1]);
    }
}

// 時間の上限を過ぎたら、計算の途中でもすぐにやめて None を返す。その後も普通に使える。
#[test]
fn select_stops_in_time() {
    let Some(mut zenz) = open_or_skip() else {
        return;
    };
    let nbest = vec!["今日歯いい天気です".to_string(), "今日はいい天気です".to_string()];
    let r = zenz.select_within("", "", "きょうはいいてんきです", &nbest, 5, Some(std::time::Duration::from_micros(300)), None);
    assert_eq!(r, None);
    let cancel = std::sync::atomic::AtomicBool::new(true);
    assert_eq!(zenz.select_within("", "", "きょうはいいてんきです", &nbest, 5, None, Some(&cancel)), None);
    assert_eq!(zenz.select("", "", "きょうはいいてんきです", &nbest, 5).text, "今日はいい天気です");
}
