//! 開発の道具。`cargo run -p xtask --release -- <命令>`
//!
//!   icons              アイコン (crates/tsf/res/*.ico) を描き直す
//!   deploy-dev         ビルドしたDLLをdistに置き、HKCUのCOM登録をそこへ向ける (管理者権限は要らない)
//!   package            配布の一式をdist/packageに作る
//!   test-ui <台本>     見えない別のデスクトップで試験のアプリ (tests/harness.exe) を動かす
//!   png <bmp>…         候補ウィンドウの書き出し (BMP) をPNGにする

mod meanings;
use std::path::{Path, PathBuf};
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;

const CLSID: &str = "{B3B0E2B4-6C2A-4B2E-9C6E-2B0F2E4D7A11}";

fn root() -> PathBuf {
    // ビルドしたPCと別のPCで試験だけを流す時は、リポジトリの場所を渡す
    if let Some(d) = std::env::var_os("TZK_REPO") {
        return PathBuf::from(d);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn plain(p: &Path) -> String {
    p.display().to_string().trim_start_matches(r"\\?\").to_string()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let r = match args.first().map(|s| s.as_str()) {
        Some("icons") => icons(),
        Some("deploy-dev") => deploy_dev(),
        Some("package") => package(),
        Some("manifest") => manifest(&args[1..]),
        Some("geturl") => geturl(&args[1..]),
        Some("test-ui") => test_ui(&args[1..]),
        Some("release-check") => release_check(&args[1..]),
        Some("png") => args[1..].iter().try_for_each(|a| bmp_to_png(Path::new(a))),
        Some("strings") => strings(&args[1..]),
        Some("ui-text") => ui_text(&args[1..]),
        Some("meanings-wikt") => meanings::wikt(&args[1..], &root()),
        Some("meanings-wiki") => meanings::wiki(&args[1..], &root()),
        Some("tables") => tables(&args[1..]),
        Some("import-tables") => import_tables(),
        Some("mac-assets") => mac_assets(&args[1..]),
        Some("asm-refs") => asm_refs(&args[1..]),
        Some("asm-dump") => asm_dump(&args[1..]),
        Some("asm-annot") => asm_annot(&args[1..]),
        Some(c @ ("crop" | "pix" | "hline" | "vline")) => px_tool(c, &args[1..]),
        _ => Err("命令: icons | deploy-dev | package | test-ui <台本> | png <bmp>…".into()),
    };
    if let Err(e) = r {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

type R = Result<(), String>;

fn e<T: std::fmt::Display>(x: T) -> String {
    x.to_string()
}

// ------------------------------------------------------------------ アイコン

/// アイコンをMac版の素材 (crates/tsf/res/mac/*.png、mac-assetsで取り出したもの) から作る。
///   app.ico     アプリ (枡)。入力方式の一覧・アンインストールの項目・ウィンドウに出る
///   tsu.ico     日本語入力の時 (朱の枠に「つ」)。ai.ico・sumi.icoは同じ形を藍・墨に塗り替えたもの
///   alpha.ico   英字の時 (枠に「T」)
/// Mac版のモードのアイコンは22x16と44x32の横長で、真ん中の正方形に絵がある。そこを切り出して使い、
/// ほかの大きさは近い方から縮める・広げる。
fn icons() -> R {
    let res = root().join("crates/tsf/res");
    let mac = res.join("mac");
    let preview = root().join("target/icons");
    std::fs::create_dir_all(&preview).map_err(e)?;
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(e)?;
        // アプリ
        let app = load_png(&wic, &mac.join("app_1024.png"))?;
        let mut pngs = Vec::new();
        for n in [16u32, 20, 24, 32, 40, 48, 64, 128, 256] {
            pngs.push((n, encode_png(&wic, &scale(&wic, &app, n)?)?));
        }
        write_ico(&res.join("app.ico"), &pngs)?;
        std::fs::write(preview.join("app.png"), &pngs.last().unwrap().1).map_err(e)?;
        // ウィンドウの中に描く用 (DLLに埋め込む)
        std::fs::write(mac.join("app_256.png"), &pngs.last().unwrap().1).map_err(e)?;
        println!("icon app.ico");
        // 入力モード
        let modes: [(&str, &str, Option<u32>); 4] = [("tsu.ico", "tsu", None), ("ai.ico", "tsu", Some(0x2e4a7d)), ("sumi.ico", "tsu", Some(0x3a3632)), ("alpha.ico", "t", None)];
        for (file, stem, color) in modes {
            let s16 = square(&wic, &load_png(&wic, &mac.join(format!("{stem}_16.png")))?, 16)?;
            let s32 = square(&wic, &load_png(&wic, &mac.join(format!("{stem}_32.png")))?, 32)?;
            let mut pngs = Vec::new();
            for n in [16u32, 20, 24, 32, 40, 48, 64] {
                let src = if n < 24 { if n == 16 { s16.clone() } else { scale(&wic, &s32, n)? } } else if n == 32 { s32.clone() } else { scale(&wic, &s32, n)? };
                let img = match color {
                    Some(c) => recolor(&wic, &src, c)?,
                    None => src,
                };
                pngs.push((n, encode_png(&wic, &img)?));
            }
            write_ico(&res.join(file), &pngs)?;
            std::fs::write(preview.join(file).with_extension("png"), &pngs[3].1).map_err(e)?;
            println!("icon {file}");
        }
    }
    Ok(())
}

/// PNGを乗算済みBGRAのビットマップに読む。
unsafe fn load_png(wic: &IWICImagingFactory, path: &Path) -> Result<IWICBitmap, String> {
    let dec = wic.CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).map_err(|x| format!("{}: {x}", path.display()))?;
    let fr = dec.GetFrame(0).map_err(e)?;
    let conv = wic.CreateFormatConverter().map_err(e)?;
    conv.Initialize(&fr, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).map_err(e)?;
    wic.CreateBitmapFromSource(&conv, WICBitmapCacheOnLoad).map_err(e)
}

/// 真ん中のn×nを切り出す (横長のモードのアイコンから正方形を取る)。
unsafe fn square(wic: &IWICImagingFactory, src: &IWICBitmap, n: u32) -> Result<IWICBitmap, String> {
    let (mut w, mut h) = (0u32, 0u32);
    src.GetSize(&mut w, &mut h).map_err(e)?;
    let clip = wic.CreateBitmapClipper().map_err(e)?;
    let r = WICRect { X: ((w - n) / 2) as i32, Y: ((h - n) / 2) as i32, Width: n as i32, Height: n as i32 };
    clip.Initialize(src, &r).map_err(e)?;
    wic.CreateBitmapFromSource(&clip, WICBitmapCacheOnLoad).map_err(e)
}

unsafe fn scale(wic: &IWICImagingFactory, src: &IWICBitmap, n: u32) -> Result<IWICBitmap, String> {
    let sc = wic.CreateBitmapScaler().map_err(e)?;
    sc.Initialize(src, n, n, WICBitmapInterpolationModeHighQualityCubic).map_err(e)?;
    wic.CreateBitmapFromSource(&sc, WICBitmapCacheOnLoad).map_err(e)
}

/// 形 (α) はそのままに、色だけ塗り替える。
unsafe fn recolor(wic: &IWICImagingFactory, src: &IWICBitmap, rgb: u32) -> Result<IWICBitmap, String> {
    let (mut w, mut h) = (0u32, 0u32);
    src.GetSize(&mut w, &mut h).map_err(e)?;
    let mut px = vec![0u8; (w * h * 4) as usize];
    src.CopyPixels(std::ptr::null(), w * 4, &mut px).map_err(e)?;
    let (r, g, b) = ((rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff);
    for c in px.chunks_exact_mut(4) {
        let a = c[3] as u32;
        c[0] = (b * a / 255) as u8;
        c[1] = (g * a / 255) as u8;
        c[2] = (r * a / 255) as u8;
    }
    wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, &px).map_err(e)
}

unsafe fn encode_png(wic: &IWICImagingFactory, src: &IWICBitmap) -> Result<Vec<u8>, String> {
    let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true).map_err(e)?;
    let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).map_err(e)?;
    enc.Initialize(&stream, WICBitmapEncoderNoCache).map_err(e)?;
    let mut frame = None;
    enc.CreateNewFrame(&mut frame, std::ptr::null_mut()).map_err(e)?;
    let frame = frame.ok_or("frame")?;
    frame.Initialize(None).map_err(e)?;
    // PNGは乗算していない α で持つ
    let conv = wic.CreateFormatConverter().map_err(e)?;
    conv.Initialize(src, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).map_err(e)?;
    let (mut w, mut h) = (0u32, 0u32);
    src.GetSize(&mut w, &mut h).map_err(e)?;
    frame.SetSize(w, h).map_err(e)?;
    let mut fmt = GUID_WICPixelFormat32bppBGRA;
    frame.SetPixelFormat(&mut fmt).map_err(e)?;
    frame.WriteSource(&conv, std::ptr::null()).map_err(e)?;
    frame.Commit().map_err(e)?;
    enc.Commit().map_err(e)?;
    let mut stat = STATSTG::default();
    stream.Stat(&mut stat, STATFLAG_NONAME).map_err(e)?;
    let len = stat.cbSize as usize;
    stream.Seek(0, STREAM_SEEK_SET, None).map_err(e)?;
    let mut buf = vec![0u8; len];
    let mut got = 0u32;
    stream.Read(buf.as_mut_ptr() as _, len as u32, Some(&mut got)).ok().map_err(e)?;
    buf.truncate(got as usize);
    Ok(buf)
}

/// .icoの入れ物 (中身はどの大きさもPNG)。
fn write_ico(path: &Path, imgs: &[(u32, Vec<u8>)]) -> R {
    let mut f = Vec::new();
    f.extend_from_slice(&[0, 0, 1, 0]);
    f.extend_from_slice(&(imgs.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * imgs.len();
    for (n, png) in imgs {
        let b = if *n >= 256 { 0 } else { *n as u8 };
        f.extend_from_slice(&[b, b, 0, 0]);
        f.extend_from_slice(&1u16.to_le_bytes());
        f.extend_from_slice(&32u16.to_le_bytes());
        f.extend_from_slice(&(png.len() as u32).to_le_bytes());
        f.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += png.len();
    }
    for (_, png) in imgs {
        f.extend_from_slice(png);
    }
    std::fs::write(path, f).map_err(e)
}

// ------------------------------------------------------------------ Mac版の見た目の素材

/// Mac版のResourcesから絵を取り出してPNGにする。
///   mac-assets <Resources> <出力の場所>
/// AppIcon.icnsの中のPNG、*.tiff (入力モードのアイコン)、Assets.carの絵 (LZFSEで圧縮したBGRA)。
fn mac_assets(args: &[String]) -> R {
    let src = PathBuf::from(args.first().ok_or("Resourcesを指定する")?);
    let out = PathBuf::from(args.get(1).ok_or("出力の場所を指定する")?);
    std::fs::create_dir_all(&out).map_err(e)?;
    // icns: 「icns」「全体の長さ」の後に「種類4字」「長さ (見出しを含む)」「中身」が続く
    let icns = std::fs::read(src.join("AppIcon.icns")).map_err(e)?;
    let mut p = 8;
    while p + 8 <= icns.len() {
        let kind = String::from_utf8_lossy(&icns[p..p + 4]).to_string();
        let len = u32::from_be_bytes(icns[p + 4..p + 8].try_into().unwrap()) as usize;
        if len < 8 || p + len > icns.len() {
            break;
        }
        let body = &icns[p + 8..p + len];
        if body.starts_with(b"\x89PNG") {
            let f = out.join(format!("icns_{kind}.png"));
            std::fs::write(&f, body).map_err(e)?;
            println!("{} {} bytes", f.display(), body.len());
        } else {
            println!("icns {kind}: {} bytes (PNGではない)", body.len());
        }
        p += len;
    }
    // tiff: WICで読んでPNGに
    for entry in std::fs::read_dir(&src).map_err(e)? {
        let path = entry.map_err(e)?.path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if name.ends_with(".tiff") && !name.starts_with("._") {
            // 1つのtiffに大きさ違いが何枚か入っている
            unsafe {
                let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(e)?;
                let dec = wic.CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).map_err(e)?;
                for i in 0..dec.GetFrameCount().map_err(e)? {
                    let fr = dec.GetFrame(i).map_err(e)?;
                    let (mut w, mut h) = (0u32, 0u32);
                    fr.GetSize(&mut w, &mut h).map_err(e)?;
                    let bmp = wic.CreateBitmapFromSource(&fr, WICBitmapCacheOnLoad).map_err(e)?;
                    let f = out.join(format!("{}_{w}x{h}.png", name.trim_end_matches(".tiff")));
                    std::fs::write(&f, encode_png(&wic, &bmp)?).map_err(e)?;
                    println!("{}", f.display());
                }
            }
        }
    }
    car_images(&std::fs::read(src.join("Assets.car")).map_err(e)?, &out)
}

/// Assets.carの絵を取り出す。BOMの木は読まずに、各レンディション (「CTSI」見出し) を順に探す。
/// 見出しの形 (どれもリトルエンディアン):
///   0 'ISTC' / 4版 / 8フラグ / 12幅 / 16高さ / 20倍率 (×100) / 24画素の形 ('BGRA' など) / 28色空間
///   32更新時刻 / 36レイアウト (u16) / 38 0 / 40名前 (128バイト) / 168 TLVの長さ / 172bitマップの数
///   176 0 / 180データの長さ / 184 TLV / その後にデータ
/// データ: 'MLEC' / 4フラグ / 8圧縮の種類 / 12長さ / 16中身。'KCBC' は大きな絵を帯に分けたもの。
fn car_images(car: &[u8], out: &Path) -> R {
    let rd32 = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let mut i = 0;
    let mut n = 0;
    while let Some(off) = find(&car[i..], b"ISTC") {
        let h = i + off;
        i = h + 4;
        if h + 184 > car.len() {
            break;
        }
        let w = rd32(car, h + 12);
        let ht = rd32(car, h + 16);
        let scale = rd32(car, h + 20);
        let fmt = String::from_utf8_lossy(&car[h + 24..h + 28]).to_string();
        let name_raw = &car[h + 40..h + 168];
        let name = String::from_utf8_lossy(&name_raw[..name_raw.iter().position(|&c| c == 0).unwrap_or(128)]).to_string();
        let tlv = rd32(car, h + 168) as usize;
        let data_len = rd32(car, h + 180) as usize;
        let d = h + 184 + tlv;
        let magic = if d + 4 <= car.len() { String::from_utf8_lossy(&car[d..d + 4]).to_string() } else { "?".into() };
        println!("car {name}: {w}x{ht} @{} {fmt} tlv={tlv} data={data_len} {magic}", scale / 100);
        if w == 0 || ht == 0 || d + 16 > car.len() || !(fmt == "BGRA" || fmt == "WBGR") || data_len < 16 {
            continue;
        }
        if std::env::var_os("CAR_DUMP").is_some() {
            let s = &car[d..(d + 80).min(car.len())];
            println!("   {}", s.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "));
        }
        let px = match car_pixels(&car[d..(d + data_len).min(car.len())], w, ht) {
            Ok(px) => px,
            Err(err) => {
                println!("car {name}: {w}x{ht} 読めない ({err})");
                continue;
            }
        };
        let stem = name.trim_end_matches(".png");
        let f = out.join(format!("car_{stem}_{w}x{ht}@{}.png", scale / 100));
        write_png_bgra(&f, &px, w, ht)?;
        println!("{} ", f.display());
        n += 1;
    }
    println!("Assets.car: {n} 枚");
    Ok(())
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// レンディションのデータからBGRAの画素 (乗算済みの α、1行 = 幅×4) を取り出す。
/// 'MLEC' / 4フラグ / 8圧縮の種類 / 12帯の数 / 16から帯が続く。
/// 帯: 'KCBC' / 0 / 0 / 行数 / 長さ / LZFSEの中身。展開した行は16バイトに切り上げた幅で並ぶ。
/// 圧縮の種類11 (deepmap2) は 'dmp2' の見出しの後にLZFSEの中身があり、展開したものをdmp2.rawに書く (形を調べるため)。
fn car_pixels(d: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    let rd32 = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
    if &d[..4] != b"MLEC" {
        return Err(format!("知らない形 {:?}", String::from_utf8_lossy(&d[..4])));
    }
    let kind = rd32(8);
    let row = (w * 4) as usize;
    let mut px = Vec::with_capacity(row * h as usize);
    if kind == 11 {
        return deepmap2(&d[16..], w, h);
    }
    if kind != 4 {
        return Err(format!("圧縮の種類 {kind} は読めない"));
    }
    let mut p = 16;
    while p + 20 <= d.len() && &d[p..p + 4] == b"KCBC" {
        let rows = rd32(p + 12) as usize;
        let len = rd32(p + 16) as usize;
        let body = &d[p + 20..(p + 20 + len).min(d.len())];
        let raw = lzfse(body)?;
        let stride = if rows > 0 { raw.len() / rows } else { row };
        for r in 0..rows {
            let s = r * stride;
            if s + row <= raw.len() {
                px.extend_from_slice(&raw[s..s + row]);
            }
        }
        p += 20 + len;
    }
    if px.len() < row * h as usize {
        return Err(format!("行が足りない {} / {}", px.len() / row, h));
    }
    Ok(px)
}

/// Appleのdeepmap2 (Assets.carの圧縮の種類11) を読み、乗算済みのBGRAにする。
/// 読み方はcarfile-go (MIT License, Copyright (c) 2026 devcxm) のcodec/deepmap2に倣った。
///   0版 (1) / 4符号化 / 8長さ (u64) / 16 'dmp2' / 20方式 / 21版 / 23画素の形 / 24幅 (u16) / 26高さ (u16)
///   28最初の塊の長さ / 32からLZFSEの塊。2つ目からは塊の前に長さ (u32) が付く
/// 方式2 (既定) だけ読む。展開した塊: α の面 / 行ごとの予測の種類 / 差分の上位バイトの面 / 下位バイトの面。
/// 差分は (上位 << 8 | 下位) を1ずらした値で、最下位のビットが符号。色はYCoCg。
fn deepmap2(d: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    if d.len() < 32 || &d[16..20] != b"dmp2" {
        return Err("dmp2の見出しが無い".into());
    }
    let method = d[20];
    let format = d[23];
    let width = u16::from_le_bytes([d[24], d[25]]) as usize;
    let height = u16::from_le_bytes([d[26], d[27]]) as usize;
    if method != 2 || format != 4 || width != w as usize || height != h as usize {
        return Err(format!("dmp2の方式 {method}・形 {format}・{width}x{height} は読めない"));
    }
    let mut out = Vec::with_capacity(width * height * 4);
    let mut len = u32::from_le_bytes(d[28..32].try_into().unwrap()) as usize;
    let mut rest = &d[32..];
    let mut rows_total = 0;
    loop {
        if len == 0 || len > rest.len() {
            break;
        }
        let raw = lzfse(&rest[..len])?;
        // 1行 = α (幅) + 予測の種類 (1) + 差分3成分 × 2面
        let per_row = width + 1 + 2 * 3 * width;
        let rows = raw.len() / per_row;
        out.extend(deepmap2_rows(&raw, width, rows)?);
        rows_total += rows;
        rest = &rest[len..];
        if rest.len() < 4 || rows_total >= height {
            break;
        }
        len = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
        rest = &rest[4..];
    }
    if rows_total < height {
        return Err(format!("dmp2の行が足りない {rows_total} / {height}"));
    }
    Ok(out)
}

/// deepmap2の1つの塊 (rows行) を、乗算済みのBGRAにする。
fn deepmap2_rows(src: &[u8], width: usize, rows: usize) -> Result<Vec<u8>, String> {
    let n = width * rows;
    let need = n + rows + 2 * 3 * n;
    if src.len() < need {
        return Err(format!("dmp2の塊が短い {} / {need}", src.len()));
    }
    let alpha = &src[..n];
    let preds = &src[n..n + rows];
    let hi = &src[n + rows..n + rows + 3 * n];
    let lo = &src[n + rows + 3 * n..need];
    let mut prev = vec![0i16; width * 3];
    let mut cur = vec![0i16; width * 3];
    let mut px = vec![0u8; n * 4];
    for r in 0..rows {
        for c in 0..width {
            for k in 0..3 {
                let i = (r * width + c) * 3 + k;
                let enc = (lo[i] as u16) | ((hi[i] as u16) << 8);
                let v = (enc >> 1) as i16;
                cur[c * 3 + k] = if enc & 1 != 0 { v.wrapping_neg() } else { v };
            }
        }
        unpredict_row(&mut cur, &prev, preds[r]);
        for c in 0..width {
            let s = c * 3;
            let y = cur[s] as i32;
            let co = ((cur[s + 1] as u16) << 1) as i16 as i32;
            let cg = ((cur[s + 2] as u16) << 1) as i16 as i32;
            // Rustの整数の割り算も0の方へ切り捨てる (Goと同じ)
            let t = (y - cg / 2) as i16 as i32;
            let g = (t + cg) as i16 as i32;
            let b = (t - co / 2) as i16 as i32;
            let red = (b + co) as i16 as i32;
            let a = alpha[r * width + c] as u32;
            // 乗算済みにする (WICのPBGRAに渡すため)
            let pm = |v: i32| ((v.clamp(0, 255) as u32 * a + 127) / 255) as u8;
            let o = (r * width + c) * 4;
            px[o] = pm(red);
            px[o + 1] = pm(g);
            px[o + 2] = pm(b);
            px[o + 3] = a as u8;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    Ok(px)
}

/// deepmap2の行の予測を戻す。0無し、1左と上の良い方 (Yの傾きで選ぶ)、2左、3上、4左と上の平均。
fn unpredict_row(row: &mut [i16], prev: &[i16], kind: u8) {
    match kind {
        1 => {
            for k in 0..3 {
                row[k] = row[k].wrapping_add(prev[k]);
            }
            let mut i = 3;
            while i < row.len() {
                let (left, up, upleft) = (row[i - 3] as i32, prev[i] as i32, prev[i - 3] as i32);
                let use_up = (up - upleft).abs() > (left - upleft).abs();
                for k in 0..3 {
                    let p = if use_up { prev[i + k] } else { row[i - 3 + k] };
                    row[i + k] = row[i + k].wrapping_add(p);
                }
                i += 3;
            }
        }
        2 => {
            for i in 3..row.len() {
                row[i] = row[i].wrapping_add(row[i - 3]);
            }
        }
        3 => {
            for i in 0..row.len() {
                row[i] = row[i].wrapping_add(prev[i]);
            }
        }
        4 => {
            for k in 0..3 {
                row[k] = row[k].wrapping_add(prev[k]);
            }
            for i in 3..row.len() {
                let mut sum = row[i - 3] as i32 + prev[i] as i32 + 1;
                if sum < 0 {
                    sum += 1;
                }
                row[i] = row[i].wrapping_add((sum >> 1) as i16);
            }
        }
        _ => {}
    }
}

/// LZFSEを展開する。終わりの印 'bvx$' が無ければ足す。
fn lzfse(body: &[u8]) -> Result<Vec<u8>, String> {
    let mut src = body.to_vec();
    if !src.ends_with(b"bvx$") {
        src.extend_from_slice(b"bvx$");
    }
    let mut out = Vec::new();
    lzfse_rust::decode_bytes(&src, &mut out).map_err(|x| format!("LZFSE: {x:?}"))?;
    Ok(out)
}

/// 乗算済みBGRAの画素をPNGに書く。
fn write_png_bgra(path: &Path, px: &[u8], w: u32, h: u32) -> R {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(e)?;
        let bmp = wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, &px[..(w * h * 4) as usize]).map_err(e)?;
        std::fs::write(path, encode_png(&wic, &bmp)?).map_err(e)
    }
}

/// 調べる用: llvm-objdumpのx86-64の逆アセンブル (--no-show-raw-insn) から、
/// rip相対で [lo, hi) のアドレスを指す命令を探す。命令の後ろに指す先を足して出す。
///   asm-refs <逆アセンブル> <lo (16進)> <hi (16進)>
fn asm_refs(args: &[String]) -> R {
    let text = std::fs::read_to_string(args.first().ok_or("逆アセンブルのファイル")?).map_err(e)?;
    let hex = |s: &str| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok();
    let lo = args.get(1).and_then(|s| hex(s)).ok_or("lo")?;
    let hi = args.get(2).and_then(|s| hex(s)).ok_or("hi")?;
    let lines: Vec<&str> = text.lines().collect();
    let addr_of = |l: &str| l.split_once(':').and_then(|(a, _)| hex(a.trim()));
    for (i, l) in lines.iter().enumerate() {
        let Some(p) = l.find("(%rip)") else { continue };
        let before = &l[..p];
        let start = before.rfind(|c: char| c == '\t' || c == ' ' || c == ',').map(|k| k + 1).unwrap_or(0);
        let disp = &before[start..];
        let (neg, d) = match disp.strip_prefix('-') {
            Some(d) => (true, d),
            None => (false, disp),
        };
        let Some(d) = hex(d) else { continue };
        let Some(next) = lines.get(i + 1).and_then(|n| addr_of(n)) else { continue };
        let t = if neg { next.wrapping_sub(d) } else { next.wrapping_add(d) };
        if t >= lo && t < hi {
            println!("{l}\t# {t:#x}");
        }
    }
    Ok(())
}

/// 調べる用: 逆アセンブルの [from, to) を出し、rip相対の先が __TEXTの中なら、そこの値 (f64・f32・u64) を足す。
///   asm-dump <逆アセンブル> <Mach-O> <そのCPUの部分の先頭 (10進)> <from (16進)> <to (16進)>
/// __TEXTはvmaddr 0x100000000が部分の先頭に当たる (x86-64の部分で確かめた)。
fn asm_dump(args: &[String]) -> R {
    let text = std::fs::read_to_string(args.first().ok_or("逆アセンブル")?).map_err(e)?;
    let bin = std::fs::read(args.get(1).ok_or("Mach-O")?).map_err(e)?;
    let slice: u64 = args.get(2).and_then(|s| s.parse().ok()).ok_or("部分の先頭")?;
    let hex = |s: &str| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok();
    let from = args.get(3).and_then(|s| hex(s)).ok_or("from")?;
    let to = args.get(4).and_then(|s| hex(s)).ok_or("to")?;
    let lines: Vec<&str> = text.lines().collect();
    let addr_of = |l: &str| l.split_once(':').and_then(|(a, _)| hex(a.trim()));
    for (i, l) in lines.iter().enumerate() {
        let Some(a) = addr_of(l) else { continue };
        if a < from || a >= to {
            continue;
        }
        let mut note = String::new();
        if let Some(p) = l.find("(%rip)") {
            let before = &l[..p];
            let start = before.rfind(|c: char| c == '\t' || c == ' ' || c == ',').map(|k| k + 1).unwrap_or(0);
            let disp = &before[start..];
            let (neg, d) = match disp.strip_prefix('-') {
                Some(d) => (true, d),
                None => (false, disp),
            };
            if let (Some(d), Some(next)) = (hex(d), lines.get(i + 1).and_then(|n| addr_of(n))) {
                let t = if neg { next.wrapping_sub(d) } else { next.wrapping_add(d) };
                note = format!("\t# {t:#x}");
                if (0x100000000..0x100000000 + 0x700000).contains(&t) {
                    let off = (slice + t - 0x100000000) as usize;
                    if off + 16 <= bin.len() {
                        let b = &bin[off..off + 16];
                        let f64v = f64::from_le_bytes(b[..8].try_into().unwrap());
                        let f64w = f64::from_le_bytes(b[8..16].try_into().unwrap());
                        let f32v = f32::from_le_bytes(b[..4].try_into().unwrap());
                        note += &format!(" f64={f64v} [{f64w}] f32={f32v} u64={:#x}", u64::from_le_bytes(b[..8].try_into().unwrap()));
                    }
                }
            }
        }
        println!("{l}{note}");
    }
    Ok(())
}

/// 調べる用: 逆アセンブル全体のrip相対の先に注釈を付けて書き出す。
///   asm-annot <逆アセンブル> <Mach-O> <x86-64の部分の先頭 (10進)> <出力>
/// 先が __objc_selrefsならセレクタ名、__cstringなら文字列、__const・__literalならf64の値を付ける。
/// Mach-Oの節はLC_SEGMENT_64から読む。selrefsの中身はchained fixupsで、下位36bitがvmaddrの0x100000000からのずれ。
fn asm_annot(args: &[String]) -> R {
    let text = std::fs::read_to_string(args.first().ok_or("逆アセンブル")?).map_err(e)?;
    let bin = std::fs::read(args.get(1).ok_or("Mach-O")?).map_err(e)?;
    let slice: usize = args.get(2).and_then(|s| s.parse().ok()).ok_or("部分の先頭")?;
    let out = args.get(3).ok_or("出力")?;
    let m = &bin[slice..];
    let u32_at = |o: usize| u32::from_le_bytes(m[o..o + 4].try_into().unwrap());
    let u64_at = |o: usize| u64::from_le_bytes(m[o..o + 8].try_into().unwrap());
    // 節: (名前, vmaddr, 大きさ, ファイルでの位置)
    let mut secs: Vec<(String, u64, u64, usize)> = Vec::new();
    let ncmds = u32_at(16) as usize;
    let mut o = 32;
    for _ in 0..ncmds {
        let (cmd, size) = (u32_at(o), u32_at(o + 4) as usize);
        if cmd == 0x19 {
            let nsect = u32_at(o + 64) as usize;
            for k in 0..nsect {
                let s = o + 72 + k * 80;
                let name = String::from_utf8_lossy(&m[s..s + 16]).trim_end_matches('\0').to_string();
                secs.push((name, u64_at(s + 32), u64_at(s + 40), u32_at(s + 48) as usize));
            }
        }
        o += size;
    }
    let sec_of = |a: u64| secs.iter().find(|s| a >= s.1 && a < s.1 + s.2);
    let off_of = |a: u64| sec_of(a).map(|s| s.3 + (a - s.1) as usize);
    let cstr = |off: usize| {
        let end = m[off..].iter().position(|&b| b == 0).unwrap_or(0).min(120);
        String::from_utf8_lossy(&m[off..off + end]).to_string()
    };
    let hex = |s: &str| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok();
    let lines: Vec<&str> = text.lines().collect();
    let addr_of = |l: &str| l.split_once(':').and_then(|(a, _)| hex(a.trim()));
    let mut w = String::with_capacity(text.len() + text.len() / 4);
    for (i, l) in lines.iter().enumerate() {
        w.push_str(l);
        if let Some(p) = l.find("(%rip)") {
            let before = &l[..p];
            let start = before.rfind(|c: char| c == '\t' || c == ' ' || c == ',').map(|k| k + 1).unwrap_or(0);
            let disp = &before[start..];
            let (neg, d) = match disp.strip_prefix('-') {
                Some(d) => (true, d),
                None => (false, disp),
            };
            if let (Some(d), Some(next)) = (hex(d), lines.get(i + 1).and_then(|n| addr_of(n))) {
                let t = if neg { next.wrapping_sub(d) } else { next.wrapping_add(d) };
                if let (Some(s), Some(off)) = (sec_of(t), off_of(t)) {
                    let note = match s.0.as_str() {
                        "__objc_selrefs" => {
                            let tgt = u64_at(off) & 0xf_ffff_ffff;
                            off_of(0x100000000 + tgt).map(|x| format!("sel {}", cstr(x))).unwrap_or_default()
                        }
                        "__cstring" | "__objc_methname" | "__objc_classname" => format!("str \"{}\"", cstr(off)),
                        "__const" | "__literal8" | "__literal16" | "__literal4" => {
                            let a = f64::from_le_bytes(m[off..off + 8].try_into().unwrap());
                            let b = f64::from_le_bytes(m[off + 8..off + 16].try_into().unwrap());
                            let f = f32::from_le_bytes(m[off..off + 4].try_into().unwrap());
                            let fmt = |v: f64| if v.is_finite() && (v == 0.0 || (v.abs() > 1e-6 && v.abs() < 1e9)) { format!("{v}") } else { "-".into() };
                            format!("f64 {} [{}] f32 {}", fmt(a), fmt(b), fmt(f as f64))
                        }
                        n => n.to_string(),
                    };
                    w.push_str("\t# ");
                    w.push_str(&note);
                }
            }
        }
        w.push('\n');
    }
    std::fs::write(out, w).map_err(e)?;
    println!("{out}");
    Ok(())
}

/// PNGを読んで (幅, 高さ, BGRAの画素) を返す。
fn read_bgra(path: &str) -> Result<(u32, u32, Vec<u8>), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(e)?;
        let bmp = load_png(&wic, Path::new(path))?;
        let (mut w, mut h) = (0u32, 0u32);
        bmp.GetSize(&mut w, &mut h).map_err(e)?;
        let mut px = vec![0u8; (w * h * 4) as usize];
        bmp.CopyPixels(std::ptr::null(), w * 4, &mut px).map_err(e)?;
        Ok((w, h, px))
    }
}

/// 画面の写真を測る道具 (Mac版と見比べる用)。
///   crop <png> <x> <y> <w> <h> <出力> [倍率]   切り出して拡大 (最近傍)
///   pix <png> <x,y>...                        その点の色 (#rrggbb)
///   hline <png> <y> <x0> <x1>                 横一列の色の変わり目
///   vline <png> <x> <y0> <y1>                 縦一列の色の変わり目
fn px_tool(cmd: &str, args: &[String]) -> R {
    let a = |i: usize| args.get(i).cloned().ok_or_else(|| format!("引数 {i} が足りない"));
    let n = |i: usize| -> Result<i64, String> { a(i)?.parse::<i64>().map_err(e) };
    let (w, h, px) = read_bgra(&a(0)?)?;
    let at = |x: i64, y: i64| -> u32 {
        let (x, y) = (x.clamp(0, w as i64 - 1) as u32, y.clamp(0, h as i64 - 1) as u32);
        let o = ((y * w + x) * 4) as usize;
        (px[o + 2] as u32) << 16 | (px[o + 1] as u32) << 8 | px[o] as u32
    };
    match cmd {
        "crop" => {
            let (x0, y0, cw, ch) = (n(1)?, n(2)?, n(3)?, n(4)?);
            let out = a(5)?;
            let z = args.get(6).and_then(|s| s.parse::<i64>().ok()).unwrap_or(1).max(1);
            let (ow, oh) = ((cw * z) as u32, (ch * z) as u32);
            let mut o = vec![0u8; (ow * oh * 4) as usize];
            for y in 0..oh as i64 {
                for x in 0..ow as i64 {
                    let c = at(x0 + x / z, y0 + y / z);
                    let i = ((y as u32 * ow + x as u32) * 4) as usize;
                    o[i] = c as u8;
                    o[i + 1] = (c >> 8) as u8;
                    o[i + 2] = (c >> 16) as u8;
                    o[i + 3] = 255;
                }
            }
            write_png_bgra(Path::new(&out), &o, ow, oh)?;
            println!("{out} {ow}x{oh}");
        }
        "pix" => {
            for p in &args[1..] {
                let (x, y) = p.split_once(',').ok_or("x,y")?;
                let (x, y) = (x.parse::<i64>().map_err(e)?, y.parse::<i64>().map_err(e)?);
                println!("{x},{y} #{:06x}", at(x, y));
            }
        }
        "hline" | "vline" => {
            let (fixed, s0, s1) = (n(1)?, n(2)?, n(3)?);
            let get = |t: i64| if cmd == "hline" { at(t, fixed) } else { at(fixed, t) };
            let mut start = s0;
            let mut cur = get(s0);
            for t in s0 + 1..=s1 + 1 {
                let c = if t > s1 { u32::MAX } else { get(t) };
                if c != cur {
                    println!("{start}..{} ({}) #{:06x}", t - 1, t - start, cur);
                    start = t;
                    cur = c;
                }
            }
        }
        _ => return Err("crop / pix / hline / vline".into()),
    }
    Ok(())
}

fn bmp_to_png(p: &Path) -> R {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(e)?;
        let dec = wic
            .CreateDecoderFromFilename(&HSTRING::from(p.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .map_err(e)?;
        let fr = dec.GetFrame(0).map_err(e)?;
        let bmp = wic.CreateBitmapFromSource(&fr, WICBitmapCacheOnLoad).map_err(e)?;
        let png = encode_png(&wic, &bmp)?;
        let out = p.with_extension("png");
        std::fs::write(&out, png).map_err(e)?;
        println!("{}", out.display());
    }
    Ok(())
}

// ------------------------------------------------------------------ 配置と一式

fn copy(from: &Path, to: &Path) -> R {
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(e)?;
    }
    std::fs::copy(from, to).map(|_| ()).map_err(|x| format!("{} → {}: {x}", from.display(), to.display()))
}

/// 使用中のDLLは上書きできないので、名前を変えて退けてから置く。
fn put_dll(from: &Path, to: &Path) -> R {
    if to.exists() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        std::fs::rename(to, to.with_extension(format!("dll.old-{stamp}"))).map_err(e)?;
    }
    if let Some(dir) = to.parent() {
        for ent in std::fs::read_dir(dir).map_err(e)?.flatten() {
            if ent.file_name().to_string_lossy().contains(".old-") {
                let _ = std::fs::remove_file(ent.path());
            }
        }
    }
    copy(from, to)
}

fn reg_set(path: &str, name: Option<&str>, value: &str) -> R {
    unsafe {
        let mut key = HKEY::default();
        RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), 0, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None)
            .ok()
            .map_err(e)?;
        let v: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
        let bytes = std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2);
        let n = name.map(HSTRING::from);
        let r = RegSetValueExW(key, n.as_ref().map(|n| PCWSTR(n.as_ptr())).unwrap_or(PCWSTR::null()), 0, REG_SZ, Some(bytes));
        let _ = RegCloseKey(key);
        r.ok().map_err(e)
    }
}

fn deploy_dev() -> R {
    let r = root();
    let dst = r.join("dist/tuinazookey.dll");
    put_dll(&r.join("target/release/tuinazookey.dll"), &dst)?;
    put_dll(&r.join("target/release/tuinazookey-host.exe"), &r.join("dist/tuinazookey-host.exe"))?;
    put_dll(&r.join("target/release/tuinazookey-voice.exe"), &r.join("dist/tuinazookey-voice.exe"))?;
    let key = format!(r"Software\Classes\CLSID\{CLSID}\InprocServer32");
    reg_set(&key, None, &plain(&dst))?;
    reg_set(&key, Some("ThreadingModel"), "Apartment")?;
    println!("deployed {}", plain(&dst));
    Ok(())
}

/// つなぐDLL (tuinazookey_arm64x.dll) を作る。中身の無いARM64XのDLLで、ARMのアプリから呼ばれたら
/// tuinazookey_arm64.dll、x64のアプリから呼ばれたら tuinazookey.dll の同じ名前の関数へつなぐ。
/// 作り方は https://learn.microsoft.com/windows/arm/arm64x-build の pure forwarder のとおり。
fn arm64x_bridge(work: &Path, out: &Path) -> R {
    const EXPORTS: [&str; 9] = [
        "DllCanUnloadNow",
        "DllGetClassObject",
        "DllRegisterServer",
        "DllUnregisterServer",
        "TzkActivateOnCurrentThread",
        "TzkTestKey",
        "TzkTestKeyDownOnly",
        "TzkTestSetting",
        "TzkVersionString",
    ];
    std::fs::create_dir_all(work).map_err(e)?;
    let run = |tool: &str, args: &[String]| -> R {
        let t = cc::windows_registry::find_tool("aarch64-pc-windows-msvc", tool)
            .ok_or("ARM64のビルドツールがない。Visual Studio Build Toolsの「MSVC ARM64/ARM64EC ビルドツール」を入れる")?;
        let o = t.to_command().args(args).current_dir(plain(work)).output().map_err(e)?;
        if !o.status.success() {
            return Err(format!("{tool} が失敗した: {}", String::from_utf8_lossy(&o.stdout)));
        }
        Ok(())
    };
    let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    std::fs::write(work.join("empty.cpp"), "").map_err(e)?;
    run("cl.exe", &a(&["/nologo", "/c", "/Foempty_arm64.obj", "empty.cpp"]))?;
    run("cl.exe", &a(&["/nologo", "/c", "/arm64EC", "/Foempty_x64.obj", "empty.cpp"]))?;
    for (arch, dll) in [("arm64", "tuinazookey_arm64"), ("x64", "tuinazookey")] {
        let def: String = EXPORTS.iter().map(|f| format!("    {f} = {dll}.{f}\n")).collect();
        std::fs::write(work.join(format!("{arch}.def")), format!("EXPORTS\n{def}")).map_err(e)?;
        run("link.exe", &a(&["/lib", "/nologo", &format!("/machine:{arch}"), &format!("/def:{arch}.def"), &format!("/out:{arch}.lib")]))?;
    }
    run(
        "link.exe",
        &a(&[
            "/nologo",
            "/dll",
            "/noentry",
            "/Brepro",
            "/machine:arm64x",
            "/defArm64Native:arm64.def",
            "/def:x64.def",
            "empty_arm64.obj",
            "empty_x64.obj",
            &format!("/out:{}", tzk_install::DLL_ARM64X),
            "arm64.lib",
            "x64.lib",
        ]),
    )?;
    copy(&work.join(tzk_install::DLL_ARM64X), out)
}

fn package() -> R {
    let r = root();
    let top = r.clone();
    let out = r.join("dist/package");
    // 配る物にビルドしたPCのパス (ユーザー名) を残さない
    let home = std::env::var("USERPROFILE").map_err(e)?;
    // Cのランタイムは中に入れる。Visual C++の再頒布パッケージが無いPCでは、外のDLL (msvcp140.dllなど) を探して起動できない
    let remap = format!("--remap-path-prefix={}=src\u{1f}--remap-path-prefix={home}=home\u{1f}-Ctarget-feature=+crt-static", plain(&r));
    // 配る物は必ずここで作り直す (前は作り置きを写していたので、32bitのDLLだけ古いアイコンのまま配られた)
    for args in [
        &["build", "--release", "-p", "tzk-tsf", "-p", "tzk-voice", "-p", "tuinazookey-setup"][..],
        &["build", "--release", "-p", "tzk-tsf", "--target", "i686-pc-windows-msvc"][..],
        // ARMのPCのアプリに読み込ませるDLL (rustup target add aarch64-pc-windows-msvc が要る)
        &["build", "--release", "-p", "tzk-tsf", "--lib", "--target", "aarch64-pc-windows-msvc"][..],
    ] {
        let st = std::process::Command::new("cargo")
            .args(args)
            .env("CARGO_TARGET_DIR", plain(&r.join("target")))
            .env("CARGO_ENCODED_RUSTFLAGS", &remap)
            .current_dir(plain(&r))
            .status()
            .map_err(e)?;
        if !st.success() {
            return Err(format!("cargo {} が失敗した", args.join(" ")));
        }
    }
    if out.exists() {
        std::fs::remove_dir_all(&out).map_err(e)?;
    }
    copy(&r.join("target/release/tuinazookey.dll"), &out.join("tuinazookey.dll"))?;
    copy(&r.join("target/i686-pc-windows-msvc/release/tuinazookey.dll"), &out.join("x86/tuinazookey.dll"))?;
    copy(&r.join("target/aarch64-pc-windows-msvc/release/tuinazookey.dll"), &out.join("tuinazookey_arm64.dll"))?;
    arm64x_bridge(&r.join("target/arm64x"), &out.join(tzk_install::DLL_ARM64X))?;
    copy(&r.join("target/release/tuinazookey-setup.exe"), &out.join("tuinazookey-setup.exe"))?;
    copy(&r.join("target/release/tuinazookey-update.exe"), &out.join("tuinazookey-update.exe"))?;
    copy(&r.join("target/release/tuinazookey-host.exe"), &out.join("tuinazookey-host.exe"))?;
    copy(&r.join("target/release/tuinazookey-voice.exe"), &out.join("tuinazookey-voice.exe"))?;
    for f in ["kkc_lex_clean.bin", "kkc_variants_clean.tsv", "shuntelligence-open-S9.bin", "shuntelligence-open-XS6.bin", "voice/voice_e3.bin", "voice/voice_xs3l0.bin", "LICENSE.txt"] {
        copy(&top.join("assets").join(f), &out.join("assets").join(f))?;
    }
    copy(&r.join("crates/voice/data/LICENSE-voice.txt"), &out.join("assets/voice/LICENSE.txt"))?;
    copy(&top.join("assets/zenz/ggml-model-Q5_K_M.gguf"), &out.join("assets/zenz/ggml-model-Q5_K_M.gguf"))?;
    for ent in std::fs::read_dir(top.join("data")).map_err(e)?.flatten() {
        let name = ent.file_name().to_string_lossy().to_string();
        if name != "tuinazookey_kanjivg.tsv" && name != "fonts" {
            copy(&ent.path(), &out.join("data").join(&name))?;
        }
    }
    // 書き初めの筆のフォントと、それぞれの許諾
    for f in ["YuJishi-Regular.ttf", "OFL-YuJishi.txt", "YujiSyuku-Regular.ttf", "OFL-YujiSyuku.txt", "kouzan-mouhitsu.ttf", "kouzan-mouhitsu-license.txt"] {
        copy(&top.join("data/fonts").join(f), &out.join("data/fonts").join(f))?;
    }
    copy(&r.join("MANUAL.md"), &out.join("MANUAL.md"))?;
    copy(&r.join("crates/tsf/data/NOTICE.txt"), &out.join("NOTICE-KanjiVG.txt"))?;
    copy(&r.join("crates/tsf/data/NOTICE-dictionaries.txt"), &out.join("NOTICE-dictionaries.txt"))?;
    copy(&r.join("crates/tsf/data/NOTICE-third-party.txt"), &out.join("NOTICE-third-party.txt"))?;
    copy(&r.join("crates/tsf/data/NOTICE-gousei.txt"), &out.join("NOTICE-gousei.txt"))?;
    copy(&r.join("NOTICE.md"), &out.join("NOTICE.md"))?;
    copy(&r.join("crates/kkc/engine/LICENSE"), &out.join("LICENSE-shuntelligence-engine.txt"))?;
    copy(&r.join("crates/zenz/llama.cpp/LICENSE"), &out.join("LICENSE-llama.cpp.txt"))?;
    // Windows版のMIT。NOTICE.mdが参照する (MITは写しに著作権表示と許諾文を含める事を求める)
    copy(&r.join("LICENSE"), &out.join("LICENSE"))?;
    let user = std::path::Path::new(&home).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut total = 0u64;
    let mut stack = vec![out.clone()];
    while let Some(d) = stack.pop() {
        for ent in std::fs::read_dir(&d).map_err(e)?.flatten() {
            let m = ent.metadata().map_err(e)?;
            if m.is_dir() {
                stack.push(ent.path());
            } else {
                let name = ent.file_name().to_string_lossy().to_lowercase();
                if name.ends_with(".dll") || name.ends_with(".exe") {
                    let b = std::fs::read(ent.path()).map_err(e)?.to_ascii_lowercase();
                    let wide: Vec<u8> = user.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
                    if !user.is_empty() && (b.windows(user.len()).any(|w| w == user.as_bytes()) || b.windows(wide.len()).any(|w| w == wide)) {
                        return Err(format!("{} にユーザー名が残っている", plain(&ent.path())));
                    }
                    if let Some(d) = [&b"msvcp140"[..], b"vcruntime140", b"api-ms-win-crt-"].iter().find(|d| b.windows(d.len()).any(|w| w == **d)) {
                        return Err(format!("{} が {}*.dll を外に求めている", plain(&ent.path()), String::from_utf8_lossy(d)));
                    }
                }
                total += m.len();
            }
        }
    }
    println!("package {} ({:.1} MB)", plain(&out), total as f64 / 1048576.0);
    Ok(())
}

/// 取得の道具を試す: URLの中身を取って、行数と先頭を出す。
fn geturl(args: &[String]) -> R {
    let url = args.first().ok_or("URLを指定する")?;
    let t = tzk_install::net::get_text(url)?;
    println!("{} バイト, {} 行", t.len(), t.lines().count());
    for l in t.lines().take(4) {
        println!("{l}");
    }
    Ok(())
}

/// 更新の表 (latest.tsv) と、配布物を平らに並べたフォルダ (dist/upload) を作る。
/// 説明の文は引数のファイルから読む (Markdownの見出しと行頭の記号は落とす)。
/// 更新の表 (latest.tsv) を作る。
///
/// 1つ目: 説明の文。2つ目: 配布のzip (人が入れる物。更新もこれを落とす)。
fn manifest(args: &[String]) -> R {
    use tzk_install::hash::sha256_file;
    use tzk_install::manifest::{Entry, Manifest};
    let r = root();
    let pkg = r.join("dist/package");
    if !pkg.is_dir() {
        return Err("先に package を実行してください".into());
    }
    let ver = env!("CARGO_PKG_VERSION");
    let base = format!("https://github.com/shuntilettuce/TuinazooKey-for-Win/releases/download/v{ver}-win");
    let page = format!("https://github.com/shuntilettuce/TuinazooKey-for-Win/releases/tag/v{ver}-win");
    let mut notes = Vec::new();
    if let Some(p) = args.first() {
        let body = std::fs::read_to_string(p).map_err(e)?;
        for line in body.trim_start_matches('\u{feff}').lines() {
            // 隠した変更の段落 (更新の確認で出す方) から先は表の注記に入れない
            if line.trim_start().starts_with("<!--") {
                break;
            }
            let l = line.trim_start_matches('#').trim();
            let l = l.trim_start_matches('-').trim();
            if l.is_empty() || l.starts_with("##") {
                continue;
            }
            notes.push(l.chars().take(110).collect::<String>());
            if notes.len() >= 4 {
                break;
            }
        }
    }
    let zip_path = args.get(1).map(PathBuf::from).ok_or("配布のzipを指定してください (先に package と zip を作る)")?;
    if !zip_path.exists() {
        return Err(format!("{} がありません", zip_path.display()));
    }
    let zip_name = zip_path.file_name().map(|n| n.to_string_lossy().to_string()).ok_or("zipの名前が読めません")?;
    let zip_size = std::fs::metadata(&zip_path).map_err(e)?.len();
    let zip_sha = sha256_file(&zip_path);

    // いまの一式
    let mut files: Vec<Entry> = Vec::new();
    let mut stack = vec![String::new()];
    while let Some(rel) = stack.pop() {
        let dir = if rel.is_empty() { pkg.clone() } else { pkg.join(&rel) };
        for ent in std::fs::read_dir(&dir).map_err(e)?.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            let path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            if name == "latest.tsv" || name == "latest-notes.txt" {
                continue;
            }
            let m = ent.metadata().map_err(e)?;
            if m.is_dir() {
                stack.push(path);
                continue;
            }
            files.push(Entry { path, size: m.len(), sha: sha256_file(&ent.path()) });
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));

    // 表は一式のzipを指す。1つ前の版との差分だと、版を飛ばした人は足りないファイルが出て更新できない (0.2.3までそうだった)。
    // zipの中が表と同じ並びか (全部入っているか) も見る
    let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32/tar.exe");
    let list = std::process::Command::new(&tar).arg("-tf").arg(&zip_path).output().map_err(e)?;
    let inside: std::collections::HashSet<String> = String::from_utf8_lossy(&list.stdout).lines().map(|l| l.trim().replace('\\', "/")).collect();
    if let Some(f) = files.iter().find(|f| !inside.contains(&f.path)) {
        return Err(format!("配布のzipに {} がありません。packageの後でzipを作り直してください", f.path));
    }
    let upload = r.join("dist/upload");
    if upload.exists() {
        std::fs::remove_dir_all(&upload).map_err(e)?;
    }
    std::fs::create_dir_all(&upload).map_err(e)?;
    let total: u64 = files.iter().map(|f| f.size).sum();
    let m = Manifest { version: ver.to_string(), base, page, notes, zip: Some(zip_name), zip_size, zip_sha, files };
    let body = m.write();
    std::fs::write(upload.join("latest.tsv"), &body).map_err(e)?;
    // アプリの更新は、この表を頼りにzipから変わったファイルだけを取る。使えない組み合わせのまま出さない
    tzk_install::partial::check_release(&zip_path, &upload.join("latest.tsv"))?;
    println!("manifest v{ver}: {} files, {:.1} MB / full zip {:.1} MB", m.files.len(), total as f64 / 1048576.0, zip_size as f64 / 1048576.0);
    println!("upload {}", plain(&upload));
    Ok(())
}

// ------------------------------------------------------------------ 試験

/// 試験のアプリ (C#: 本物のWPFの入力欄で試すため) を、harness.csが新しければ .NET Frameworkのcscで作り直す。
fn build_harness(tests: &Path) -> R {
    let src = tests.join("harness.cs");
    let exe = tests.join("harness.exe");
    let newer = |a: &Path, b: &Path| -> bool {
        let t = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        match (t(a), t(b)) {
            (Some(x), Some(y)) => x > y,
            _ => true,
        }
    };
    if !newer(&src, &exe) {
        return Ok(());
    }
    let fw = PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join(r"Microsoft.NET\Framework64\v4.0.30319");
    let wpf = fw.join("WPF");
    let st = std::process::Command::new(fw.join("csc.exe"))
        .arg("-nologo")
        .arg(format!("-out:{}", plain(&exe)))
        .arg("-target:winexe")
        .arg(format!("-r:{}", plain(&wpf.join("PresentationCore.dll"))))
        .arg(format!("-r:{}", plain(&wpf.join("PresentationFramework.dll"))))
        .arg(format!("-r:{}", plain(&wpf.join("WindowsBase.dll"))))
        .arg(format!("-r:{}", plain(&fw.join("System.Xaml.dll"))))
        .arg(plain(&src))
        .status()
        .map_err(e)?;
    if !st.success() {
        return Err("harness.csのビルドに失敗".into());
    }
    println!("built harness.exe");
    Ok(())
}

/// 見えない別のデスクトップで試験のアプリを動かす。使っている人の画面のフォーカスと入力に触れない。
/// 常駐の本体を止める。試験の前に呼ぶ。
fn stop_host() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new("taskkill")
        .args(["/IM", "tuinazookey-host.exe", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    // パイプが閉じるまで少し待つ
    std::thread::sleep(std::time::Duration::from_millis(300));
}

/// Windowsに入っている日本語の合成音声で、文をwav (16kHz・モノラル) にする。
fn speak(text: &str, wav: &Path) -> bool {
    const PS: &str = "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
        $v = $s.GetInstalledVoices() | Where-Object { $_.VoiceInfo.Culture.Name -eq 'ja-JP' } | Select-Object -First 1; if (-not $v) { exit 1 }; \
        $s.SelectVoice($v.VoiceInfo.Name); $f = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, 'Sixteen', 'Mono'); \
        $s.SetOutputToWaveFile($env:TZK_SAY_WAV, $f); $p = New-Object System.Speech.Synthesis.PromptBuilder; foreach ($t in $env:TZK_SAY_TEXT.Split('/')) { $p.AppendText($t); $p.AppendBreak([TimeSpan]::FromSeconds(1.2)) }; \
        $s.Speak($p); $s.Dispose()";
    let ran = std::process::Command::new("powershell").args(["-NoProfile", "-Command", PS]).env("TZK_SAY_WAV", wav).env("TZK_SAY_TEXT", text).status();
    ran.is_ok_and(|s| s.success()) && wav.exists()
}

fn test_ui(args: &[String]) -> R {
    let script = args.first().ok_or("台本を指定する")?;
    let r = root();
    let tests = r.join("tests");
    let script = tests.join(script);
    let out = tests.join(format!("out_{}", script.file_name().unwrap().to_string_lossy()));
    // TZK_HARNESSで、別の種類 (ARM64・32bit) にビルドした試験のアプリを使える
    let harness = std::env::var_os("TZK_HARNESS").map(PathBuf::from);
    if harness.is_none() {
        build_harness(&tests)?;
    }
    // 前の試験の本体を止める。暖まった本体が残ると、前の試験の利用者フォルダを見たまま
    // 新しい試験につながり、辞書を読み直したかを確かめられない。
    // TZK_TEST_USERで台本ごとの利用者フォルダを渡した時は、本体へのパイプも別になるので止めない
    // (普段使いの本体に触らず、いくつかの台本を同時に流せる。起こした本体は流した側で止める)
    let own_user = std::env::var_os("TZK_TEST_USER").map(PathBuf::from);
    match &own_user {
        None => stop_host(),
        // 下で丸ごと作り直すので、一時フォルダの下の「tzk-test-」で始まる所だけを受け付ける
        Some(d) => {
            let ok = d.parent() == Some(std::env::temp_dir().as_path()) && d.file_name().map(|n| n.to_string_lossy().starts_with("tzk-test-")).unwrap_or(false);
            if !ok {
                return Err(format!("TZK_TEST_USERは{}の下のtzk-test-…にする", std::env::temp_dir().display()));
            }
        }
    }
    // 毎回まっさらな利用者フォルダで (設定・学習を前の試験から持ち越さない)
    let user = own_user.unwrap_or_else(|| std::env::temp_dir().join("tzk-test-user"));
    let _ = std::fs::remove_dir_all(&user);
    std::fs::create_dir_all(&user).map_err(e)?;
    let snap = std::env::var("TZK_SNAP_DIR").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir().join("tzk-snap"));
    std::fs::create_dir_all(&snap).map_err(e)?;
    let log = std::env::temp_dir().join("tuinazookey.log");
    let _ = std::fs::remove_file(&log);
    // 「# 声: 文」のある台本は、マイクの代わりに合成した声を聞かせる。「/」で間を置く
    let body = std::fs::read_to_string(&script).map_err(e)?;
    if let Some(text) = body.lines().find_map(|l| l.strip_prefix("# 声: ")) {
        let wav = user.join("voice.wav");
        if !speak(text, &wav) {
            println!("日本語の合成音声がこのWindowsに無いので飛ばす");
            return Ok(());
        }
        std::env::set_var("TZK_VOICE_WAV", &wav);
    }
    std::env::set_var("TZK_USER_DIR", &user);
    std::env::set_var("TZK_SNAP_DIR", &snap);
    std::env::set_var("TZK_DEBUG", "1");
    let cmd = format!(
        "\"{}\" \"{}\" \"{}\" \"{}\"",
        plain(&harness.unwrap_or_else(|| tests.join("harness.exe"))),
        // TZK_DLLで別のDLLを試せる (入れた後のProgram FilesのDLLなど)
        std::env::var("TZK_DLL").unwrap_or_else(|_| plain(&r.join("dist/tuinazookey.dll"))),
        plain(&script),
        plain(&out)
    );
    unsafe {
        // 同時に流しても入力の対象を取り合わないように、デスクトップは1回ごとに分ける
        let desk_text = format!("tuinazookey-test-{}", std::process::id());
        let name = HSTRING::from(desk_text.as_str());
        let desk = CreateDesktopW(&name, PCWSTR::null(), None, DESKTOP_CONTROL_FLAGS(0), 0x01FF, None).map_err(e)?;
        let mut desk_name: Vec<u16> = desk_text.encode_utf16().chain(Some(0)).collect();
        // GitHubの試験機では、作ったデスクトップの上で入力方式を選べないことがある。人が使っていないPCなので、
        // その時だけ普通のデスクトップで動かす (手元のPCでは、頼まれても普通のデスクトップには出さない)
        let shown = std::env::var_os("GITHUB_ACTIONS").is_some() && std::env::var("TZK_DESKTOP").is_ok_and(|v| v == "default");
        let si = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as u32,
            lpDesktop: if shown { PWSTR::null() } else { PWSTR(desk_name.as_mut_ptr()) },
            ..Default::default()
        };
        let mut pi = PROCESS_INFORMATION::default();
        let mut c: Vec<u16> = cmd.encode_utf16().chain(Some(0)).collect();
        let started = CreateProcessW(None, PWSTR(c.as_mut_ptr()), None, None, false, PROCESS_CREATION_FLAGS(0), None, None, &si, &mut pi);
        if let Err(x) = started {
            let _ = CloseDesktop(desk);
            return Err(format!("CreateProcess: {x}"));
        }
        if WaitForSingleObject(pi.hProcess, 180_000) != WAIT_OBJECT_0 {
            let _ = TerminateProcess(pi.hProcess, 99);
            println!("timeout");
        }
        let mut code = 0u32;
        let _ = GetExitCodeProcess(pi.hProcess, &mut code);
        let _ = CloseHandle(pi.hProcess);
        let _ = CloseHandle(pi.hThread);
        let _ = CloseDesktop(desk);
        print!("{}", std::fs::read_to_string(&out).unwrap_or_default().trim_start_matches('\u{feff}'));
        println!("exit={code}");
        if code != 0 {
            return Err("試験に落ちた".into());
        }
    }
    Ok(())
}

#[allow(dead_code)]
fn _i(_: &impl Interface) {}

// ------------------------------------------------------------------ 調べもの

/// バイナリからUTF-8の文字列 (4文字以上) を取り出す。2つ目の引数があれば、それを含む行だけ。
fn strings(args: &[String]) -> R {
    let path = args.first().ok_or("ファイルを指定する")?;
    let needle = args.get(1).map(|s| s.as_str());
    let bytes = std::fs::read(path).map_err(e)?;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    use std::io::Write;
    // UTF-16LEの文字列 (MacのCFStringの日本語) も拾う
    let mut cur: Vec<u16> = Vec::new();
    for ch in bytes.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])) {
        let ok = ch >= 0x20 && !(0xd800..0xe000).contains(&ch) || ch == 0x0a;
        if ok {
            cur.push(ch);
            continue;
        }
        if cur.len() >= 3 {
            let s = String::from_utf16_lossy(&cur);
            if !s.is_ascii() && needle.map_or(true, |n| s.contains(n)) {
                let _ = writeln!(out, "u16: {s}");
            }
        }
        cur.clear();
    }
    for run in bytes.split(|&b| b == 0 || (b < 0x20 && b != b'\t' && b != b'\n')) {
        let s = String::from_utf8_lossy(run);
        for part in s.split('\u{fffd}') {
            if part.chars().count() >= 4 && needle.map_or(true, |n| part.contains(n)) {
                let _ = writeln!(out, "{part}");
            }
        }
    }
    Ok(())
}

/// Mac版の本体から、埋め込まれたローマ字の表 (「キー\t出力」の行が続く文字列) を取り出す。
///   tables <本体> <出力のTSV>   表ごとに「#T<番号> <バイト位置> <行数>」の見出しを付けて書く
fn tables(args: &[String]) -> R {
    let path = args.first().ok_or("本体を指定する")?;
    let out = args.get(1).ok_or("出力を指定する")?;
    let bytes = std::fs::read(path).map_err(e)?;
    let mut text = String::new();
    let mut n = 0;
    let mut pos = 0usize;
    for run in bytes.split(|&b| b == 0) {
        let start = pos;
        pos += run.len() + 1;
        let Ok(s) = std::str::from_utf8(run) else { continue };
        let lines: Vec<&str> = s.lines().collect();
        if lines.len() < 50 {
            continue;
        }
        let rows = lines.iter().filter(|l| {
            let mut it = l.splitn(3, '\t');
            matches!((it.next(), it.next()), (Some(k), Some(v)) if !k.is_empty() && k.len() <= 8 && k.is_ascii() && !v.is_empty())
        });
        if rows.count() * 10 < lines.len() * 9 {
            continue;
        }
        text.push_str(&format!("#T{n} {start:#x} {}\n", lines.len()));
        text.push_str(s.trim_end_matches('\n'));
        text.push('\n');
        n += 1;
    }
    std::fs::write(out, text).map_err(e)?;
    println!("{n} tables");
    Ok(())
}

/// 同梱するローマ字の表 (crates/core/data/romaji_tables.tsv) を作る。
/// Mac版の本体から取り出した9個 (analysis/app_tables.tsvの #T0〜#T8) と、TUINAZIK・AZIK・標準 (前の版の同名の物) を、名前の見出しで並べる。
/// 見分け方: ACTは701行でDvorakの記号を使う。Mozcはzh→←。MS-IMEはkwa→くぁ。ATOKは241行でcaが無い (T3)。
/// ことえりは310行でcaがある (T7)。かわせみ・EGBRIDGEはnn→ん (EGBRIDGEはwi→ゐ)。VJEはcu→きゅ。Macは341行でzh→←。
/// 標準 (default) はMac版の標準ローマ字のベース (Windowsだけの綴りを足す前)。
fn import_tables() -> R {
    let top = root().parent().unwrap().to_path_buf();
    let app = std::fs::read_to_string(top.join("analysis/app_tables.tsv")).map_err(e)?;
    let dst = root().join("crates/core/data/romaji_tables.tsv");
    let old = std::fs::read_to_string(&dst).map_err(e)?;
    let split = |s: &str| -> Vec<(String, Vec<String>)> {
        let mut v: Vec<(String, Vec<String>)> = Vec::new();
        for l in s.lines() {
            if let Some(h) = l.strip_prefix('#') {
                v.push((h.split_whitespace().next().unwrap_or("").to_string(), Vec::new()));
            } else if let Some(last) = v.last_mut() {
                if !l.is_empty() {
                    last.1.push(l.to_string());
                }
            }
        }
        v
    };
    let app = split(&app);
    let old = split(&old);
    let find = |v: &[(String, Vec<String>)], name: &str| v.iter().find(|(n, _)| n == name).map(|(_, l)| l.clone()).ok_or(format!("{name} が無い"));
    // 前の版で名前を付けていれば、それを使う
    let tuinazik = find(&old, "T0").or_else(|_| find(&old, "tuinazik"))?;
    let azik = find(&old, "T9").or_else(|_| find(&old, "azik"))?;
    let default = find(&old, "default")?;
    let order = [
        ("tuinazik", tuinazik),
        ("azik", azik),
        ("act", find(&app, "T0")?),
        ("mozc", find(&app, "T1")?),
        ("msime", find(&app, "T2")?),
        ("kotoeri", find(&app, "T7")?),
        ("kawasemi", find(&app, "T4")?),
        ("egbridge", find(&app, "T5")?),
        ("vje", find(&app, "T6")?),
        ("atok", find(&app, "T3")?),
        ("mac", find(&app, "T8")?),
        ("default", default),
    ];
    let mut out = String::from("# Tuinazookeyのローマ字の表。「#名前」の行から次の見出しまでが1つの表。\n# 形式: キーTAB出力。{any character} と {composition-separator} はazooKeyの書き方。\n");
    for (name, lines) in &order {
        out.push_str(&format!("#{name}\n"));
        for l in lines {
            out.push_str(l);
            out.push('\n');
        }
        println!("{name}: {} 行", lines.len());
    }
    std::fs::write(&dst, out).map_err(e)
}



// ------------------------------------------------------------------ 画面の日本語の書き出しと取り込み

/// 画面に出る日本語の文言 (Mac版に無いもの) を txt に書き出し、書き換えた txt をコードに戻す。
///   ui-text export [Mac版の本体]   ui-text.txt と、取り込み用の .ui-text.orig.tsv を書く
///   ui-text import                 ui-text.txt で書き換えた文言をコードに戻す
fn ui_text(args: &[String]) -> R {
    let r = root();
    let txt = r.join("ui-text.txt");
    let orig = r.join(".ui-text.orig.tsv");
    match args.first().map(|s| s.as_str()) {
        Some("export") => {
            let mac = args.get(1).cloned().unwrap_or_else(|| {
                std::env::temp_dir().join(r"opencode\tuina_app\TuinazooKey.app\Contents\MacOS\TuinazooKey").display().to_string()
            });
            let bin = std::fs::read(&mac).map_err(|x| format!("{mac}: {x}"))?;
            ui_text_export(&r, &bin, &txt, &orig)
        }
        Some("import") => ui_text_import(&r, &txt, &orig),
        _ => Err("ui-text export [Mac版の本体] | ui-text import".into()),
    }
}

/// 書き出す元のコード (画面の文言を持つもの)。
const UI_DIRS: &[&str] = &["crates/tsf/src", "crates/core/src", "crates/setup/src", "crates/install/src"];

/// 変換に使うデータ (かなの配列・活用・日付・時刻・計算の読み) だけのファイル。画面の文言ではないので書き出さない
const UI_SKIP: &[&str] = &["keymap.rs", "text.rs", "conjugate.rs", "dates.rs", "calc.rs", "extras.rs", "romaji.rs", "pos.rs"];

fn has_ja(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ff01}'..='\u{ff5e}' | '\u{3001}'..='\u{303f}'))
}

/// Rustのコードの文字列 ("..." と r"...") を、行と、コードに書いたままの中身で拾う。コメントの中は見ない。
fn rust_literals(src: &str) -> Vec<(usize, String)> {
    let b: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let (mut i, mut line) = (0usize, 1usize);
    let n = b.len();
    while i < n {
        let c = b[i];
        if c == '\n' {
            line += 1;
            i += 1;
        } else if c == '/' && i + 1 < n && b[i + 1] == '/' {
            while i < n && b[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && i + 1 < n && b[i + 1] == '*' {
            let mut depth = 0;
            while i < n {
                if b[i] == '/' && i + 1 < n && b[i + 1] == '*' {
                    depth += 1;
                    i += 2;
                } else if b[i] == '*' && i + 1 < n && b[i + 1] == '/' {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    if b[i] == '\n' {
                        line += 1;
                    }
                    i += 1;
                }
            }
        } else if c == 'r' && i + 1 < n && (b[i + 1] == '"' || b[i + 1] == '#') && (i == 0 || !(b[i - 1].is_alphanumeric() || b[i - 1] == '_')) {
            let mut j = i + 1;
            let mut hashes = 0;
            while j < n && b[j] == '#' {
                hashes += 1;
                j += 1;
            }
            if j >= n || b[j] != '"' {
                i += 1;
                continue;
            }
            let start_line = line;
            let s = j + 1;
            let mut k = s;
            loop {
                if k >= n {
                    break;
                }
                if b[k] == '"' && (0..hashes).all(|h| k + 1 + h < n && b[k + 1 + h] == '#') {
                    break;
                }
                if b[k] == '\n' {
                    line += 1;
                }
                k += 1;
            }
            out.push((start_line, b[s..k.min(n)].iter().collect()));
            i = k + 1 + hashes;
        } else if c == '"' {
            let start_line = line;
            let s = i + 1;
            let mut k = s;
            while k < n && b[k] != '"' {
                if b[k] == '\\' {
                    k += 1;
                }
                if k < n && b[k] == '\n' {
                    line += 1;
                }
                k += 1;
            }
            out.push((start_line, b[s..k.min(n)].iter().collect()));
            i = k + 1;
        } else if c == '\'' {
            // 文字 ('a'・'\n'・'あ') は読み飛ばす。寿命 ('a) はそのまま進む
            if i + 2 < n && b[i + 1] == '\\' {
                let mut k = i + 2;
                while k < n && b[k] != '\'' {
                    k += 1;
                }
                i = k + 1;
            } else if i + 2 < n && b[i + 2] == '\'' {
                i += 3;
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out
}

/// Mac版の本体にある文言か。長いものはそのままのバイト列、15バイト以下のものはSwiftが命令の中に
/// 8バイトずつ埋め込む (x86_64) ので、その2つに分けて探す。
fn in_mac(bin: &[u8], s: &str) -> bool {
    let find = |needle: &[u8]| !needle.is_empty() && bin.windows(needle.len()).any(|w| w == needle);
    let u = s.as_bytes();
    if u.len() > 15 {
        return find(u);
    }
    if u.len() <= 8 {
        return find(u);
    }
    find(&u[..8]) && find(&u[8..])
}

fn ui_text_export(r: &Path, bin: &[u8], txt: &Path, orig: &Path) -> R {
    // 文言 -> 場所の一覧 (同じ文言は1行にまとめる)
    let mut order: Vec<String> = Vec::new();
    let mut places: std::collections::HashMap<String, Vec<String>> = Default::default();
    let mut skipped_mac = 0usize;
    let mut files = Vec::new();
    for d in UI_DIRS {
        let mut stack = vec![r.join(d)];
        while let Some(p) = stack.pop() {
            for ent in std::fs::read_dir(&p).map_err(e)?.flatten() {
                let q = ent.path();
                if q.is_dir() {
                    stack.push(q);
                } else if q.extension().map(|x| x == "rs").unwrap_or(false) && q.file_name().map(|n| n != "tests.rs" && !UI_SKIP.iter().any(|s| n == *s)).unwrap_or(true) {
                    files.push(q);
                }
            }
        }
    }
    files.sort();
    let mut seen_mac: std::collections::HashMap<String, bool> = Default::default();
    for f in &files {
        let src = std::fs::read_to_string(f).map_err(e)?;
        // 試験のコード (#[cfg(test)] より後ろ) は見ない
        let cut = src.find("#[cfg(test)]").unwrap_or(src.len());
        let body = &src[..cut];
        let lines: Vec<&str> = body.lines().collect();
        let rel = f.strip_prefix(r).unwrap_or(f).display().to_string().replace('\\', "/");
        for (ln, lit) in rust_literals(body) {
            if !has_ja(&lit) {
                continue;
            }
            // 記録 (ログ) にだけ書く文は画面に出ない
            let code = lines.get(ln - 1).copied().unwrap_or("");
            if ["log(", "diag(", "log_panic(", "eprintln!", "println!"].iter().any(|k| code.contains(k)) {
                continue;
            }
            let mac = *seen_mac.entry(lit.clone()).or_insert_with(|| in_mac(bin, &lit));
            if mac {
                skipped_mac += 1;
                continue;
            }
            let v = places.entry(lit.clone()).or_default();
            if v.is_empty() {
                order.push(lit.clone());
            }
            v.push(format!("{rel}:{ln}"));
        }
    }
    let mut out = String::from(
        "# 画面に出る日本語のうち、Mac版に無い文言。3列目だけを書き換えて保存し、xtask ui-text import で取り込む。\n\
         # \\n は改行、{…} は埋め込む値、\\\" は「\"」なので消さない。行を消すと、その文言は今のまま。\n\
         # 番号\t場所\t文言\n",
    );
    let mut tsv = String::new();
    let mut last_file = String::new();
    for (i, lit) in order.iter().enumerate() {
        let ps = &places[lit];
        let file = ps[0].split(':').next().unwrap_or("").to_string();
        if file != last_file {
            out.push_str(&format!("\n# {file}\n"));
            last_file = file;
        }
        let id = format!("{:04}", i + 1);
        out.push_str(&format!("{id}\t{}\t{lit}\n", ps.join(",")));
        tsv.push_str(&format!("{id}\t{}\t{lit}\n", ps.join(",")));
    }
    std::fs::write(txt, out).map_err(e)?;
    std::fs::write(orig, tsv).map_err(e)?;
    println!("{} 件 (Mac版にある {} か所は除いた) → {}", order.len(), skipped_mac, plain(txt));
    Ok(())
}

fn ui_text_import(r: &Path, txt: &Path, orig: &Path) -> R {
    let parse = |s: &str| -> std::collections::HashMap<String, (String, String)> {
        s.lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .filter_map(|l| {
                let mut it = l.splitn(3, '\t');
                Some((it.next()?.to_string(), (it.next()?.to_string(), it.next()?.to_string())))
            })
            .collect()
    };
    let old = parse(&std::fs::read_to_string(orig).map_err(|x| format!("{}: {x} (先に export する)", plain(orig)))?);
    let new = parse(&std::fs::read_to_string(txt).map_err(e)?);
    let mut changed = 0;
    let mut errors = Vec::new();
    let mut ids: Vec<&String> = new.keys().collect();
    ids.sort();
    for id in ids {
        let (_, text) = &new[id];
        let Some((places, was)) = old.get(id) else {
            errors.push(format!("{id}: 書き出した時に無い番号"));
            continue;
        };
        if text == was {
            continue;
        }
        if text.contains('"') && !text.contains("\\\"") {
            errors.push(format!("{id}: 「\"」は \\\" と書く"));
            continue;
        }
        for p in places.split(',') {
            let (file, ln) = p.rsplit_once(':').ok_or("場所の形が違う")?;
            let ln: usize = ln.parse().map_err(e)?;
            let path = r.join(file);
            let src = std::fs::read_to_string(&path).map_err(e)?;
            let mut lines: Vec<String> = src.split('\n').map(|s| s.to_string()).collect();
            let Some(l) = lines.get_mut(ln - 1) else {
                errors.push(format!("{id}: {p} の行が無い"));
                continue;
            };
            let from = format!("\"{was}\"");
            if l.matches(&from).count() != 1 {
                errors.push(format!("{id}: {p} の行に元の文言がちょうど1つ無い (コードが変わった?)"));
                continue;
            }
            *l = l.replacen(&from, &format!("\"{text}\""), 1);
            std::fs::write(&path, lines.join("\n")).map_err(e)?;
            changed += 1;
        }
    }
    println!("{changed} か所を書き換えた");
    if !errors.is_empty() {
        return Err(format!("取り込めなかったもの:\n{}", errors.join("\n")));
    }
    Ok(())
}

// ------------------------------------------------------------------ 配布物の確認

/// 初めての人の手順そのままに、配布のzipを確かめる (0.2.1でエクスプローラーが展開できないzipを出した反省、2026-12-17)。
/// 1. 落とす: 引数がタグ (v0.2.2-win) ならReleaseから実際に落とす。zipのパスならそれを使う
/// 2. 展開: エクスプローラーの「すべて展開」と同じ仕組み (Shell.Application) で展開する
/// 3. 入れる: 展開したフォルダの tuinazookey-setup.exe --quiet
/// 4. 起動・入力: 入った版のDLLで、試験の入力欄に打って変換・確定できるか (tests/basic.txt)
/// どれかで失敗したら止める。入れた版がそのまま使っている版になる。
fn release_check(args: &[String]) -> R {
    let what = args.first().ok_or("タグ (v0.2.2-win) か配布のzipのパスを指定する")?;
    let r = root();
    let work = std::env::temp_dir().join("tzk-release-check");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(e)?;
    let zip = if what.ends_with(".zip") {
        PathBuf::from(what)
    } else {
        let ver = what.strip_prefix('v').and_then(|v| v.strip_suffix("-win")).ok_or("タグは v<版>-win の形で")?;
        let name = format!("tuinazookey-v{ver}-win64.zip");
        println!("[1/4] 落とす: {what} の {name}");
        let st = std::process::Command::new("gh")
            .args(["release", "download", what, "-R", "shuntilettuce/TuinazooKey-for-Win", "-p", &name, "-D"])
            .arg(&work)
            .status()
            .map_err(e)?;
        if !st.success() {
            return Err("Releaseから落とせませんでした".into());
        }
        work.join(name)
    };
    if !zip.exists() {
        return Err(format!("{} がありません", zip.display()));
    }
    println!("[2/4] エクスプローラーと同じ仕組みで展開: {}", zip.display());
    let out = work.join("展開");
    std::fs::create_dir_all(&out).map_err(e)?;
    let ps = format!(
        "$ErrorActionPreference='Stop'; $sh=New-Object -ComObject Shell.Application; $z=$sh.NameSpace('{z}'); if ($z -eq $null) {{ 'NOZIP'; exit 2 }}; $n=$z.Items().Count; \"items=$n\"; if ($n -eq 0) {{ exit 3 }}; $sh.NameSpace('{o}').CopyHere($z.Items(), 4+16+1024); \
         for ($i=0; $i -lt 300; $i++) {{ if (Test-Path '{o}\\tuinazookey-setup.exe') {{ if (Test-Path '{o}\\assets\\kkc_lex_clean.bin') {{ break }} }}; Start-Sleep -Milliseconds 500 }}",
        z = plain(&zip).replace('\'', "''"),
        o = plain(&out).replace('\'', "''")
    );
    let o = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &ps]).output().map_err(e)?;
    print!("{}", String::from_utf8_lossy(&o.stdout));
    if !o.status.success() {
        return Err("エクスプローラーの仕組みでzipを開けない (中身が0件)。配布できない".into());
    }
    // 展開が書き終わるのを待つ (CopyHereは裏で写す): ファイル数が2回続けて同じになるまで
    let count = |d: &Path| walk_count(d);
    let mut last = usize::MAX;
    for _ in 0..120 {
        let n = count(&out);
        if n == last && n > 0 {
            break;
        }
        last = n;
        std::thread::sleep(std::time::Duration::from_millis(1000));
    }
    for need in ["tuinazookey-setup.exe", "tuinazookey.dll", "tuinazookey-host.exe", "tuinazookey-voice.exe", "x86/tuinazookey.dll", "tuinazookey_arm64.dll", tzk_install::DLL_ARM64X, "assets/kkc_lex_clean.bin", "assets/zenz/ggml-model-Q5_K_M.gguf", "assets/voice/voice_e3.bin", "data"] {
        if !out.join(need).exists() {
            return Err(format!("展開したフォルダに {need} がない"));
        }
    }
    println!("展開: {last} ファイル");
    println!("[3/4] 入れる: 展開したフォルダの tuinazookey-setup.exe --quiet");
    let st = std::process::Command::new(out.join("tuinazookey-setup.exe")).arg("--quiet").current_dir(&out).status().map_err(e)?;
    if !st.success() {
        return Err(format!("setupが失敗した ({st})"));
    }
    let dll = tzk_install::current_bundle().map(|d| d.join("tuinazookey.dll")).filter(|d| d.exists()).ok_or("入れた後のDLLが見つからない")?;
    println!("入った: {}", dll.display());
    println!("[4/4] 起動・入力: 入ったDLLで打って変換・確定する");
    std::env::set_var("TZK_DLL", plain(&dll));
    let res = test_ui(&[plain(&r.join("tests").join("basic.txt"))]);
    std::env::remove_var("TZK_DLL");
    res?;
    println!("OK: 落とす・展開・入れる・起動・入力まで通った");
    Ok(())
}

fn walk_count(d: &Path) -> usize {
    let mut n = 0;
    if let Ok(rd) = std::fs::read_dir(d) {
        for x in rd.flatten() {
            let p = x.path();
            n += if p.is_dir() { walk_count(&p) } else { 1 };
        }
    }
    n
}
