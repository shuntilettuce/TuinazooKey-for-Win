// zenz の計算を持たないビルド (ARM64 の DLL)。open が必ず失敗し、変換はエンジンだけで進む。
use crate::{Eval, Selected};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

pub enum Zenz {}

impl Zenz {
    pub fn open(_path: &Path, _threads: i32) -> Result<Zenz, String> {
        Err("このビルドにはzenzの計算が入っていない".into())
    }

    pub fn evaluate(&mut self, _left_ctx: &str, _right_ctx: &str, _reading_hiragana: &str, _candidate: &str) -> Eval {
        match *self {}
    }

    pub fn select(&mut self, _left_ctx: &str, _right_ctx: &str, _reading_hiragana: &str, _nbest: &[String], _limit: usize) -> Selected {
        match *self {}
    }

    #[allow(clippy::too_many_arguments)]
    pub fn select_within(
        &mut self,
        _left_ctx: &str,
        _right_ctx: &str,
        _reading_hiragana: &str,
        _nbest: &[String],
        _limit: usize,
        _budget: Option<Duration>,
        _cancel: Option<&AtomicBool>,
    ) -> Option<Selected> {
        match *self {}
    }
}
