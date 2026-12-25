//! 確定の取り消し (Ctrl+Backspace、本家2.874)。直前に確定した文を、その文の頭から未確定に戻す。
//! 戻したまま続けて押すと、前の確定分まで1つずつ広げる。

use super::*;
use std::cell::Cell;
use std::rc::Rc;
use tzk_core::undo;

/// 文の頭を探すのに読む長さ
const READ_MAX: usize = 4096;

/// カーソルの前 (未確定の文があれば、その前) の文を、最大 max 字読む。文を選んでいる時と、読めない入力欄ではNone。
fn before(ctx: &ITfContext, tid: u32, comp: Option<ITfComposition>, max: usize) -> Option<Vec<u16>> {
    let got = Rc::new(RefCell::new(None));
    let (g2, c2) = (got.clone(), ctx.clone());
    let _ = edit(ctx, tid, false, move |ec| unsafe {
        let r = match &comp {
            Some(c) => c.GetRange()?,
            None => match selection(&c2, ec) {
                Some(r) if r.IsEmpty(ec)?.as_bool() => r,
                _ => return Ok(()),
            },
        };
        let r = r.Clone()?;
        r.Collapse(ec, TF_ANCHOR_START)?;
        let mut moved = 0;
        r.ShiftStart(ec, -(max as i32), &mut moved, std::ptr::null())?;
        if moved != 0 {
            *g2.borrow_mut() = Some(wide(&range_text(ec, &r, max + 8)));
        }
        Ok(())
    });
    let t = got.borrow_mut().take();
    t
}

impl TextService {
    /// 確定を取り消せる時の、文書から取り出す文。改行も含めて、文書にある通り。
    fn undo_target(&self, ctx: &ITfContext) -> Option<String> {
        let (tid, comp, now, last) = {
            let st = self.st.borrow();
            let undone = st.composer.is_undone();
            if !undone && !st.composer.is_empty() {
                return None;
            }
            let now = if undone { st.composer.view(&shared::config()).text } else { String::new() };
            (st.tid, st.composition.clone().filter(|_| undone), now, st.recent.last()?.0.clone())
        };
        if comp.is_some() {
            // 広げるのは、すぐ前が1つ前に確定した文の時だけ
            let n = last.encode_utf16().count();
            return before(ctx, tid, comp, n).filter(|t| *t == wide(&last)).map(|_| last + &now);
        }
        let t = before(ctx, tid, None, READ_MAX)?;
        let at = undo::start(&t, &last)?;
        Some(String::from_utf16_lossy(&t[at..]))
    }

    /// 押したキーを確定の取り消しに使うか。
    pub(super) fn can_undo(&self) -> bool {
        let ctx = self.st.borrow().key_ctx.clone();
        ctx.is_some_and(|c| self.undo_target(&c).is_some())
    }

    pub(super) fn undo_commit(this: &ComObject<TextService>, ctx: &ITfContext) {
        refine::cancel();
        let Some(target) = this.undo_target(ctx) else { return };
        let (tid, comp) = {
            let st = this.st.borrow();
            (st.tid, st.composition.clone())
        };
        let extend = comp.is_some();
        let done = Rc::new(Cell::new(false));
        let (d2, c2, me) = (done.clone(), ctx.clone(), this.clone());
        let t2 = target.clone();
        let _ = edit(ctx, tid, true, move |ec| unsafe {
            let r = match &comp {
                Some(c) => c.GetRange()?,
                None => match selection(&c2, ec) {
                    Some(r) => r,
                    None => return Ok(()),
                },
            };
            let r = r.Clone()?;
            r.Collapse(ec, TF_ANCHOR_END)?;
            let n = t2.encode_utf16().count();
            let mut moved = 0;
            r.ShiftStart(ec, -(n as i32), &mut moved, std::ptr::null())?;
            // 消す前に、本当に対象の文かをもう一度見る
            if range_text(ec, &r, n + 8) != t2 {
                return Ok(());
            }
            if let Some(c) = &comp {
                c.EndComposition(ec)?;
                me.st.borrow_mut().composition = None;
            }
            r.SetText(ec, 0, &[])?;
            if let Ok(prop) = c2.GetProperty(&GUID_PROP_ATTRIBUTE) {
                let _ = prop.Clear(ec, &r);
            }
            r.Collapse(ec, TF_ANCHOR_END)?;
            set_caret(&c2, ec, &r);
            d2.set(true);
            // 消した後の前後の文を、変換の文脈にする
            let (left, right, _) = around(&c2, ec);
            let mut st = me.st.borrow_mut();
            st.left = left;
            st.right = right;
            Ok(())
        });
        if !done.get() {
            return;
        }
        let words = {
            let mut st = this.st.borrow_mut();
            let words = if extend {
                let mut w: Vec<(String, String)> = st.recent.pop().into_iter().collect();
                w.append(&mut st.undone);
                w
            } else {
                // 戻した文は、また確定した時に覚え直す
                let (w, left) = undo::pieces(&undo::join(&wide(&target)), &st.recent);
                st.recent.truncate(left);
                w
            };
            st.undone = words.clone();
            words
        };
        this.services_run(|c, l, r| c.restore(&words, l, r));
        if let Err(e) = Self::flush(this, ctx) {
            log(&format!("undo error {e:?}"));
        }
    }
}
