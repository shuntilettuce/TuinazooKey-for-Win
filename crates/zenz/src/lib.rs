// zenz-v3.2-small による候補の評価。
//
// 計算は llama.cpp でする (llama.rs)。同梱の llama.cpp は MSVC で ARM64 用にビルドできないので、
// ARM64 の DLL には計算を入れない (none.rs)。ARM の PC でも、zenz は x64 の本体の中で動く。
#[cfg(not(target_arch = "aarch64"))]
mod llama;
#[cfg(not(target_arch = "aarch64"))]
pub use llama::Zenz;
#[cfg(target_arch = "aarch64")]
mod none;
#[cfg(target_arch = "aarch64")]
pub use none::Zenz;

// 候補評価の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Eval {
    // モデルの予測が候補のトークン列 (末尾の EOS を含む) と全部一致した。
    Pass,
    // prefix の位置でモデルは別のトークンを選んだ。prefix は候補の先頭から
    // 食い違ったトークンの直前までの文字列に、モデルが選んだトークンの文字列を足したもの。
    FixRequired { prefix: String },
    // 候補の途中でモデルが EOS を選んだ。text はそこまでの候補の文字列。
    WholeResult { text: String },
}

// select の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selected {
    // 採用した文字列。
    pub text: String,
    // nbest の何番目を採用したか。モデルの生成や greedy の続きを使った場合は None。
    pub from_nbest: Option<usize>,
    // モデルを評価した回数。
    pub evaluations: usize,
}
