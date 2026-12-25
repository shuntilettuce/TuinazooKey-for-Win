//! 入力中の状態 (Composer) の窓口。変換は常駐の本体に頼み、本体に頼めない時だけこのプロセスの中でする。
//!
//! 本体に頼めば、辞書・モデル・学習はどのアプリでも1つで済む。
//! 本体が無い・落ちた・版が違う時は、このプロセスでComposerを動かす (入力は止めない)。

use tzk_core::compose::{Composer, Key, Mods, Services, View};
use tzk_core::wire::{self, req, Reader, State, Writer};

use crate::ipc::Client;
use crate::shared;

/// 1打鍵の返事を待つ長さ。これを過ぎたら本体をあきらめて、このプロセスで続ける
const CALL_MS: u32 = 4000;
/// 本体につなぎ直す間隔
const RETRY_MS: u128 = 3000;

#[derive(Default)]
pub struct Session {
    local: Composer,
    remote: Option<Client>,
    /// 本体から届いた最後の様子
    cache: State,
    /// 本体を失った時に、未確定だった文を確定として出すための控え
    frozen: Option<String>,
    /// 直前の take_commit が frozen 由来だった
    frozen_taken: bool,
    last_try: Option<std::time::Instant>,
    /// 版が違う本体だった (このプロセスではもう頼まない)
    gave_up: bool,
    /// このプロセスのエンジンを起こした
    warmed: bool,
}

impl Session {
    fn remote_on(&self) -> bool {
        self.remote.is_some()
    }

    /// 入力していない時に、本体につなぐ (まだなら)。
    pub fn connect(&mut self) {
        if self.remote.is_some() || self.gave_up || !self.local.is_empty() {
            return;
        }
        if std::env::var_os("TZK_NO_HOST").is_some() {
            self.fall_back();
            return;
        }
        if self.last_try.map(|t| t.elapsed().as_millis() < RETRY_MS).unwrap_or(false) {
            return;
        }
        self.last_try = Some(std::time::Instant::now());
        let Some(c) = crate::ipc::connect_or_spawn(&crate::ipc::pipe_name()) else {
            shared::log("session: host did not answer, local engine");
            self.fall_back();
            return;
        };
        let mut w = Writer::default();
        w.u8(req::HELLO).u32(wire::PROTO);
        match c.call(&w.0, CALL_MS).and_then(|b| Reader::new(&b).u32()) {
            Some(v) if v == wire::PROTO => {
                shared::log("session: host connected");
                // 本体を失っていた間にこのプロセスで開いたエンジンは、もう使わないので閉じる
                if self.warmed {
                    self.warmed = false;
                    shared::unload_engine();
                    shared::unload_zenz();
                }
                self.remote = Some(c);
                self.cache = State { empty: true, ..Default::default() };
            }
            v => {
                shared::log(&format!("session: host proto {v:?} != {}", wire::PROTO));
                self.gave_up = true;
                self.fall_back();
            }
        }
    }

    /// このプロセスで変換する用意 (エンジンを裏で開く)。
    fn fall_back(&mut self) {
        if !self.warmed {
            self.warmed = true;
            shared::warm_up();
        }
    }

    /// 本体に1つ頼む。だめならNone (本体とは切る)。
    fn ask(&mut self, body: Writer) -> Option<bool> {
        let c = self.remote.as_ref()?;
        let got = c.call(&body.0, CALL_MS).and_then(|b| State::read(&mut Reader::new(&b)));
        match got {
            Some(s) => {
                let ret = s.ret;
                self.keep(s);
                Some(ret)
            }
            None => {
                self.lost("key");
                None
            }
        }
    }

    /// 本体から届いた様子を覚える。前の確定がまだ取られていなければ、つなげる。
    fn keep(&mut self, s: State) {
        let prev = self.cache.commit.take();
        self.cache = s;
        if let Some(p) = prev {
            self.cache.commit = Some(p + self.cache.commit.as_deref().unwrap_or(""));
        }
    }

    /// 本体が落ちた・入れ替わった。いま出している未確定の文は捨てずに、
    /// 「確定した文」として文書に残す (次の flush で書き出す)。
    fn lost(&mut self, at: &str) {
        shared::log(&format!("session: host lost ({at}), freeze composition"));
        let text = self.cache.view.text.clone();
        if !text.is_empty() {
            self.frozen = Some(text);
        }
        self.remote = None;
        self.cache = State::default();
        self.last_try = None;
    }

    /// 頼む。本体を失ったら、打っていた文は確定扱いにして (frozen)、本体を起こし直してから
    /// このキーを新しい本体に頼む。起こせない時だけ None を返し、このプロセスで続ける。
    fn ask_retry(&mut self, body: Writer) -> Option<bool> {
        let bytes = body.0.clone();
        if let Some(r) = self.ask(body) {
            return Some(r);
        }
        // 打っていた文は frozen に移したので、新しい本体ではこのキーから打ち始めになる
        self.connect();
        if self.remote_on() {
            return self.ask(Writer(bytes));
        }
        None
    }

    fn run_local<R>(&mut self, left: &str, right: &str, f: impl FnOnce(&mut Composer, &mut Services) -> R) -> R {
        self.fall_back();
        let cfg = shared::config();
        let table = shared::table();
        let data = shared::data();
        let mut hist = shared::history().lock().unwrap_or_else(|p| p.into_inner());
        let local = &mut self.local;
        let user = shared::user_words_cached();
        shared::with_engine(|engine| {
            shared::with_zenz(cfg.zenz && engine.is_some(), |zenz| {
                let mut svc = Services { engine, data, hist: &mut hist, table: &table, cfg: &cfg, user: &user, left, right, typed: None, zenz, zenz_defer: false };
                f(local, &mut svc)
            })
        })
    }

    pub fn key(&mut self, key: Key, m: Mods, left: &str, right: &str) -> bool {
        let left = &shared::with_profile(left);
        self.connect();
        if self.remote_on() {
            let mut w = Writer::default();
            w.u8(req::KEY).key(key).mods(m).str(left).str(right);
            // 字のほかのキー (スペース・矢印など) は、打っていた文への操作。本体を失って文を確定した後の
            // 新しい入力には渡さない (確定した文の後ろに空白が入るため)
            let acts = !matches!(key, Key::Char(_)) && !self.is_empty();
            if acts {
                if let Some(r) = self.ask(w) {
                    return r;
                }
                self.connect();
                return true;
            }
            if let Some(r) = self.ask_retry(w) {
                return r;
            }
        }
        self.run_local(left, right, |c, svc| c.key(key, m, svc))
    }

    pub fn extra(&mut self, english: bool, left: &str, right: &str) -> bool {
        let left = &shared::with_profile(left);
        if self.remote_on() {
            let mut w = Writer::default();
            w.u8(req::EXTRA).bool(english).str(left).str(right);
            if let Some(r) = self.ask_retry(w) {
                return r;
            }
        }
        self.run_local(left, right, |c, svc| c.extra(english, svc))
    }

    pub fn reconvert(&mut self, reading: &str, left: &str, right: &str) {
        let left = &shared::with_profile(left);
        self.connect();
        if self.remote_on() {
            let mut w = Writer::default();
            w.u8(req::RECONVERT).str(reading).str(left).str(right);
            if self.ask_retry(w).is_some() {
                return;
            }
        }
        self.run_local(left, right, |c, svc| c.reconvert(reading, svc))
    }

    /// 確定した文を未確定に戻す (確定の取り消し)。words は (表記, 読み) の並び。
    pub fn restore(&mut self, words: &[(String, String)], left: &str, right: &str) {
        let left = &shared::with_profile(left);
        self.connect();
        if self.remote_on() {
            let mut w = Writer::default();
            w.u8(req::RESTORE).u32(words.len() as u32);
            for (s, r) in words {
                w.str(s).str(r);
            }
            w.str(left).str(right);
            if self.ask_retry(w).is_some() {
                return;
            }
        }
        self.run_local(left, right, |c, svc| c.restore(words, svc))
    }

    /// 確定の取り消しで戻したまま、まだ何も変えていないか。
    pub fn is_undone(&self) -> bool {
        if self.remote_on() {
            self.cache.undone
        } else {
            self.local.is_undone()
        }
    }

    /// 文節の削除で空になった直後で、まだ取り消せるか。
    pub fn can_uncut(&self) -> bool {
        self.is_empty() && if self.remote_on() { self.cache.uncut } else { self.local.can_uncut() }
    }

    pub fn reset(&mut self) {
        self.local.reset();
        self.frozen = None;
        if self.remote_on() {
            let mut w = Writer::default();
            w.u8(req::RESET);
            let _ = self.ask(w);
            self.cache.commit = None;
        }
    }

    /// 直前の本体の返事が、止まったら zenz に選び直させる物か (取り出して消す)。
    pub fn take_refine_wanted(&mut self) -> bool {
        if self.remote_on() && self.cache.refine == 1 {
            self.cache.refine = 0;
            true
        } else {
            false
        }
    }

    /// 本体に zenz の選び直しを頼む。待てなくてもこのプロセスでは変換し直さない。
    pub fn refine(&mut self, left: &str, right: &str) -> Option<u8> {
        let left = &shared::with_profile(left);
        let c = self.remote.as_ref()?;
        let mut w = Writer::default();
        w.u8(req::REFINE).str(left).str(right);
        let got = c.call(&w.0, CALL_MS).and_then(|b| State::read(&mut Reader::new(&b)));
        match got {
            Some(s) => {
                let refine = s.refine;
                self.keep(s);
                Some(refine)
            }
            None => {
                self.lost("refine");
                None
            }
        }
    }

    /// 音声入力を頼む (wire::voice::op)。返事は段階・知らせ・聞き取っている文。
    /// 聞き取るのは本体だけがする。本体が無い時はNone。
    pub fn voice(&mut self, what: u8, left: &str, right: &str) -> Option<(u8, u8, String)> {
        if what == wire::voice::op::START {
            self.connect();
        }
        let left = &shared::with_profile(left);
        let c = self.remote.as_ref()?;
        let mut w = Writer::default();
        w.u8(req::VOICE).u8(what).str(left).str(right);
        let got = c.call(&w.0, CALL_MS).and_then(|b| {
            let mut r = Reader::new(&b);
            let head = (r.u8()?, r.u8()?, r.str()?);
            Some((head, State::read(&mut r)?))
        });
        match got {
            Some((head, s)) => {
                self.keep(s);
                Some(head)
            }
            None => {
                self.lost("voice");
                None
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        if self.remote_on() {
            // empty の印だけでなく、実際に未確定の文が無いことも見る
            // (確定直後に印が古いままだと、再変換などが「打っている途中」扱いになる)
            self.cache.empty && self.cache.view.text.is_empty() && self.cache.view.reading.is_empty()
        } else {
            self.local.is_empty()
        }
    }

    pub fn is_converting(&self) -> bool {
        if self.remote_on() {
            self.cache.converting
        } else {
            self.local.is_converting()
        }
    }

    pub fn take_commit(&mut self) -> Option<String> {
        self.frozen_taken = false;
        if let Some(f) = self.frozen.take() {
            // 本体を失う直前に打っていた文。確定として先に出す。
            // そのあとに、このキーで (つなぎ直した本体か、このプロセスが) 作った確定を続ける。
            // 本体を失った時に cache は空にしてあるので、cache に入っているのは新しい本体の様子。
            // その未確定 (このキーで打ち始めた字) は消さずに残す。
            let c = self.cache.commit.take();
            let l = self.local.take_commit();
            if !self.remote_on() {
                self.cache.view = View::default();
                self.cache.empty = true;
            }
            self.frozen_taken = true;
            let mut out = f;
            if let Some(c) = c {
                out.push_str(&c);
            }
            if let Some(l) = l {
                out.push_str(&l);
            }
            return Some(out);
        }
        if self.remote_on() {
            self.cache.commit.take()
        } else {
            self.local.take_commit()
        }
    }

    /// 直前に take_commit が返した物が「本体を失った時の未確定文」だったか
    pub fn was_frozen(&self) -> bool {
        self.frozen_taken
    }

    pub fn last_reading(&self) -> String {
        if self.remote_on() {
            self.cache.last_reading.clone()
        } else {
            self.local.last_reading().to_string()
        }
    }

    pub fn view(&self, cfg: &tzk_core::compose::Config) -> View {
        if self.remote_on() {
            self.cache.view.clone()
        } else {
            self.local.view(cfg)
        }
    }
}

impl Session {
    /// 試験用: つないでいる本体のプロセスを落とす。
    pub fn kill_host_for_test(&self) {
        if let Some(c) = &self.remote {
            c.kill_server();
        }
    }
}
