//! Tuinazookey for Windowsの入力の芯。TSFに依存しない部分 (ローマ字・変換・候補・学習・同梱データ)。

pub mod wire;
pub mod calc;
pub mod charcode;
pub mod cliprules;
pub mod clips;
pub mod compose;
pub mod conjugate;
pub mod data;
pub mod dates;
pub mod extras;
pub mod pos;
pub mod kakizome;
pub mod keymap;
pub mod meaning;
pub mod preset;
pub mod proofread;
pub mod romaji;
pub mod store;
pub mod symbols;
pub mod template;
pub mod text;
pub mod typo_alts;
pub mod undo;
pub mod voicing;

pub use compose::{clause_bounds, Cand, CandKind, CandView, Composer, Config, Heard, Key, ListKind, Misheard, Mods, Services, Span, SpanKind, View};
pub use tzk_kkc::Engine;
pub use tzk_zenz::{Selected, Zenz};

#[cfg(test)]
mod tests;
