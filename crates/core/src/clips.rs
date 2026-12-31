//! クリップボードの履歴: 並び・上限・保存の形。クリップボードと画像の読み書きはtsfのclips.rs。
//!
//! 決まりはshunti IMEの履歴と同じ。新しい順に50件・30日・画像の合計300MBまで残し、固定した物は数えず、消さない。

use std::collections::HashSet;

pub const MAX_ITEMS: usize = 50;
pub const MAX_AGE_MS: i64 = 30 * 86_400_000;
/// 画像1枚の大きさと、画像の合計
pub const MAX_IMAGE: u64 = 100 << 20;
pub const MAX_MEDIA: u64 = 300 << 20;
pub const MAX_TEXT: usize = 200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Text,
    Image,
    /// 動画のファイル1つ
    Video,
    Files,
}

const KINDS: [(Kind, &str); 4] = [(Kind::Text, "text"), (Kind::Image, "image"), (Kind::Video, "video"), (Kind::Files, "files")];

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Clip {
    pub id: i64,
    pub kind: Kind,
    pub text: String,
    /// 画像: 履歴のフォルダの中のPNGの名前
    pub file: String,
    /// 動画とファイル: コピーした物の場所 (中身の写しは取らない)
    pub paths: Vec<String>,
    /// 小さな絵 (PNG) の名前
    pub thumb: String,
    /// 中身が同じ物を見分ける印
    pub sig: String,
    pub time: i64,
    /// 画像のPNGの大きさ
    pub size: u64,
    pub pinned: bool,
}

/// 同じ中身かを見分ける印 (FNV-1a)。
pub fn sig(body: &[u8]) -> String {
    format!("{:016x}", body.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3)))
}

/// 履歴のフォルダに自分が作る画像の名前か (i…png・t…png)。ほかの名前は、一覧に書いてあっても触らない。
pub fn own_file(name: &str) -> bool {
    name.strip_suffix(".png").and_then(|n| n.strip_prefix(['i', 't'])).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn ext_in(path: &str, list: &[&str]) -> bool {
    path.rsplit(['\\', '/']).next().and_then(|n| n.rsplit_once('.')).is_some_and(|(_, e)| list.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

pub fn is_video(path: &str) -> bool {
    ext_in(path, &["mp4", "m4v", "mov", "avi", "wmv", "mkv", "webm", "3gp", "mpg", "mpeg", "ts"])
}

pub fn is_image(path: &str) -> bool {
    ext_in(path, &["png", "jpg", "jpeg", "gif", "bmp", "webp", "heic", "tif", "tiff"])
}

impl Clip {
    pub fn text(s: &str) -> Clip {
        let text: String = s.chars().take(MAX_TEXT).collect();
        Clip { sig: sig(text.as_bytes()), text, ..Clip::default() }
    }

    pub fn files(paths: Vec<String>) -> Clip {
        let kind = if paths.len() == 1 && is_video(&paths[0]) { Kind::Video } else { Kind::Files };
        Clip { kind, sig: sig(paths.join("|").as_bytes()), paths, ..Clip::default() }
    }

    /// 一覧に出す1行。
    pub fn label(&self) -> String {
        let name = |p: &str| p.trim_end_matches('\\').rsplit('\\').next().unwrap_or(p).to_string();
        match (self.kind, self.paths.as_slice()) {
            (Kind::Text, _) => self.text.trim_start().chars().take(300).map(|c| if c.is_control() { ' ' } else { c }).collect(),
            (Kind::Image, _) => "画像".into(),
            (_, []) => "ファイル".into(),
            (_, [p]) => name(p),
            (_, [p, rest @ ..]) => format!("{} ほか{}個", name(p), rest.len()),
        }
    }

    fn files_of(&self) -> impl Iterator<Item = String> + '_ {
        [&self.file, &self.thumb].into_iter().filter(|n| !n.is_empty()).cloned()
    }
}

/// 履歴。新しい順に持つ。消す画像があれば、その名前を返す (消すのは呼んだ側)。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Store {
    pub clips: Vec<Clip>,
}

impl Store {
    /// 一番上に足す。同じ中身があれば、それを一番上へ動かす (固定と小さな絵はそのまま)。idと、消す画像の名前を返す。
    pub fn put(&mut self, mut c: Clip, now: i64) -> (i64, Vec<String>) {
        let mut gone = Vec::new();
        if let Some(i) = self.clips.iter().position(|x| x.sig == c.sig && x.kind == c.kind) {
            gone.extend(c.files_of());
            c = self.clips.remove(i);
        } else {
            c.id = self.clips.iter().map(|x| x.id + 1).max().unwrap_or(0).max(now);
        }
        c.time = now;
        let id = c.id;
        self.clips.insert(0, c);
        gone.extend(self.prune(now));
        (id, gone)
    }

    /// 上限を超えた分を、古い物から落とす。
    pub fn prune(&mut self, now: i64) -> Vec<String> {
        let (mut n, mut media, mut gone) = (0, 0u64, Vec::new());
        self.clips.retain(|c| {
            if c.pinned {
                return true;
            }
            let ok = c.time >= now - MAX_AGE_MS && n < MAX_ITEMS && media + c.size <= MAX_MEDIA;
            if ok {
                n += 1;
                media += c.size;
            } else {
                gone.extend(c.files_of());
            }
            ok
        });
        gone
    }

    /// 画面の並び: 固定した物を上に、あとは新しい順。
    pub fn shown(&self) -> Vec<Clip> {
        let (mut a, b): (Vec<Clip>, Vec<Clip>) = self.clips.iter().cloned().partition(|c| c.pinned);
        a.extend(b);
        a
    }

    pub fn get_mut(&mut self, id: i64) -> Option<&mut Clip> {
        self.clips.iter_mut().find(|c| c.id == id)
    }

    /// 使った物を一番上へ。
    pub fn touch(&mut self, id: i64, now: i64) {
        if let Some(i) = self.clips.iter().position(|c| c.id == id) {
            let mut c = self.clips.remove(i);
            c.time = now;
            self.clips.insert(0, c);
        }
    }

    fn drop_if(&mut self, f: impl Fn(&Clip) -> bool) -> Vec<String> {
        let mut gone = Vec::new();
        self.clips.retain(|c| {
            let drop = f(c);
            if drop {
                gone.extend(c.files_of());
            }
            !drop
        });
        gone
    }

    pub fn remove(&mut self, id: i64) -> Vec<String> {
        self.drop_if(|c| c.id == id)
    }

    /// 固定した物のほかを全部消す。pinnedなら固定した物も。
    pub fn clear(&mut self, pinned: bool) -> Vec<String> {
        self.drop_if(|c| pinned || !c.pinned)
    }

    /// 一覧が使っている画像の名前。
    pub fn used(&self) -> HashSet<String> {
        self.clips.iter().flat_map(|c| c.files_of().collect::<Vec<_>>()).collect()
    }

    // 1行に1件、TAB区切り。中身のTABと改行は \t・\n と書く。場所の区切りの | はファイル名に使えない字
    pub fn write(&self) -> String {
        let mut out = String::from("# TuinazooKey クリップボードの履歴 1\n");
        for c in &self.clips {
            let kind = KINDS.iter().find(|(k, _)| *k == c.kind).map_or("text", |(_, n)| n);
            let f = [c.id.to_string(), kind.into(), c.time.to_string(), c.size.to_string(), if c.pinned { "1" } else { "0" }.into(), c.sig.clone(), c.file.clone(), c.thumb.clone(), c.paths.join("|"), c.text.clone()];
            out.push_str(&f.iter().map(|s| escape(s)).collect::<Vec<_>>().join("\t"));
            out.push('\n');
        }
        out
    }

    /// 読む。読めない行があればfalseを添える (使っている画像が分からないので、余りの画像を消さない)。
    pub fn read(body: &str) -> (Store, bool) {
        let (mut s, mut all) = (Store::default(), true);
        for line in body.split('\n').filter(|l| !l.is_empty() && !l.starts_with('#')) {
            match read_line(line) {
                Some(c) => s.clips.push(c),
                None => all = false,
            }
        }
        (s, all)
    }
}

fn read_line(line: &str) -> Option<Clip> {
    let f: Vec<String> = line.split('\t').map(unescape).collect();
    let [id, kind, time, size, pinned, sig, file, thumb, paths, text] = <[String; 10]>::try_from(f).ok()?;
    let ok = |n: &str| n.is_empty() || own_file(n);
    if !ok(&file) || !ok(&thumb) {
        return None;
    }
    Some(Clip {
        id: id.parse().ok()?,
        kind: KINDS.iter().find(|(_, n)| *n == kind)?.0,
        text,
        file,
        paths: paths.split('|').filter(|p| !p.is_empty()).map(|p| p.to_string()).collect(),
        thumb,
        sig,
        time: time.parse().ok()?,
        size: size.parse().ok()?,
        pinned: pinned == "1",
    })
}

fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\t' => o.push_str("\\t"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            c => o.push(c),
        }
    }
    o
}

fn unescape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => o.push(match it.next() {
                Some('t') => '\t',
                Some('n') => '\n',
                Some('r') => '\r',
                Some(c) => c,
                None => break,
            }),
            c => o.push(c),
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 2_000_000_000_000;

    fn image(n: u64, size: u64) -> Clip {
        Clip { kind: Kind::Image, file: format!("i{n}.png"), thumb: format!("t{n}.png"), sig: n.to_string(), size, ..Clip::default() }
    }

    #[test]
    fn same_content_moves_to_the_top() {
        let mut s = Store::default();
        let a = s.put(Clip::text("あ"), NOW).0;
        s.put(Clip::text("い"), NOW + 1);
        s.get_mut(a).unwrap().pinned = true;
        assert_eq!(s.put(Clip::text("あ"), NOW + 2), (a, vec![]));
        assert_eq!(s.clips.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["あ", "い"]);
        assert!(s.clips[0].pinned && s.clips[0].time == NOW + 2);
        // 同じ画像をもう一度コピーしたら、新しく書いたPNGは要らない
        s.put(image(1, 5), NOW + 3);
        let again = Clip { file: "i9.png".into(), thumb: "t9.png".into(), ..image(1, 5) };
        assert_eq!(s.put(again, NOW + 4).1, ["i9.png", "t9.png"]);
        assert_eq!(s.clips[0].file, "i1.png");
    }

    #[test]
    fn limits() {
        let mut s = Store::default();
        let first = s.put(Clip::text("固定"), NOW).0;
        s.get_mut(first).unwrap().pinned = true;
        for i in 0..60 {
            s.put(Clip::text(&format!("文{i}")), NOW + i);
        }
        // 固定した物は数えない
        assert_eq!(s.clips.len(), MAX_ITEMS + 1);
        assert_eq!(s.clips.last().unwrap().text, "固定");
        assert_eq!(s.shown()[0].text, "固定");
        // 30日を過ぎた物は落ち、固定した物は残る
        s.prune(NOW + MAX_AGE_MS + 1000);
        assert_eq!(s.clips.len(), 1);
        // 画像の合計
        let mut s = Store::default();
        s.put(image(1, MAX_IMAGE), NOW);
        s.put(image(2, MAX_IMAGE), NOW + 1);
        s.put(image(3, MAX_IMAGE), NOW + 2);
        assert_eq!(s.put(image(4, 1), NOW + 3).1, ["i1.png", "t1.png"]);
        let ids: HashSet<i64> = s.clips.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), 3);
    }

    #[test]
    fn ids_are_unique_in_the_same_moment() {
        let mut s = Store::default();
        let a = s.put(Clip::text("a"), NOW).0;
        let b = s.put(Clip::text("b"), NOW).0;
        assert_ne!(a, b);
    }

    #[test]
    fn remove_and_clear() {
        let mut s = Store::default();
        let a = s.put(image(1, 1), NOW).0;
        let b = s.put(Clip::text("残す"), NOW + 1).0;
        s.put(Clip::text("消す"), NOW + 2);
        s.get_mut(b).unwrap().pinned = true;
        assert_eq!(s.used().len(), 2);
        assert_eq!(s.remove(a), ["i1.png", "t1.png"]);
        assert!(s.clear(false).is_empty());
        assert_eq!(s.clips.len(), 1);
        s.clear(true);
        assert!(s.clips.is_empty());
    }

    #[test]
    fn save_and_load() {
        let mut s = Store::default();
        s.put(Clip::text("1行目\r\n\t2行目 \\n は字のまま\\"), NOW);
        s.put(Clip::files(vec![r"C:\あ\new.txt".into(), r"D:\t.png".into()]), NOW + 1);
        s.put(image(7, 123), NOW + 2);
        let id = s.put(Clip::text("# 見出しではない"), NOW + 3).0;
        s.get_mut(id).unwrap().pinned = true;
        assert_eq!(Store::read(&s.write()), (s.clone(), true));
        // 途中で切れた行があっても、ほかは読める
        let cut = format!("{}123\ttext\t5\n", s.write());
        assert_eq!(Store::read(&cut), (s, false));
        // フォルダの外を指す名前は読まない
        assert_eq!(Store::read("1\timage\t1\t1\t0\ts\t..\\\\x.png\t\t\t\n"), (Store::default(), false));
    }

    #[test]
    fn labels_and_kinds() {
        assert_eq!(Clip::text("  一\r\n二").label(), "一  二");
        assert_eq!(Clip::files(vec![r"C:\a\b.txt".into()]).label(), "b.txt");
        assert_eq!(Clip::files(vec![r"C:\a\b.txt".into(), r"C:\c".into(), r"C:\d".into()]).label(), "b.txt ほか2個");
        assert_eq!(Clip::files(vec![r"C:\a\B.MP4".into()]).kind, Kind::Video);
        assert_eq!(Clip::files(vec![r"C:\a.mp4\b".into()]).kind, Kind::Files);
        assert!(own_file("i123.png") && own_file("t1.png"));
        assert!(!own_file("i.png") && !own_file("x1.png") && !own_file("i1.png.png") && !own_file(r"..\i1.png"));
    }
}
