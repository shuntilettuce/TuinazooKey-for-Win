//! コピーしたURLの書き換え: 追跡用の印を消す・転送用のURLを元に戻す・埋め込みの出るサイトに替えるなど。
//!
//! 用意した規則と順番はshunti IME (clip_rules.cpp) と同じ。文字列の変換だけで、通信はしない。
//! クリップボードの読み書きはtsfのclips.rs。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 探す文字列を置き換える
    Replace,
    /// 目印から後ろを消す
    Cut,
    /// URLの項目を消す
    Param,
    /// サイトを替える
    Host,
    /// 文の中のURLを残し、ほかを消す
    UrlOnly,
    /// 決まった形で書けない規則 (idごとの処理)
    Special,
}

/// siteとfindは「,」で並べる。siteは空ならどこでも、x.comならmobile.x.comにも当たる。
/// Paramのfindは、末尾の*で前方一致、頭の!で消さない名前。
#[derive(Clone, Copy, Debug)]
pub struct Rule<'a> {
    pub id: &'a str,
    pub kind: Kind,
    pub site: &'a str,
    pub find: &'a str,
    pub repl: &'a str,
}

const fn rule(id: &'static str, kind: Kind, site: &'static str, find: &'static str, repl: &'static str) -> Rule<'static> {
    Rule { id, kind, site, find, repl }
}

/// 用意した規則。上から順に働く。
pub const RULES: &[Rule] = &[
    rule("trim", Kind::Special, "", "", ""),
    rule(
        "share",
        Kind::UrlOnly,
        "paypayfleamarket.yahoo.co.jp,mercari.com,merc.li,fril.jp,aliexpress.com,aliexpress.us,temu.com,shein.com,amazon.co.jp,amzn.asia,amzn.to,a.co,rakuten.co.jp,a.r10.to,auctions.yahoo.co.jp,shopping.yahoo.co.jp",
        "",
        "",
    ),
    rule("unwrap", Kind::Special, "", "", ""),
    rule("mobile", Kind::Special, "", "", ""),
    rule("common", Kind::Param, "", "utm_*,fbclid,gclid,dclid,gbraid,wbraid,msclkid,yclid,mc_eid,mc_cid,_hsenc,_hsmi,mkt_tok,_ga,_gl", ""),
    rule("youtube", Kind::Param, "youtube.com,youtu.be,youtube-nocookie.com", "si,pp,feature,embeds_referring_euri,embeds_referring_origin,source_ve_path", ""),
    rule("x", Kind::Param, "x.com,twitter.com,vxtwitter.com,fxtwitter.com,fixupx.com,fixvx.com", "*,!q,!f,!src,!lang,!vertical", ""),
    rule("instagram", Kind::Param, "instagram.com,threads.net,threads.com", "igsh,igshid", ""),
    rule("spotify", Kind::Param, "spotify.com", "si,nd,context", ""),
    rule(
        "tiktok",
        Kind::Param,
        "tiktok.com",
        "_r,_t,is_from_webapp,sender_device,sender_web_id,share_app_id,share_link_id,social_share_type,tt_from,u_code,timestamp,user_id,is_copy_url,web_id,_d,checksum,sec_user_id,share_item_id,utm_*",
        "",
    ),
    rule("amazon", Kind::Special, "", "", ""),
    rule("aliexpress", Kind::Special, "", "", ""),
    rule("playlist", Kind::Special, "", "", ""),
    // 自分の規則はここで働く (USER_AT)
    rule("x_vx", Kind::Host, "", "x.com,twitter.com", "vxtwitter.com"),
    rule("x_fx", Kind::Host, "", "x.com,twitter.com", "fxtwitter.com"),
    rule("bluesky", Kind::Host, "", "bsky.app", "fxbsky.app"),
    rule("insta_dd", Kind::Host, "", "instagram.com", "ddinstagram.com"),
    rule("tiktok_tnk", Kind::Host, "", "tiktok.com", "tnktok.com"),
    rule("reddit_ez", Kind::Host, "", "reddit.com", "redditez.com"),
    rule("short", Kind::Special, "", "", ""),
    rule("decode", Kind::Special, "", "", ""),
    rule("pdf", Kind::Special, "", "", ""),
];
const USER_AT: &str = "x_vx";

/// 自分の規則のファイルを読む。1行に、種類・サイト・探す・置き換えをタブで区切って書く。
pub fn read_user(body: &str) -> Vec<Rule<'_>> {
    body.trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut c = l.split('\t');
            let mut next = || c.next().unwrap_or("");
            let (kind, a, b, d) = (next().trim(), next(), next(), next());
            let r = |kind, site: &'static str, find, repl| Rule { id: "", kind, site, find, repl };
            let r = match kind {
                "サイト" => r(Kind::Host, "", a.trim(), b.trim()),
                "項目" => Rule { site: a.trim(), ..r(Kind::Param, "", b.trim(), "") },
                "置き換え" => Rule { site: a.trim(), ..r(Kind::Replace, "", b, d) },
                "以降" => Rule { site: a.trim(), ..r(Kind::Cut, "", b, "") },
                "URLだけ" => Rule { site: a.trim(), ..r(Kind::UrlOnly, "", "", "") },
                _ => return None,
            };
            let ok = match r.kind {
                Kind::UrlOnly => !r.site.is_empty(),
                Kind::Host => !r.find.is_empty() && !r.repl.is_empty(),
                _ => !r.find.is_empty(),
            };
            ok.then_some(r)
        })
        .collect()
}

/// 書き換える。onは用意した規則がオンか。変わらなければNone。
pub fn apply(text: &str, on: impl Fn(&str) -> bool, user: &[Rule]) -> Option<String> {
    let mut rules: Vec<Rule> = Vec::new();
    for r in RULES {
        if r.id == USER_AT {
            rules.extend(user);
        }
        if on(r.id) {
            rules.push(*r);
        }
    }
    let mut s = text.to_string();
    // 1度の書き換えで、前の規則が当たるようになることがある
    for _ in 0..4 {
        let before = s.clone();
        for r in &rules {
            if let Some(n) = step(r, &s) {
                s = n;
            }
        }
        if s == before {
            break;
        }
    }
    (s != text && !s.is_empty()).then_some(s)
}

// ------------------------------------------------------------------ URL

/// 1つのURLだけの文か。
fn single(t: &str) -> bool {
    (t.starts_with("http://") || t.starts_with("https://")) && !t.contains(char::is_whitespace)
}

fn list(s: &str) -> impl Iterator<Item = &str> {
    s.split(',').map(str::trim).filter(|s| !s.is_empty())
}

/// hostがdか、その下のサイトか。
fn under(host: &str, d: &str) -> bool {
    host.strip_suffix(d).is_some_and(|h| h.is_empty() || h.ends_with('.'))
}

fn at_site(host: &str, sites: &str) -> bool {
    sites.trim().is_empty() || list(sites).any(|d| under(host, &d.to_lowercase()))
}

struct Url {
    scheme: String,
    host: String,
    port: Option<String>,
    path: String,
    /// 項目 (書いたままの形)。「=」が無ければNone
    query: Vec<(String, Option<String>)>,
    frag: Option<String>,
}

impl Url {
    fn parse(s: &str) -> Option<Url> {
        let (scheme, rest) = s.split_once("://")?;
        let scheme = scheme.to_lowercase();
        if scheme != "http" && scheme != "https" {
            return None;
        }
        let (auth, rest) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
        if auth.is_empty() || auth.contains('@') {
            return None;
        }
        let (host, port) = match auth.rsplit_once(':') {
            Some((h, p)) if !p.contains(']') => (h, Some(p.to_string())),
            _ => (auth, None),
        };
        let (rest, frag) = rest.split_once('#').map_or((rest, None), |(a, b)| (a, Some(b.to_string())));
        let (path, q) = rest.split_once('?').unwrap_or((rest, ""));
        let query = q.split('&').filter(|x| !x.is_empty()).map(|x| x.split_once('=').map_or((x.to_string(), None), |(k, v)| (k.to_string(), Some(v.to_string())))).collect();
        Some(Url { scheme, host: host.to_lowercase(), port, path: path.to_string(), query, frag })
    }

    fn text(&self) -> String {
        let mut o = format!("{}://{}", self.scheme, self.host);
        if let Some(p) = &self.port {
            o += &format!(":{p}");
        }
        o += &self.path;
        for (i, (k, v)) in self.query.iter().enumerate() {
            o.push(if i == 0 { '?' } else { '&' });
            o += k;
            if let Some(v) = v {
                o.push('=');
                o += v;
            }
        }
        if let Some(f) = &self.frag {
            o.push('#');
            o += f;
        }
        o
    }

    fn get(&self, k: &str) -> Option<&str> {
        self.query.iter().find(|(n, _)| n == k).and_then(|(_, v)| v.as_deref())
    }

    /// 名前の当たる項目を消す。消した物があるか。
    fn remove(&mut self, names: &str) -> bool {
        let n = self.query.len();
        self.query.retain(|(k, _)| {
            let hit = list(names).filter(|p| !p.starts_with('!')).any(|p| p.strip_suffix('*').map_or(k == p, |h| k.starts_with(h)));
            !hit || list(names).any(|p| p.strip_prefix('!') == Some(k))
        });
        self.query.len() != n
    }

    /// サイトを替える。www.は残し、m.とmobile.は落とす。ほかの頭 (vm.など) は残す。
    fn swap(&mut self, find: &str, repl: &str) -> bool {
        let repl = repl.to_lowercase();
        for d in list(find).map(str::to_lowercase) {
            if !under(&self.host, &d) {
                continue;
            }
            let head = &self.host[..self.host.len() - d.len()];
            let to = if matches!(head, "m." | "mobile.") { repl } else { format!("{head}{repl}") };
            let hit = to != self.host;
            self.host = to;
            return hit;
        }
        false
    }
}

/// 文の中のURL。空白と全角の字の手前まで。
fn urls_in(s: &str) -> Vec<&str> {
    let mut v = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find("http") {
        rest = &rest[i..];
        if !rest.starts_with("http://") && !rest.starts_with("https://") {
            rest = &rest[4..];
            continue;
        }
        let end = rest.find(|c: char| c <= ' ' || !c.is_ascii() || "\"<>`".contains(c)).unwrap_or(rest.len());
        v.push(rest[..end].trim_end_matches(['.', ',', ')', '!']));
        rest = &rest[end..];
    }
    v
}

// ------------------------------------------------------------------ 規則

/// 規則を1つ当てる。変わらなければNone。
fn step(r: &Rule, s: &str) -> Option<String> {
    let t = s.trim();
    let url = || single(t).then(|| Url::parse(t)).flatten().filter(|u| at_site(&u.host, r.site));
    let new = match r.kind {
        Kind::Special => special(r.id, s, t)?,
        Kind::UrlOnly => {
            if single(t) {
                return None;
            }
            let v = urls_in(t);
            let [one] = v[..] else { return None };
            Url::parse(one).filter(|u| at_site(&u.host, r.site))?;
            one.to_string()
        }
        Kind::Param => {
            let mut u = url()?;
            u.remove(r.find).then(|| u.text())?
        }
        Kind::Host => {
            let mut u = url()?;
            u.swap(r.find, r.repl).then(|| u.text())?
        }
        Kind::Replace | Kind::Cut => {
            // サイトを決めた規則は、そのサイトのURLにだけ働く
            let w = if r.site.is_empty() { s } else { url().map(|_| t)? };
            if !w.contains(r.find) {
                return None;
            }
            match r.kind {
                Kind::Cut => w.split(r.find).next().unwrap_or("").to_string(),
                _ => w.replace(r.find, r.repl),
            }
        }
    };
    (new != s).then_some(new)
}

fn special(id: &str, s: &str, t: &str) -> Option<String> {
    match id {
        "trim" => return Some(t.to_string()),
        "pdf" => return (!single(t)).then(|| join_lines(s)),
        _ => {}
    }
    if !single(t) {
        return None;
    }
    let mut u = Url::parse(t)?;
    let hit = match id {
        "unwrap" => {
            let google = under(&u.host, "google.com") || u.host.starts_with("google.") || u.host.contains(".google.");
            let inner = if google && u.path == "/url" {
                u.get("q").filter(|q| q.starts_with("http")).or_else(|| u.get("url"))
            } else if matches!(u.host.as_str(), "l.facebook.com" | "lm.facebook.com" | "l.instagram.com") && u.path == "/l.php" {
                u.get("u")
            } else {
                None
            };
            let to = unescape(&inner?.replace('+', " "), |_| true);
            u = single(&to).then(|| Url::parse(&to))??;
            true
        }
        "mobile" => {
            let h = match u.host.as_str() {
                "m.youtube.com" => "www.youtube.com".to_string(),
                "mobile.x.com" => "x.com".into(),
                "mobile.twitter.com" => "twitter.com".into(),
                "m.facebook.com" => "www.facebook.com".into(),
                h => format!("{}.wikipedia.org", h.strip_suffix(".m.wikipedia.org")?),
            };
            u.host = h;
            true
        }
        "amazon" => {
            if !u.host.starts_with("amazon.") && !u.host.contains(".amazon.") {
                return None;
            }
            if let Some(a) = asin(&u.path) {
                u.path = format!("/dp/{a}");
                u.query.clear();
                true
            } else {
                let q = u.remove("ref,ref_,tag,pd_rd_*,pf_rd_*,linkCode,linkId,content-id,crid,sprefix,qid,sr,dib,dib_tag,_encoding");
                // 検索の結果などは、道の後ろにも /ref=… が付く
                let cut = u.path.find("/ref=");
                if let Some(i) = cut {
                    u.path.truncate(i);
                }
                q || cut.is_some()
            }
        }
        "aliexpress" => {
            if !under(&u.host, "aliexpress.com") && !under(&u.host, "aliexpress.us") {
                return None;
            }
            match u.path.find("/item/") {
                Some(i) => {
                    u.path.drain(..i);
                    u.query.clear();
                    true
                }
                None => u.remove("spm,scm,aff_*,sk,terminal_id,afSmartRedirect,gatewayAdapt,algo_*,pdp_*,utparam,_randl_*,bizType,srcSns,businessType,platform,social_params,tt,mb,fromSns,shareId,sourceType,shareFrom"),
            }
        }
        // 再生リストそのもののURL (vが無い) は変えない。youtu.beは動画の番号が道にある
        "playlist" => {
            let video = (under(&u.host, "youtube.com") || under(&u.host, "youtube-nocookie.com")) && u.get("v").is_some() || u.host == "youtu.be" && u.path.len() > 1;
            video && u.remove("list,index,start_radio,rv,pp")
        }
        "short" => {
            if !matches!(u.host.as_str(), "www.youtube.com" | "youtube.com" | "m.youtube.com") || u.path != "/watch" {
                return None;
            }
            let v = u.get("v").filter(|v| !v.is_empty())?.to_string();
            u.remove("v");
            u.host = "youtu.be".into();
            u.path = format!("/{v}");
            true
        }
        // 記号 (%20・%2Fなど) は戻さない。戻すとURLの切れ目が変わる
        "decode" => return Some(unescape(t, |b| b >= 0x80)),
        _ => false,
    };
    hit.then(|| u.text())
}

/// Amazonの商品番号。
fn asin(path: &str) -> Option<&str> {
    ["/dp/", "/gp/product/", "/gp/aw/d/"].iter().find_map(|k| {
        let id = path[path.find(k)? + k.len()..].split('/').next()?;
        (id.len() == 10 && id.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())).then_some(id)
    })
}

/// %XXのうち、pickに当たる続きを元の字に戻す。字として読めない続きは戻さない。
fn unescape(s: &str, pick: impl Fn(u8) -> bool) -> String {
    let b = s.as_bytes();
    let at = |i: usize| (b.get(i) == Some(&b'%')).then(|| b.get(i + 1..i + 3)).flatten().filter(|h| h.iter().all(u8::is_ascii_hexdigit)).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()).filter(|c| pick(*c));
    let (mut o, mut i) = (String::new(), 0);
    while i < s.len() {
        let mut run = Vec::new();
        while let Some(c) = at(i + run.len() * 3) {
            run.push(c);
        }
        if run.is_empty() {
            let c = s[i..].chars().next().unwrap_or(' ');
            o.push(c);
            i += c.len_utf8();
            continue;
        }
        let end = i + run.len() * 3;
        // 見えない字に戻すと、見た目の違うURLになる
        match String::from_utf8(run) {
            Ok(t) if !t.contains(|c: char| c.is_control() || c.is_whitespace() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')) => o += &t,
            _ => o += &s[i..end],
        }
        i = end;
    }
    o
}

/// 行の途中で切れた改行をつなぐ。空の行と、文の終わりの改行は残す。
fn join_lines(s: &str) -> String {
    let s = s.replace("\r\n", "\n");
    let lines: Vec<&str> = s.split('\n').collect();
    let mut o = String::new();
    for (i, l) in lines.iter().enumerate() {
        o += l;
        let Some(next) = lines.get(i + 1) else { break };
        let (cur, next) = (l.trim(), next.trim());
        let (Some(a), Some(b)) = (cur.chars().last(), next.chars().next()) else {
            o.push('\n');
            continue;
        };
        if "。．！？」』：:.!?".contains(a) {
            o.push('\n');
        } else if a == '-' && b.is_ascii() {
            // 英語の行末のハイフン (語の途中)
            o.truncate(o.trim_end().len() - 1);
        } else if a.is_ascii() && b.is_ascii() {
            o.push(' ');
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(ids: &str, s: &str) -> String {
        apply(s, |id| list(ids).any(|x| x == id), &[]).unwrap_or_else(|| s.into())
    }

    #[test]
    fn marks() {
        for (ids, from, to) in [
            ("common", "https://a.jp/p?id=1&utm_source=x&fbclid=2#top", "https://a.jp/p?id=1#top"),
            ("common", "https://a.jp/p?utm_source=x", "https://a.jp/p"),
            ("youtube", "https://youtu.be/abc?si=XYZ&t=30", "https://youtu.be/abc?t=30"),
            ("youtube", "https://a.jp/?si=1", "https://a.jp/?si=1"),
            ("x", "https://x.com/u/status/1?s=20&Yg=9", "https://x.com/u/status/1"),
            ("x", "https://x.com/search?q=a&s=1&f=live", "https://x.com/search?q=a&f=live"),
            ("x", "https://notx.com/a?s=20", "https://notx.com/a?s=20"),
            ("spotify", "https://open.spotify.com/track/1?si=2", "https://open.spotify.com/track/1"),
            ("amazon", "https://www.amazon.co.jp/%E5%95%86/dp/B0ABCDEFGH/ref=sr_1_1?keywords=a", "https://www.amazon.co.jp/dp/B0ABCDEFGH"),
            ("amazon", "https://www.amazon.co.jp/s/ref=nb?k=a&crid=1", "https://www.amazon.co.jp/s?k=a"),
            ("amazon", "https://notamazon.jp/dp/B0ABCDEFGH?a=1", "https://notamazon.jp/dp/B0ABCDEFGH?a=1"),
            ("aliexpress", "https://ja.aliexpress.com/item/100.html?spm=1&x=2", "https://ja.aliexpress.com/item/100.html"),
        ] {
            assert_eq!(with(ids, from), to, "{ids}");
        }
    }

    #[test]
    fn sites() {
        for (ids, from, to) in [
            ("x_vx", "https://x.com/u/status/1", "https://vxtwitter.com/u/status/1"),
            ("x_fx", "https://mobile.twitter.com/u", "https://fxtwitter.com/u"),
            // 替えた後のサイトには、もう当たらない
            ("x_vx,x_fx", "https://x.com/u", "https://vxtwitter.com/u"),
            ("x,x_vx", "https://x.com/u/status/1?s=20", "https://vxtwitter.com/u/status/1"),
            ("tiktok_tnk", "https://vm.tiktok.com/Z/", "https://vm.tnktok.com/Z/"),
            ("reddit_ez", "https://www.reddit.com/r/a", "https://www.redditez.com/r/a"),
            ("mobile", "https://ja.m.wikipedia.org/wiki/A", "https://ja.wikipedia.org/wiki/A"),
            ("unwrap", "https://www.google.com/url?sa=t&url=https%3A%2F%2Fa.jp%2F%3Fx%3D1&ved=2", "https://a.jp/?x=1"),
            ("unwrap,common", "https://l.facebook.com/l.php?u=https%3A%2F%2Fa.jp%2F%3Ffbclid%3D1&h=2", "https://a.jp/"),
            ("unwrap", "https://www.google.com/url?url=javascript%3Aalert(1)", "https://www.google.com/url?url=javascript%3Aalert(1)"),
        ] {
            assert_eq!(with(ids, from), to, "{ids}");
        }
    }

    #[test]
    fn youtube() {
        assert_eq!(with("playlist", "https://www.youtube.com/watch?v=abc&list=PL1&index=3"), "https://www.youtube.com/watch?v=abc");
        assert_eq!(with("playlist", "https://youtu.be/abc?list=PL1"), "https://youtu.be/abc");
        let list = "https://www.youtube.com/playlist?list=PL1";
        assert_eq!(with("playlist", list), list);
        assert_eq!(with("short", "https://www.youtube.com/watch?v=abc&t=10"), "https://youtu.be/abc?t=10");
    }

    #[test]
    fn text() {
        assert_eq!(with("share", "すごい商品！ https://jp.mercari.com/item/m1 #メルカリ"), "https://jp.mercari.com/item/m1");
        let two = "https://jp.mercari.com/item/m1 https://a.jp/";
        assert_eq!(with("share", two), two);
        assert_eq!(with("decode", "https://ja.wikipedia.org/wiki/%E3%81%82%20%2F%E3"), "https://ja.wikipedia.org/wiki/あ%20%2F%E3");
        assert_eq!(with("decode", "https://a.jp/%E2%80%AE"), "https://a.jp/%E2%80%AE");
        assert_eq!(with("trim", "　 あ\r\n"), "あ");
        assert_eq!(with("pdf", "日本語の\r\n文です。\r\n次の\n文\n\nan exam-\nple of\ntext"), "日本語の文です。\n次の文\n\nan example of text");
        // URLを含む文は、URLの規則では変えない
        let s = "見て https://x.com/a?s=20";
        assert_eq!(with("x,x_vx,common", s), s);
        assert_eq!(apply("あ", |_| true, &[]), None);
        assert_eq!(apply("  ", |_| true, &[]), None);
    }

    #[test]
    fn user() {
        let f = "\u{feff}# 説明\nサイト\tpixiv.net\tphixiv.net\r\n項目\ta.jp\tref\n置き換え\t\t(株)\t株式会社\n以降\tb.jp\t?\n知らない\ta\tb\nサイト\tc.jp\n";
        let u = read_user(f);
        assert_eq!(u.len(), 4);
        let go = |s: &str| apply(s, |_| false, &u);
        assert_eq!(go("https://www.pixiv.net/artworks/1").as_deref(), Some("https://www.phixiv.net/artworks/1"));
        assert_eq!(go("https://a.jp/?ref=1&k=2").as_deref(), Some("https://a.jp/?k=2"));
        assert_eq!(go("(株)あ").as_deref(), Some("株式会社あ"));
        assert_eq!(go("https://b.jp/a?x=1").as_deref(), Some("https://b.jp/a"));
        assert_eq!(go("https://d.jp/a?x=1"), None);
    }
}
