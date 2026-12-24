//! デバッグウィンドウ (設定「デバッグウィンドウを有効化」)。
//!
//! 本家と同じく、候補を選んでいる時にdを打つと、候補ウィンドウの中身が直近の記録 (新しい順に100件) に替わり、Dで候補に戻る。
//! 記録するのは、打ったキー・かかった時間・読み・文脈・確定した文。このプログラムの中だけに置き、ファイルには書かない。

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use tzk_core::{Cand, CandView, ListKind};

const MAX: usize = 100;
/// 1行に出す字数
const LINE: usize = 60;

thread_local! {
    static LOG: RefCell<VecDeque<String>> = const { RefCell::new(VecDeque::new()) };
    static SHOWN: Cell<bool> = const { Cell::new(false) };
}

pub fn on() -> bool {
    crate::settings::bool_of("debug_window", false)
}

/// 記録を足す。設定がオフの時は、文も作らない。
pub fn add(f: impl FnOnce() -> String) {
    if !on() {
        return;
    }
    let s = f().replace(['\n', '\r'], " ");
    LOG.with(|l| {
        let mut l = l.borrow_mut();
        l.push_front(s);
        l.truncate(MAX);
    });
}

pub fn show(v: bool) {
    SHOWN.set(v);
}

pub fn shown() -> bool {
    SHOWN.get() && on()
}

/// 記録を出している間の、候補ウィンドウの中身。選んでいる行と見えている先頭は、候補の一覧と同じ番号にする。
pub fn view(real: &CandView) -> Option<CandView> {
    if !shown() {
        return None;
    }
    let items: Vec<Cand> = LOG.with(|l| l.borrow().iter().map(|s| Cand { text: s.chars().take(LINE).collect(), ..Cand::default() }).collect());
    if items.is_empty() {
        return None;
    }
    let page = real.page_size.max(1);
    let sel = real.sel.min(items.len() - 1);
    let top = real.top.min(items.len().saturating_sub(page)).min(sel);
    Some(CandView { items, sel, top, page_size: page, title: String::new(), foot: "Shift+D：候補に戻る".into(), grouped: false, kind: ListKind::Tools })
}
