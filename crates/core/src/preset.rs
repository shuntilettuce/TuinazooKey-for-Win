//! 打鍵方式のプリセット (Mac版TuinazooKeyの18種)。
//!
//! 1つのプリセットは、ライブ変換とその安定化・ローマ字の表・学習・句読点での区切り・もしかして候補・絵文字と顔文字の候補・文節のキー操作 (ATOK式)・
//! Dvorakの読み替えの組み合わせ。キーの割り当てそのものは変えない (ATOK風の文節キーだけはATOK式に切り替わる)。
//! 中身は本家2.797が当てる値と同じ。予測変換の設定は、本家と同じくどのプリセットも変えない。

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

/// 履歴学習の3通り (本家2.797と同じ)。設定の値は順に "1"・"0"・"2"。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Learn {
    /// 学習する
    On,
    /// 学習を停止: 新しく覚えない。覚えた語は候補に出す
    Stop,
    /// 学習を無視: 覚えず、覚えた語も候補に出さない
    Ignore,
}

impl Learn {
    pub fn value(self) -> &'static str {
        match self {
            Learn::On => "1",
            Learn::Stop => "0",
            Learn::Ignore => "2",
        }
    }

    pub fn from_value(v: Option<&str>) -> Learn {
        match v {
            Some("0") | Some("false") => Learn::Stop,
            Some("2") => Learn::Ignore,
            _ => Learn::On,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub table: TableChoice,
    pub live: bool,
    /// ライブ変換の安定化
    pub stable: bool,
    pub learn: Learn,
    pub typo: bool,
    pub emoji: bool,
    pub atok_keys: bool,
    pub dvorak: bool,
    /// 句読点で文を区切る
    pub punct_commit: bool,
    pub about: &'static str,
}

const BASE: Preset = Preset {
    id: "",
    name: "",
    table: TableChoice::Standard,
    live: true,
    stable: true,
    learn: Learn::On,
    typo: true,
    emoji: true,
    atok_keys: false,
    dvorak: false,
    punct_commit: false,
    about: "",
};

use TableChoice::*;

pub const PRESETS: [Preset; 18] = [
    Preset {
        id: "tuinazookey",
        name: "TuinazooKey標準",
        table: Keep,
        about: "ライブ変換と文脈変換を使い、句読点では区切りません。ローマ字テーブルは変更しません。",
        ..BASE
    },
    Preset { id: "azookey", name: "azooKey風", typo: false, about: "本家azooKeyの既定。標準ローマ字で、もしかして候補を出しません。", ..BASE },
    Preset {
        id: "google",
        name: "Google日本語入力風",
        table: Named("mozc"),
        punct_commit: true,
        about: "ライブ変換を使い、学習を強めにします。ローマ字テーブルはMozcの公開テーブルです。",
        ..BASE
    },
    Preset {
        id: "msime",
        name: "MS-IME風",
        table: Named("msime"),
        live: false,
        stable: false,
        about: "ライブ変換を使わず、スペースで変換します。ローマ字テーブルは「日本語IME 2010ローマ字・かな対応表」にkwa→くぁ を足したものです。",
        ..BASE
    },
    Preset { id: "mac", name: "Mac日本語入力風", table: Named("mac"), punct_commit: true, about: "ライブ変換を使います。ローマ字テーブルはmacOSの純正のルールです。", ..BASE },
    Preset {
        id: "kotoeri",
        name: "ことえり風",
        table: Named("kotoeri"),
        live: false,
        stable: false,
        about: "ライブ変換のない素朴な変換です。ローマ字テーブルは、かわせみver.1の「ことえりタイプ」です。",
        ..BASE
    },
    Preset {
        id: "atok",
        name: "ATOK風",
        table: Named("atok"),
        atok_keys: true,
        live: false,
        stable: false,
        punct_commit: true,
        about: "ライブ変換を使いません。矢印キーで文節の長さを変え、Shift＋矢印キーで文節を移ります。ローマ字テーブルはATOK12の対応表（ye→いぇ は現行のATOKに合わせた）。",
        ..BASE
    },
    Preset {
        id: "kawasemi",
        name: "かわせみ風",
        table: Named("kawasemi"),
        live: false,
        stable: false,
        punct_commit: true,
        about: "辞書の変換が中心の軽い設定です。ローマ字テーブルは、かわせみver.1の「標準タイプ」（nnで「ん」）。",
        ..BASE
    },
    Preset {
        id: "egbridge",
        name: "EGBRIDGE風",
        table: Named("egbridge"),
        live: false,
        stable: false,
        punct_commit: true,
        about: "ライブ変換なしで、辞書と学習を中心にします。ローマ字テーブルは、かわせみver.1の「EGBRIDGE11タイプ」です。",
        ..BASE
    },
    Preset {
        id: "copilot",
        name: "Copilot Keyboard風",
        table: Named("msime"),
        stable: false,
        punct_commit: true,
        about: "ライブ変換と文脈変換を全部使います。ローマ字テーブルはMS-IMEと同じです。変換はこのPCの中で終わります。",
        ..BASE
    },
    Preset {
        id: "mozc",
        name: "Mozc風",
        table: Named("mozc"),
        learn: Learn::Stop,
        punct_commit: true,
        about: "Mozcの空気です。覚えた語は候補に出しますが、新しくは覚えません。ローマ字テーブルはMozcの公開テーブルです。",
        ..BASE
    },
    Preset { id: "azik", name: "純正AZIK風", table: Named("azik"), about: "純正のAZIKテーブルです。TUINAZIKとは割り当てが一部異なります。", ..BASE },
    Preset {
        id: "act",
        name: "ACT風",
        table: Named("act"),
        dvorak: true,
        punct_commit: true,
        about: "Dvorak配列の拡張ローマ字ACT（701規則）です。QWERTYのキーボードではDvorakとして読み替えます。",
        ..BASE
    },
    Preset { id: "iwnn", name: "iWnn IME風", about: "文脈の読み取りを強め、絵文字・顔文字の候補も出します。標準ローマ字です。", ..BASE },
    Preset {
        id: "ajax",
        name: "Ajax IME風",
        live: false,
        stable: false,
        learn: Learn::Ignore,
        emoji: false,
        about: "学習せず、絵文字・顔文字の候補も出さない質素な組み合わせです。標準ローマ字です（原典のテーブルは利用条件の都合で入れていません）。",
        ..BASE
    },
    Preset {
        id: "ddskk",
        name: "ddskk風",
        live: false,
        stable: false,
        typo: false,
        emoji: false,
        about: "ライブ変換も推測もない素の変換です。大文字で送り仮名を示すSKKの入力方式そのものは再現しません。",
        ..BASE
    },
    Preset {
        id: "vje",
        name: "VJE風",
        table: Named("vje"),
        live: false,
        stable: false,
        emoji: false,
        about: "ライブ変換がなく、絵文字・顔文字も出さない骨太な変換です。ローマ字テーブルは、かわせみver.1の「VJEタイプ」（ca→か・ci→し・cu→きゅ）です。",
        ..BASE
    },
    Preset {
        id: "matsutake",
        name: "松茸風",
        live: false,
        stable: false,
        learn: Learn::Ignore,
        typo: false,
        emoji: false,
        about: "学習すらしません。もしかして候補も絵文字・顔文字もない、変換だけの組み合わせです。",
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
    pub stable: bool,
    pub learn: Learn,
    pub typo: bool,
    pub emoji: bool,
    pub atok_keys: bool,
    pub dvorak: bool,
    pub punct_commit: bool,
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
            && self.stable == c.stable
            && self.punct_commit == c.punct_commit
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
