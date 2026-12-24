//! 更新で、変わったファイルだけを配布のzipから落とす。
//!
//! 配布のzipは1つのままで、その中の要る所だけを範囲を指定して取る (HTTPのRange)。
//!
//! 1. リリースの `latest.tsv` (全部のファイルの大きさとSHA-256) を取り、GitHubが添付に付けるSHA-256と比べる
//! 2. いま入っている版に同じ中身のファイルがあれば、それを使う。版の番号は見ないので、何版飛ばしていてもよい
//! 3. 残りはzipの目次で場所を調べて取り、要る物だけの小さなzipに組み直して展開する
//! 4. 出来た一式の全部のファイルを、表のSHA-256と比べる
//!
//! どこかで食い違ったらErrを返す。呼んだ側 (release.rs) は、これまでどおりzipを丸ごと落とす。

use crate::manifest::Manifest;
use crate::ui::Progress;
use crate::{hash, net};
use std::io::Write;
use std::path::{Path, PathBuf};

/// 間がこれより狭ければ、分けずに続けて取る (要求を1つ増やすより速い)。
const GAP: u64 = 64 * 1024;
/// 最初に取るzipの末尾。目次はふつうこの中に収まる。
const TAIL: u64 = 64 * 1024;

/// 取ってくる範囲 [start, end)。
#[derive(Clone, Debug, PartialEq)]
struct Range {
    start: u64,
    end: u64,
}

/// zipの目次の1行。
#[derive(Clone, Debug)]
struct Item {
    name: String,
    size: u64,
    /// ファイルの頭 (local file header) の位置
    at: u64,
    /// 目次の行そのもの
    raw: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Plan {
    table: Manifest,
    current: PathBuf,
    /// 取ってくるファイルの目次
    need: Vec<Item>,
    ranges: Vec<Range>,
    /// 取ってくる量
    pub bytes: u64,
}

fn u16_at(b: &[u8], i: usize) -> Option<u64> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as u64)
}

fn u32_at(b: &[u8], i: usize) -> Option<u64> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as u64)
}

/// zipの末尾の記録 (EOCD) から、目次の (位置, 大きさ, 行の数)。
fn find_directory(tail: &[u8]) -> Option<(u64, u64, u64)> {
    let i = (0..=tail.len().checked_sub(22)?).rev().find(|&i| tail[i..i + 4] == *b"PK\x05\x06" && u16_at(tail, i + 20) == Some((tail.len() - i - 22) as u64))?;
    let (n, size, at) = (u16_at(tail, i + 10)?, u32_at(tail, i + 12)?, u32_at(tail, i + 16)?);
    // 4GBを超えるzip (zip64) は扱わない
    (n != 0xffff && size != 0xffff_ffff && at != 0xffff_ffff).then_some((at, size, n))
}

fn read_directory(mut d: &[u8], n: u64) -> Option<Vec<Item>> {
    let mut out = Vec::new();
    for _ in 0..n {
        if d.get(..4)? != b"PK\x01\x02" {
            return None;
        }
        // 暗号化・無圧縮とdeflate以外は扱わない
        if u16_at(d, 8)? & 1 != 0 || !matches!(u16_at(d, 10)?, 0 | 8) {
            return None;
        }
        let (size, at) = (u32_at(d, 24)?, u32_at(d, 42)?);
        if size == 0xffff_ffff || at == 0xffff_ffff {
            return None;
        }
        let name_len = u16_at(d, 28)? as usize;
        let len = 46 + name_len + u16_at(d, 30)? as usize + u16_at(d, 32)? as usize;
        let name = String::from_utf8_lossy(d.get(46..46 + name_len)?).replace('\\', "/");
        out.push(Item { name, size, at, raw: d.get(..len)?.to_vec() });
        d = &d[len..];
    }
    Some(out)
}

/// 要るファイルの範囲。隣り合う物・間の狭い物はまとめる。1つのファイルは、次のファイルの頭か目次の頭まで。
fn ranges_of(all: &[Item], need: &[Item], dir_at: u64) -> Vec<Range> {
    let mut heads: Vec<u64> = all.iter().map(|i| i.at).collect();
    heads.push(dir_at);
    heads.sort_unstable();
    let mut at: Vec<u64> = need.iter().map(|i| i.at).collect();
    at.sort_unstable();
    let mut out: Vec<Range> = Vec::new();
    for a in at {
        let end = heads.iter().copied().find(|h| *h > a).unwrap_or(dir_at);
        match out.last_mut() {
            Some(r) if a <= r.end + GAP => r.end = r.end.max(end),
            _ => out.push(Range { start: a, end }),
        }
    }
    out
}

fn same(p: &Path, size: u64, sha: &str) -> bool {
    std::fs::metadata(p).map(|m| m.is_file() && m.len() == size).unwrap_or(false) && hash::sha256_file(p) == sha
}

/// 何を取ってくれば新しい版になるかを調べる。表と目次だけを取り、ファイルはまだ取らない。
pub fn plan(r: &crate::release::Release, current: &Path) -> Result<Plan, String> {
    if r.table_sha.len() != 64 || r.sha256.len() != 64 {
        return Err("リリースに更新の表がない".into());
    }
    let body = net::get_bytes(&r.table_url)?;
    if hash::sha256_bytes(&body) != r.table_sha {
        return Err("更新の表の中身がリリースと違う".into());
    }
    let table = Manifest::parse(&String::from_utf8_lossy(&body))?;
    // zipだけを差し替えた時に、古い表で組み立てないようにする
    if table.version != r.version || table.zip_sha != r.sha256 || table.zip_size != r.size {
        return Err("更新の表と配布のzipが合わない".into());
    }
    plan_from(table, &r.zip_url, current)
}

/// 確かめ終わった表から計画を作る。
pub fn plan_from(table: Manifest, zip_url: &str, current: &Path) -> Result<Plan, String> {
    let zip_size = table.zip_size;
    let changed: Vec<_> = table.files.iter().filter(|e| !same(&current.join(&e.path), e.size, &e.sha)).collect();

    let broken = || "配布のzipの目次が読めない".to_string();
    let from = zip_size.saturating_sub(TAIL);
    let tail = net::get_range(zip_url, from, zip_size, |_| true)?;
    let (at, size, n) = find_directory(&tail).ok_or_else(broken)?;
    if at.checked_add(size).filter(|e| *e <= zip_size).is_none() {
        return Err(broken());
    }
    let dir = if at >= from { tail[(at - from) as usize..(at - from + size) as usize].to_vec() } else { net::get_range(zip_url, at, at + size, |_| true)? };
    let all = read_directory(&dir, n).ok_or_else(broken)?;

    let mut need = Vec::new();
    for e in changed {
        let i = all.iter().find(|i| i.name == e.path && i.size == e.size && i.at < at).ok_or_else(|| format!("配布のzipに {} がない", e.path))?;
        need.push(i.clone());
    }
    let ranges = ranges_of(&all, &need, at);
    let bytes = ranges.iter().map(|r| r.end - r.start).sum();
    Ok(Plan { table, current: current.to_path_buf(), need, ranges, bytes })
}

/// 表とzipだけで、全部のファイルを取り出せるか (リリースを作る時の確かめ)。
pub fn check_release(zip: &Path, table: &Path) -> Result<(), String> {
    let m = Manifest::parse(&std::fs::read_to_string(table).map_err(|e| e.to_string())?)?;
    let r = crate::release::Release {
        version: m.version.clone(),
        zip_url: zip.display().to_string(),
        size: m.zip_size,
        sha256: m.zip_sha.clone(),
        table_url: table.display().to_string(),
        table_sha: hash::sha256_file(table),
        ..Default::default()
    };
    // 何も入っていないPCのつもりで調べると、全部のファイルを探す
    let p = plan(&r, &zip.with_extension("無い"))?;
    if p.need.len() == m.files.len() { Ok(()) } else { Err("zipから取り出せないファイルがある".into()) }
}

/// 計画どおりに取って、新しい版の一式を out に作る。いま入っている版は変えない。
pub fn build(plan: &Plan, zip_url: &str, out: &Path, small: &Path, p: &Progress) -> Result<(), String> {
    p.text("変わったファイルを取得しています");
    p.set(0, plan.bytes);
    std::fs::create_dir_all(out).map_err(|e| format!("置き場所を作れません：{e}"))?;
    if !plan.need.is_empty() {
        fetch_small_zip(plan, zip_url, small, p)?;
        p.check()?;
        p.text("展開しています...");
        crate::release::extract(small, out)?;
        let _ = std::fs::remove_file(small);
    }
    p.text("中身を確かめています...");
    for e in &plan.table.files {
        p.check()?;
        let to = out.join(&e.path);
        if !to.exists() {
            let from = plan.current.join(&e.path);
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d).map_err(|e| format!("置き場所を作れません：{e}"))?;
            }
            // 同じ物はハードリンクで済ませる。作れない所 (別のドライブなど) では写す
            if std::fs::hard_link(&from, &to).is_err() {
                std::fs::copy(&from, &to).map_err(|x| format!("{}: {x}", from.display()))?;
            }
        }
        if !same(&to, e.size, &e.sha) {
            return Err(format!("{} の中身が更新の表と違います", e.path));
        }
    }
    Ok(())
}

/// 取ってきた範囲を並べ、位置を書き直した目次を付けて、要る物だけのzipにする。
fn fetch_small_zip(plan: &Plan, zip_url: &str, small: &Path, p: &Progress) -> Result<(), String> {
    let w = |e: std::io::Error| format!("書き込めません：{e}");
    let mut f = std::io::BufWriter::new(std::fs::File::create(small).map_err(w)?);
    let mut put = 0u64;
    let mut dir = Vec::new();
    for r in &plan.ranges {
        let body = net::get_range(zip_url, r.start, r.end, |n| {
            p.set(put + n, plan.bytes);
            !p.cancelled()
        })?;
        f.write_all(&body).map_err(w)?;
        for i in plan.need.iter().filter(|i| (r.start..r.end).contains(&i.at)) {
            let at = u32::try_from(put + i.at - r.start).map_err(|_| "大きすぎます".to_string())?;
            let mut raw = i.raw.clone();
            raw[42..46].copy_from_slice(&at.to_le_bytes());
            dir.extend_from_slice(&raw);
        }
        put += body.len() as u64;
    }
    let (n, size, at) = (plan.need.len() as u16, dir.len() as u32, u32::try_from(put).map_err(|_| "大きすぎます".to_string())?);
    f.write_all(&dir).map_err(w)?;
    f.write_all(b"PK\x05\x06\0\0\0\0").map_err(w)?;
    f.write_all(&n.to_le_bytes()).map_err(w)?;
    f.write_all(&n.to_le_bytes()).map_err(w)?;
    f.write_all(&size.to_le_bytes()).map_err(w)?;
    f.write_all(&at.to_le_bytes()).map_err(w)?;
    f.write_all(&[0, 0]).map_err(w)?;
    f.flush().map_err(w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Entry;
    use crate::release::Release;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            crate::remove_tree(&self.0);
        }
    }

    /// 縮みにくい中身 (大きさが分かりやすいように)
    fn noise(n: usize, seed: u32) -> Vec<u8> {
        let mut x = seed | 1;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as u8
            })
            .collect()
    }

    /// 新しい版の一式・zip・表と、いま入っている版を作る。
    fn world(name: &str) -> (Dir, Release, PathBuf) {
        let d = std::env::temp_dir().join(format!("tzk-part-{name}-{}", std::process::id()));
        crate::remove_tree(&d);
        let (new, cur) = (d.join("new"), d.join("cur"));
        let files: Vec<(&str, Vec<u8>)> = vec![
            ("LICENSE", b"license".to_vec()),
            ("assets/big.bin", noise(3_000_000, 1)),
            ("assets/zenz/model.gguf", noise(2_000_000, 2)),
            ("data/a.tsv", "あ\tい\n".repeat(50_000).into_bytes()),
            ("empty.txt", Vec::new()),
            ("tuinazookey-setup.exe", noise(300_000, 3)),
            ("tuinazookey.dll", noise(200_000, 4)),
            ("x86/tuinazookey.dll", noise(200_000, 5)),
        ];
        let mut table = Manifest { version: "9.9.9".into(), base: "https://x".into(), zip: Some("a.zip".into()), ..Default::default() };
        for (n, b) in &files {
            for root in [&new, &cur] {
                let p = root.join(n);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(&p, b).unwrap();
            }
            table.files.push(Entry { path: n.to_string(), size: b.len() as u64, sha: hash::sha256_bytes(b) });
        }
        // いまの版: DLLの中身が違い (大きさは同じ)、setupが古く、ライセンスが無い
        std::fs::write(cur.join("tuinazookey.dll"), noise(200_000, 40)).unwrap();
        std::fs::write(cur.join("tuinazookey-setup.exe"), noise(100, 30)).unwrap();
        std::fs::remove_file(cur.join("LICENSE")).unwrap();
        let zip = d.join("a.zip");
        // 配布のzipと同じ作り方 (DEVELOP.mdの手順)
        let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/tar.exe");
        let names: Vec<_> = std::fs::read_dir(&new).unwrap().flatten().map(|e| e.file_name()).collect();
        assert!(std::process::Command::new(tar).current_dir(&new).args(["-a", "-c", "-f"]).arg(&zip).args(&names).status().unwrap().success());
        table.zip_size = std::fs::metadata(&zip).unwrap().len();
        table.zip_sha = hash::sha256_file(&zip);
        let tsv = d.join("latest.tsv");
        std::fs::write(&tsv, table.write()).unwrap();
        let r = Release {
            version: "9.9.9".into(),
            zip_url: zip.display().to_string(),
            zip_name: "a.zip".into(),
            size: table.zip_size,
            sha256: table.zip_sha.clone(),
            table_url: tsv.display().to_string(),
            table_sha: hash::sha256_file(&tsv),
            ..Default::default()
        };
        (Dir(d), r, cur)
    }

    #[test]
    fn takes_only_what_changed() {
        let (d, r, cur) = world("changed");
        let pl = plan(&r, &cur).unwrap();
        let mut names: Vec<_> = pl.need.iter().map(|i| i.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["LICENSE", "tuinazookey-setup.exe", "tuinazookey.dll"]);
        assert!(pl.bytes < 700_000, "{}", pl.bytes);
        assert!(r.size > 5_000_000);
        let out = d.0.join("out");
        let p = Progress::new();
        build(&pl, &r.zip_url, &out, &d.0.join("small.zip"), &p).unwrap();
        assert_eq!((p.done(), p.total()), (pl.bytes, pl.bytes));
        for e in &pl.table.files {
            assert_eq!(std::fs::read(out.join(&e.path)).unwrap(), std::fs::read(d.0.join("new").join(&e.path)).unwrap(), "{}", e.path);
        }
        // いま入っている版は変えない
        assert_eq!(std::fs::read(cur.join("tuinazookey.dll")).unwrap(), noise(200_000, 40));
        assert!(!cur.join("LICENSE").exists());
    }

    #[test]
    fn works_from_nothing_and_from_the_same() {
        let (d, r, cur) = world("ends");
        // 何も無い所から: 全部取る
        let pl = plan(&r, &d.0.join("無い")).unwrap();
        assert_eq!(pl.need.len(), pl.table.files.len());
        build(&pl, &r.zip_url, &d.0.join("o1"), &d.0.join("s1.zip"), &Progress::new()).unwrap();
        // 全部同じ: 何も取らない
        let pl = plan(&r, &d.0.join("new")).unwrap();
        assert_eq!((pl.need.len(), pl.bytes), (0, 0));
        build(&pl, &r.zip_url, &d.0.join("o2"), &d.0.join("s2.zip"), &Progress::new()).unwrap();
        assert!(cur.exists());
    }

    #[test]
    fn refuses_what_does_not_match() {
        let (d, r, cur) = world("bad");
        let err = |f: &dyn Fn(&mut Release)| {
            let mut x = r.clone();
            f(&mut x);
            plan(&x, &cur).unwrap_err()
        };
        assert!(err(&|x| x.table_sha = "0".repeat(64)).contains("中身がリリースと違う"));
        assert!(err(&|x| x.table_sha = String::new()).contains("表がない"));
        assert!(err(&|x| x.sha256 = "0".repeat(64)).contains("合わない"));
        assert!(err(&|x| x.version = "9.9.8".into()).contains("合わない"));

        // zipの中身が途中で変わった (表のSHA-256と合わない)
        let pl = plan(&r, &cur).unwrap();
        let dll = pl.need.iter().find(|i| i.name == "tuinazookey.dll").unwrap().at as usize;
        let mut z = std::fs::read(&r.zip_url).unwrap();
        z[dll + 1000] ^= 0xff;
        let bad = d.0.join("bad.zip");
        std::fs::write(&bad, &z).unwrap();
        assert!(build(&pl, &bad.display().to_string(), &d.0.join("o3"), &d.0.join("s3.zip"), &Progress::new()).is_err());

        // 計画の後で、手元のファイルが変わった
        std::fs::write(cur.join("assets/big.bin"), noise(3_000_000, 99)).unwrap();
        assert!(build(&pl, &r.zip_url, &d.0.join("o4"), &d.0.join("s4.zip"), &Progress::new()).unwrap_err().contains("big.bin"));
    }

    #[test]
    fn falls_back_to_the_whole_zip() {
        let (d, mut r, cur) = world("whole");
        r.plan = Some(plan(&r, &cur).unwrap());
        assert!(r.download_size() < r.size);
        let check = |x: &Path| r.plan.as_ref().unwrap().table.files.iter().all(|e| same(&x.join(&e.path), e.size, &e.sha));
        // 変わったファイルだけで済む時
        let x = crate::release::fetch(&r, &Progress::new(), &d.0.join("w1")).unwrap();
        assert!(x.ends_with("part") && check(&x));
        // 調べた後で手元のファイルが変わった時は、丸ごと落とした物を使う
        std::fs::write(cur.join("assets/big.bin"), b"x").unwrap();
        let x = crate::release::fetch(&r, &Progress::new(), &d.0.join("w2")).unwrap();
        assert!(x.ends_with("x") && check(&x));
        // 中止した時は、丸ごとの方へ進まない
        let p = Progress::new();
        p.cancel();
        assert_eq!(crate::release::fetch(&r, &p, &d.0.join("w3")), Err("中止しました".into()));
        assert!(!d.0.join("w3").join("x").exists());
    }

    #[test]
    fn cancel_stops() {
        let (d, r, cur) = world("cancel");
        let pl = plan(&r, &cur).unwrap();
        let p = Progress::new();
        p.cancel();
        assert_eq!(build(&pl, &r.zip_url, &d.0.join("o"), &d.0.join("s.zip"), &p), Err("中止しました".into()));
    }

    #[test]
    fn directory_must_be_whole() {
        assert!(find_directory(b"").is_none());
        assert!(find_directory(&[0u8; 100]).is_none());
        assert!(read_directory(b"PK\x01\x02", 1).is_none());
        let it = |at| Item { name: String::new(), size: 0, at, raw: Vec::new() };
        let far = GAP + 200;
        let all = [it(0), it(100), it(200), it(200 + far)];
        // 隣り合う物はまとめ、離れた物は分ける。最後の物は目次の頭まで
        assert_eq!(ranges_of(&all, &[it(100), it(0)], 9_000_000), vec![Range { start: 0, end: 200 }]);
        assert_eq!(ranges_of(&all, &[it(0), it(200 + far)], 9_000_000), vec![Range { start: 0, end: 100 }, Range { start: 200 + far, end: 9_000_000 }]);
    }

    /// 本物のReleaseで確かめる: TZK_T_CURRENT のフォルダから、最新の版の一式を TZK_T_OUT に作る。
    #[test]
    #[ignore]
    fn from_github() {
        let v = |k: &str| PathBuf::from(std::env::var_os(k).unwrap());
        let r = crate::release::fetch_latest().unwrap();
        let t = std::time::Instant::now();
        let pl = plan(&r, &v("TZK_T_CURRENT")).unwrap();
        eprintln!("v{}: {} 個、{:.1} MB / 全部だと {:.1} MB (範囲 {} つ、調べるのに {:?})", r.version, pl.need.len(), pl.bytes as f64 / 1048576.0, r.size as f64 / 1048576.0, pl.ranges.len(), t.elapsed());
        let out = v("TZK_T_OUT");
        build(&pl, &r.zip_url, &out, &out.with_extension("zip"), &Progress::new()).unwrap();
        eprintln!("合計 {:?}", t.elapsed());
    }
}
