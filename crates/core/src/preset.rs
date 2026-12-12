//! 打鍵方式のプリセット (Mac版TuinazooKeyの18種)。
//!
//! 1つのプリセットは、ライブ変換・ローマ字の表・学習・もしかして候補・絵文字と顔文字の候補・予測・文節のキー操作 (ATOK式)・
//! Dvorakの読み替えの組み合わせ。キーの割り当てそのものは変えない (ATOK風の文節キーだけはATOK式に切り替わる)。
//! 中身はMac版の説明文に書かれた組み合わせに合わせた。説明文が触れていない項目は、TuinazooKey標準の値のまま。

/// ローマ字の表の選び方。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableChoice {
    /// いまの表を変えない (TuinazooKey標準)
    Keep,
    /// 標準のローマ字
    Standard,
    /// 同梱の表 (romaji::bundled_tablesの名前)
    Named(&'static str),
}

#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub table: TableChoice,
    pub live: bool,
    pub learn: bool,
    pub typo: bool,
    pub emoji: bool,
    pub predict: bool,
    pub atok_keys: bool,
    pub dvorak: bool,
    /// 句読点での確定 (None = 変えない)
    pub punct_commit: Option<bool>,
    pub about: &'static str,
}

const BASE: Preset = Preset {
    id: "",
    name: "",
    table: TableChoice::Standard,
    live: true,
    learn: true,
    typo: true,
    emoji: true,
    predict: true,
    atok_keys: false,
    dvorak: false,
    punct_commit: None,
    about: "",
};

use TableChoice::*;

pub const PRESETS: [Preset; 18] = [
    Preset {
        id: "tuinazookey",
        name: "TuinazooKey標準",
        table: Keep,
        punct_commit: Some(false),
        about: "ライブ変換と文脈の変換を使い、句読点では区切らない。ローマ字の表は変えない。",
        ..BASE
    },
    Preset { id: "azookey", name: "azooKey風", typo: false, about: "本家azooKeyの既定。標準のローマ字で、もしかして候補を出さない。", ..BASE },
    Preset {
        id: "google",
        name: "Google日本語入力風",
        table: Named("mozc"),
        about: "ライブ変換を使い、学習を強めにする。ローマ字の表はMozcの公開の表。",
        ..BASE
    },
    Preset {
        id: "msime",
        name: "MS-IME風",
        table: Named("msime"),
        live: false,
        about: "ライブ変換を使わず、スペースで変換する。ローマ字の表は「日本語IME 2010ローマ字・かな対応表」にkwa→くぁ を足したもの。",
        ..BASE
    },
    Preset { id: "mac", name: "Mac日本語入力風", table: Named("mac"), about: "ライブ変換を使う。ローマ字の表はmacOSの純正の規則。", ..BASE },
    Preset {
        id: "kotoeri",
        name: "ことえり風",
        table: Named("kotoeri"),
        live: false,
        typo: false,
        about: "ライブ変換も直しもない素朴な変換。ローマ字の表は、かわせみver.1の「ことえりタイプ」。",
        ..BASE
    },
    Preset {
        id: "atok",
        name: "ATOK風",
        table: Named("atok"),
        live: false,
        atok_keys: true,
        about: "ライブ変換を使わない。矢印で文節の長さを変え、Shift+矢印で文節を移る。ローマ字の表はATOK12の対応表 (ye→いぇ は現行のATOKに合わせた)。",
        ..BASE
    },
    Preset {
        id: "kawasemi",
        name: "かわせみ風",
        table: Named("kawasemi"),
        live: false,
        typo: false,
        about: "辞書の変換が中心の軽い設定。ローマ字の表は、かわせみver.1の「標準タイプ」(nnで「ん」)。",
        ..BASE
    },
    Preset {
        id: "egbridge",
        name: "EGBRIDGE風",
        table: Named("egbridge"),
        live: false,
        about: "ライブ変換なしで、辞書と学習を中心にする。ローマ字の表は、かわせみver.1の「EGBRIDGE11タイプ」。",
        ..BASE
    },
    Preset {
        id: "copilot",
        name: "Copilot Keyboard風",
        table: Named("msime"),
        about: "ライブ変換と文脈の変換を全部使う。ローマ字の規則はMS-IMEと同じ。変換はこのPCの中で終わる。",
        ..BASE
    },
    Preset {
        id: "mozc",
        name: "Mozc風",
        table: Named("mozc"),
        live: false,
        about: "Mozcの空気。ローマ字の表はMozcの公開の表。",
        ..BASE
    },
    Preset { id: "azik", name: "純正AZIK風", table: Named("azik"), about: "純正のAZIKの表。TUINAZIKとは割り当てが一部違う。", ..BASE },
    Preset {
        id: "act",
        name: "ACT風",
        table: Named("act"),
        dvorak: true,
        about: "Dvorak配列の拡張ローマ字ACT (701規則)。QWERTYのキーボードではDvorakとして読み替える。",
        ..BASE
    },
    Preset { id: "iwnn", name: "iWnn IME風", about: "文脈の読み取りを強め、絵文字・顔文字の候補も出す。標準のローマ字。", ..BASE },
    Preset {
        id: "ajax",
        name: "Ajax IME風",
        live: false,
        learn: false,
        emoji: false,
        about: "学習せず、絵文字・顔文字の候補も出さない質素な組み合わせ。標準のローマ字 (原典の表は利用条件の都合で入れていない)。",
        ..BASE
    },
    Preset {
        id: "ddskk",
        name: "ddskk風",
        live: false,
        predict: false,
        about: "ライブ変換も予測もない素の変換。大文字で送り仮名を示すSKKの入力方式そのものは再現しない。",
        ..BASE
    },
    Preset {
        id: "vje",
        name: "VJE風",
        table: Named("vje"),
        live: false,
        typo: false,
        emoji: false,
        about: "ライブ変換も直しもなく、絵文字・顔文字も出さない骨太な変換。ローマ字の表は、かわせみver.1の「VJEタイプ」(ca→か・ci→し・cu→きゅ)。",
        ..BASE
    },
    Preset {
        id: "matsutake",
        name: "松茸風",
        live: false,
        learn: false,
        typo: false,
        emoji: false,
        about: "学習すらしない。もしかして候補も絵文字・顔文字もない、変換だけの組み合わせ。",
        ..BASE
    },
];

pub fn find(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// いまの設定と同じ組み合わせのプリセット。tableは表の名前 ("standard" = 標準のローマ字)。
pub struct Current<'a> {
    pub table: &'a str,
    pub live: bool,
    pub learn: bool,
    pub typo: bool,
    pub emoji: bool,
    pub predict: bool,
    pub atok_keys: bool,
    pub dvorak: bool,
}

impl Preset {
    pub fn matches(&self, c: &Current) -> bool {
        let table_ok = match self.table {
            Keep => true,
            Standard => c.table == "standard",
            Named(n) => c.table == n,
        };
        table_ok
            && self.live == c.live
            && self.learn == c.learn
            && self.typo == c.typo
            && self.emoji == c.emoji
            && self.predict == c.predict
            && self.atok_keys == c.atok_keys
            && self.dvorak == c.dvorak
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_named_table_exists() {
        let names: Vec<String> = crate::romaji::bundled_tables().into_iter().map(|(n, _)| n).collect();
        for p in PRESETS {
            if let Named(n) = p.table {
                assert!(names.iter().any(|x| x == n), "{} の表 {n} が無い", p.name);
            }
        }
        let mut ids: Vec<&str> = PRESETS.iter().map(|p| p.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 18);
    }
}
