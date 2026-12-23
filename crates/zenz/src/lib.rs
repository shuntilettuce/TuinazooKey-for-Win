// zenz-v3.2-small (GPT-2, GGUF) を llama.cpp (b4846) で動かし、
// azooKey の Zenzai 候補評価と同じ手順で候補を検証する。
//
// Zenz は llama_model と llama_context を持つ。単一スレッドで使う前提で、
// Send/Sync にはしていない。
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};
use std::sync::Once;
use std::time::{Duration, Instant};

mod ffi {
    use super::{c_char, c_int, c_void};

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub union LlamaModelKvOverrideValue {
        pub val_i64: i64,
        pub val_f64: f64,
        pub val_bool: bool,
        pub val_str: [c_char; 128],
    }

    #[repr(C)]
    pub struct LlamaModelKvOverride {
        pub tag: c_int,
        pub key: [c_char; 128],
        pub value: LlamaModelKvOverrideValue,
    }

    impl LlamaModelKvOverride {
        pub fn zeroed() -> Self {
            LlamaModelKvOverride {
                tag: 0,
                key: [0; 128],
                value: LlamaModelKvOverrideValue { val_i64: 0 },
            }
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    #[allow(dead_code)]
    pub struct LlamaModelParams {
        pub devices: *mut *mut c_void,
        pub n_gpu_layers: i32,
        pub split_mode: c_int,
        pub main_gpu: i32,
        pub tensor_split: *const f32,
        pub progress_callback: *mut c_void,
        pub progress_callback_user_data: *mut c_void,
        pub kv_overrides: *const LlamaModelKvOverride,
        pub vocab_only: bool,
        pub use_mmap: bool,
        pub use_mlock: bool,
        pub check_tensors: bool,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    #[allow(dead_code)]
    pub struct LlamaContextParams {
        pub n_ctx: u32,
        pub n_batch: u32,
        pub n_ubatch: u32,
        pub n_seq_max: u32,
        pub n_threads: i32,
        pub n_threads_batch: i32,
        pub rope_scaling_type: c_int,
        pub pooling_type: c_int,
        pub attention_type: c_int,
        pub rope_freq_base: f32,
        pub rope_freq_scale: f32,
        pub yarn_ext_factor: f32,
        pub yarn_attn_factor: f32,
        pub yarn_beta_fast: f32,
        pub yarn_beta_slow: f32,
        pub yarn_orig_ctx: u32,
        pub defrag_thold: f32,
        pub cb_eval: *mut c_void,
        pub cb_eval_user_data: *mut c_void,
        pub type_k: c_int,
        pub type_v: c_int,
        pub logits_all: bool,
        pub embeddings: bool,
        pub offload_kqv: bool,
        pub flash_attn: bool,
        pub no_perf: bool,
        pub abort_callback: *mut c_void,
        pub abort_callback_data: *mut c_void,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    #[allow(dead_code)]
    pub struct LlamaBatch {
        pub n_tokens: i32,
        pub token: *mut i32,
        pub embd: *mut f32,
        pub pos: *mut i32,
        pub n_seq_id: *mut i32,
        pub seq_id: *mut *mut i32,
        pub logits: *mut i8,
    }

    pub type LlamaLogCallback = Option<unsafe extern "C" fn(c_int, *const c_char, *mut c_void)>;

    extern "C" {
        pub fn llama_log_set(log_callback: LlamaLogCallback, user_data: *mut c_void);
        pub fn llama_backend_init();
        pub fn llama_model_default_params() -> LlamaModelParams;
        pub fn llama_context_default_params() -> LlamaContextParams;
        pub fn llama_model_load_from_file(
            path_model: *const c_char,
            params: LlamaModelParams,
        ) -> *mut c_void;
        pub fn llama_model_free(model: *mut c_void);
        pub fn llama_init_from_model(
            model: *mut c_void,
            params: LlamaContextParams,
        ) -> *mut c_void;
        pub fn llama_free(ctx: *mut c_void);
        pub fn llama_model_get_vocab(model: *const c_void) -> *const c_void;
        pub fn llama_vocab_n_tokens(vocab: *const c_void) -> i32;
        pub fn llama_vocab_bos(vocab: *const c_void) -> i32;
        pub fn llama_vocab_eos(vocab: *const c_void) -> i32;
        pub fn llama_tokenize(
            vocab: *const c_void,
            text: *const c_char,
            text_len: i32,
            tokens: *mut i32,
            n_tokens_max: i32,
            add_special: bool,
            parse_special: bool,
        ) -> i32;
        pub fn llama_token_to_piece(
            vocab: *const c_void,
            token: i32,
            buf: *mut c_char,
            length: i32,
            lstrip: i32,
            special: bool,
        ) -> i32;
        pub fn llama_batch_init(n_tokens: i32, embd: i32, n_seq_max: i32) -> LlamaBatch;
        pub fn llama_batch_free(batch: LlamaBatch);
        pub fn llama_decode(ctx: *mut c_void, batch: LlamaBatch) -> i32;
        pub fn llama_get_logits_ith(ctx: *mut c_void, i: i32) -> *mut f32;
        pub fn llama_kv_cache_seq_rm(
            ctx: *mut c_void,
            seq_id: i32,
            p0: i32,
            p1: i32,
        ) -> bool;
    }
}

use ffi::LlamaBatch;

const N_CTX: usize = 512;
const N_BATCH: i32 = 512;
const N_UBATCH: u32 = 64;

static BACKEND_INIT: Once = Once::new();

// llama.cpp のログを stderr に出さない。
unsafe extern "C" fn silent_log(_level: c_int, _text: *const c_char, _user_data: *mut c_void) {}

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

// 計算を途中でやめる印。PCが重いと1回の decode が何秒もかかることがあるので、
// ggml が計算の節目ごとに見に来て、時間切れか取り消しならそこでやめる。
struct Stop {
    base: Instant,
    // base からのマイクロ秒。0 なら時間の上限なし
    until: AtomicU64,
    cancel: AtomicPtr<AtomicBool>,
}

impl Stop {
    fn new() -> Box<Stop> {
        Box::new(Stop { base: Instant::now(), until: AtomicU64::new(0), cancel: AtomicPtr::new(std::ptr::null_mut()) })
    }

    fn set(&self, budget: Option<Duration>, cancel: Option<&AtomicBool>) {
        let until = budget.map(|d| (self.base.elapsed() + d).as_micros() as u64).unwrap_or(0);
        self.until.store(until, Ordering::Relaxed);
        self.cancel.store(cancel.map(|c| c as *const AtomicBool as *mut AtomicBool).unwrap_or(std::ptr::null_mut()), Ordering::Relaxed);
    }

    fn hit(&self) -> bool {
        let until = self.until.load(Ordering::Relaxed);
        if until != 0 && self.base.elapsed().as_micros() as u64 >= until {
            return true;
        }
        let c = self.cancel.load(Ordering::Relaxed);
        // set で渡した参照は、選び終わって set(None, None) に戻すまで生きている
        !c.is_null() && unsafe { (*c).load(Ordering::Relaxed) }
    }
}

unsafe extern "C" fn stop_callback(data: *mut c_void) -> bool {
    (*(data as *const Stop)).hit()
}

// 空白を全角空白に置き換え、改行を消す。azooKey の ZenzContext.preprocessText と同じ。
fn preprocess(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            ' ' => out.push('\u{3000}'),
            '\n' => {}
            _ => out.push(ch),
        }
    }
    out
}

// 読みのひらがなをカタカナにする。
fn to_katakana(text: &str) -> String {
    text.chars()
        .map(|c| {
            let u = c as u32;
            if (0x3041..=0x3096).contains(&u) {
                char::from_u32(u + 0x60).unwrap_or(c)
            } else if u == 0x309D {
                '\u{30FD}'
            } else if u == 0x309E {
                '\u{30FE}'
            } else {
                c
            }
        })
        .collect()
}

fn suffix_chars(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        text.to_string()
    } else {
        text.chars().skip(count - max).collect()
    }
}

fn prefix_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

// zenz-v3 の候補評価プロンプト。空の左文脈・右文脈はタグごと省く。
fn build_prompt(left_ctx: &str, right_ctx: &str, reading_hiragana: &str) -> String {
    let left = suffix_chars(left_ctx, 40);
    let right = prefix_chars(right_ctx, 40);
    let mut prompt = String::new();
    if !left.is_empty() {
        prompt.push('\u{EE02}');
        prompt.push_str(&left);
    }
    if !right.is_empty() {
        prompt.push('\u{EE07}');
        prompt.push_str(&right);
    }
    prompt.push('\u{EE00}');
    prompt.push_str(&to_katakana(reading_hiragana));
    prompt.push('\u{EE01}');
    prompt
}

pub struct Zenz {
    model: *mut c_void,
    ctx: *mut c_void,
    vocab: *const c_void,
    batch: LlamaBatch,
    n_vocab: i32,
    bos: i32,
    eos: i32,
    // 直前に decode したトークン列。次の decode で共通接頭辞の長さを求めるのに使う。
    prev_tokens: Vec<i32>,
    // ggml に渡した印。ctx より長く生きる (Drop で ctx を先に閉じる)
    stop: Box<Stop>,
}

#[cfg(target_arch = "x86_64")]
fn cpu_has(f: &str) -> bool {
    match f {
        "avx2" => is_x86_feature_detected!("avx2"),
        "fma" => is_x86_feature_detected!("fma"),
        "f16c" => is_x86_feature_detected!("f16c"),
        "bmi2" => is_x86_feature_detected!("bmi2"),
        _ => false,
    }
}

impl Zenz {
    // モデルを読み込み、候補評価用のコンテキストを作る。
    // threads は生成とバッチ処理の両方に使うスレッド数。
    pub fn open(path: &Path, threads: i32) -> Result<Zenz, String> {
        if !path.is_file() {
            return Err(format!("モデルファイルが見つからない: {}", path.display()));
        }
        // x64のggmlはAVX2などの命令を前提にビルドしてある。無いCPUで呼ぶと本体ごと落ちるので、開く前に断る
        #[cfg(target_arch = "x86_64")]
        if !["avx2", "fma", "f16c", "bmi2"].iter().all(|f| cpu_has(f)) {
            return Err("CPUがAVX2に対応していない".into());
        }
        let cpath = CString::new(path.to_string_lossy().as_bytes())
            .map_err(|_| "モデルパスに NUL 文字が含まれている".to_string())?;

        BACKEND_INIT.call_once(|| unsafe {
            ffi::llama_log_set(Some(silent_log), std::ptr::null_mut());
            ffi::llama_backend_init();
        });

        // zenz の GGUF は tokenizer.ggml.pre に gpt2-small-japanese-char を持つが、
        // 上流の llama.cpp b4846 はこの名前を知らない。azooKey の llama.cpp フォークでは
        // この pre-tokenizer を GPT-2 と同じ正規表現で扱っているので、読み込み時だけ
        // gpt-2 に上書きする。
        //
        // GGUF の bos_token_id=1 / eos_token_id=2 も、azooKey のフォーク (gpt2 の既定値を
        // 使う) とはずれている。フォークと同じく <s>(2) を BOS、</s>(3) を EOS にする。
        let mut overrides = [
            ffi::LlamaModelKvOverride::zeroed(),
            ffi::LlamaModelKvOverride::zeroed(),
            ffi::LlamaModelKvOverride::zeroed(),
            ffi::LlamaModelKvOverride::zeroed(),
        ];
        {
            let set_str = |ov: &mut ffi::LlamaModelKvOverride, key: &[u8], value: &[u8]| {
                for (i, &b) in key.iter().enumerate() {
                    ov.key[i] = b as c_char;
                }
                let mut val_str = [0 as c_char; 128];
                for (i, &b) in value.iter().enumerate() {
                    val_str[i] = b as c_char;
                }
                ov.tag = 3; // LLAMA_KV_OVERRIDE_TYPE_STR
                ov.value = ffi::LlamaModelKvOverrideValue { val_str };
            };
            let set_int = |ov: &mut ffi::LlamaModelKvOverride, key: &[u8], value: i64| {
                for (i, &b) in key.iter().enumerate() {
                    ov.key[i] = b as c_char;
                }
                ov.tag = 0; // LLAMA_KV_OVERRIDE_TYPE_INT
                ov.value = ffi::LlamaModelKvOverrideValue { val_i64: value };
            };
            set_str(&mut overrides[0], b"tokenizer.ggml.pre", b"gpt-2");
            set_int(&mut overrides[1], b"tokenizer.ggml.bos_token_id", 2);
            set_int(&mut overrides[2], b"tokenizer.ggml.eos_token_id", 3);
        }

        let model = unsafe {
            let mut params = ffi::llama_model_default_params();
            params.n_gpu_layers = 0;
            params.use_mmap = true;
            params.kv_overrides = overrides.as_ptr();
            ffi::llama_model_load_from_file(cpath.as_ptr(), params)
        };
        if model.is_null() {
            return Err(format!("モデルの読み込みに失敗: {}", path.display()));
        }

        let vocab = unsafe { ffi::llama_model_get_vocab(model) };
        if vocab.is_null() {
            unsafe {
                ffi::llama_model_free(model);
            }
            return Err("語彙の取得に失敗".to_string());
        }

        let threads = threads.max(1);
        let stop = Stop::new();
        let ctx = unsafe {
            let mut params = ffi::llama_context_default_params();
            params.n_ctx = N_CTX as u32;
            params.n_batch = N_BATCH as u32;
            params.n_ubatch = N_UBATCH;
            params.n_threads = threads;
            params.n_threads_batch = threads;
            params.flash_attn = true;
            params.no_perf = true;
            params.abort_callback = stop_callback as unsafe extern "C" fn(*mut c_void) -> bool as *mut c_void;
            params.abort_callback_data = &*stop as *const Stop as *mut c_void;
            ffi::llama_init_from_model(model, params)
        };
        if ctx.is_null() {
            unsafe {
                ffi::llama_model_free(model);
            }
            return Err("コンテキストの作成に失敗".to_string());
        }

        let batch = unsafe { ffi::llama_batch_init(N_BATCH, 0, 1) };
        if batch.token.is_null() {
            unsafe {
                ffi::llama_free(ctx);
                ffi::llama_model_free(model);
            }
            return Err("バッチの作成に失敗".to_string());
        }

        let n_vocab = unsafe { ffi::llama_vocab_n_tokens(vocab) };
        let bos = unsafe { ffi::llama_vocab_bos(vocab) };
        let eos = unsafe { ffi::llama_vocab_eos(vocab) };

        Ok(Zenz {
            model,
            ctx,
            vocab,
            batch,
            n_vocab,
            bos,
            eos,
            prev_tokens: Vec::new(),
            stop,
        })
    }

    // テキストをトークン列にする。add_special には false を渡す。
    fn tokenize_text(&self, text: &str) -> Vec<i32> {
        if text.is_empty() {
            return Vec::new();
        }
        let bytes = text.as_bytes();
        let call = |tokens: &mut Vec<i32>| unsafe {
            ffi::llama_tokenize(
                self.vocab,
                bytes.as_ptr() as *const c_char,
                bytes.len() as i32,
                tokens.as_mut_ptr(),
                tokens.len() as i32,
                false,
                false,
            )
        };
        let mut tokens = vec![0i32; bytes.len() + 1];
        let n = call(&mut tokens);
        let n = if n < 0 {
            let need = (-n) as usize;
            tokens.resize(need.max(1), 0);
            call(&mut tokens)
        } else {
            n
        };
        if n <= 0 {
            Vec::new()
        } else {
            tokens.truncate(n as usize);
            tokens
        }
    }

    // 1 トークンをバイト列にする。azooKey と同じく special は false。
    fn token_to_piece(&self, token: i32) -> Vec<u8> {
        let mut buf = [0u8; 16];
        let n = unsafe {
            ffi::llama_token_to_piece(
                self.vocab,
                token,
                buf.as_mut_ptr() as *mut c_char,
                buf.len() as i32,
                0,
                false,
            )
        };
        if n >= 0 {
            return buf[..n as usize].to_vec();
        }
        let need = (-n) as usize;
        let mut buf = vec![0u8; need.max(1)];
        let n = unsafe {
            ffi::llama_token_to_piece(
                self.vocab,
                token,
                buf.as_mut_ptr() as *mut c_char,
                buf.len() as i32,
                0,
                false,
            )
        };
        if n <= 0 {
            Vec::new()
        } else {
            buf[..n as usize].to_vec()
        }
    }

    fn tokens_to_bytes(&self, tokens: &[i32]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for &token in tokens {
            bytes.extend(self.token_to_piece(token));
        }
        bytes
    }

    fn decode_tokens(&self, tokens: &[i32]) -> String {
        String::from_utf8_lossy(&self.tokens_to_bytes(tokens)).into_owned()
    }

    // tokens を decode し、logits_start 以降の位置の logits を計算する。
    // KV キャッシュは前回のトークン列との共通接頭辞までを再利用する。
    // 返り値はバッチの先頭が tokens の何番目に対応するか。
    fn decode_for_logits(&mut self, tokens: &[i32], logits_start: usize) -> Option<usize> {
        if tokens.is_empty() || logits_start >= tokens.len() || tokens.len() > N_CTX {
            self.prev_tokens.clear();
            return None;
        }
        let common = self
            .prev_tokens
            .iter()
            .zip(tokens.iter())
            .take_while(|(a, b)| a == b)
            .count();
        let prefix = common.min(logits_start);
        unsafe {
            ffi::llama_kv_cache_seq_rm(self.ctx, 0, prefix as i32, -1);
        }

        let count = tokens.len() - prefix;
        let batch = &mut self.batch;
        batch.n_tokens = count as i32;
        for i in 0..count {
            let idx = prefix + i;
            unsafe {
                *batch.token.add(i) = tokens[idx];
                *batch.pos.add(i) = idx as i32;
                *batch.n_seq_id.add(i) = 1;
                let slot = batch.seq_id.add(i);
                **slot = 0;
                *batch.logits.add(i) = if idx >= logits_start { 1 } else { 0 };
            }
        }
        let rc = unsafe { ffi::llama_decode(self.ctx, *batch) };
        if rc != 0 {
            unsafe {
                ffi::llama_kv_cache_seq_rm(self.ctx, 0, -1, -1);
            }
            self.prev_tokens.clear();
            return None;
        }
        self.prev_tokens.clear();
        self.prev_tokens.extend_from_slice(tokens);
        Some(prefix)
    }

    // 1 回の decode で logits から argmax を求める。
    fn logits_argmax(&self, logits_ptr: *const f32) -> Option<i32> {
        if logits_ptr.is_null() || self.n_vocab <= 0 {
            return None;
        }
        let logits = unsafe { std::slice::from_raw_parts(logits_ptr, self.n_vocab as usize) };
        let mut max_token = 0i32;
        let mut max_logit = logits[0];
        for (v, &logit) in logits.iter().enumerate().skip(1) {
            if logit > max_logit {
                max_logit = logit;
                max_token = v as i32;
            }
        }
        Some(max_token)
    }

    // 候補を評価する。
    // プロンプト [BOS] 左文脈 右文脈 読み \uEE01 の後ろに候補のトークンと EOS を続け、
    // 末尾の EOS を除いた全体を 1 回 decode する。各候補トークン位置 (最後に EOS を
    // 予測する位置も含む) の argmax を照合し、最初の不一致で結果を返す。
    pub fn evaluate(
        &mut self,
        left_ctx: &str,
        right_ctx: &str,
        reading_hiragana: &str,
        candidate: &str,
    ) -> Eval {
        let prompt = preprocess(&build_prompt(left_ctx, right_ctx, reading_hiragana));
        let mut prompt_tokens = Vec::new();
        prompt_tokens.push(self.bos);
        prompt_tokens.extend(self.tokenize_text(&prompt));

        let candidate_normalized = preprocess(candidate);
        let candidate_tokens = self.tokenize_text(&candidate_normalized);

        let prompt_len = prompt_tokens.len();
        let mut tokens = prompt_tokens;
        tokens.extend(candidate_tokens.iter().copied());
        tokens.push(self.eos);

        let logits_start = prompt_len - 1;
        // 最後の EOS 自体は decode しない。候補トークンの次に EOS が来るかを
        // 最後の候補トークンの logits で確認する。
        let eval_tokens = &tokens[..tokens.len() - 1];
        let prefix = match self.decode_for_logits(eval_tokens, logits_start) {
            Some(p) => p,
            None => return Eval::Pass,
        };

        for pos in prompt_len..tokens.len() {
            let expected = tokens[pos];
            // pos のトークンを予測する logits は pos - 1 の処理結果。
            let batch_idx = (pos - 1 - prefix) as i32;
            let logits = unsafe { ffi::llama_get_logits_ith(self.ctx, batch_idx) };
            let max_token = match self.logits_argmax(logits) {
                Some(t) => t,
                None => return Eval::Pass,
            };
            if max_token != expected {
                let k = pos - prompt_len;
                if max_token == self.eos {
                    let text = self.decode_tokens(&candidate_tokens[..k]);
                    return Eval::WholeResult { text };
                }
                let mut bytes = self.tokens_to_bytes(&candidate_tokens[..k]);
                bytes.extend(self.token_to_piece(max_token));
                return Eval::FixRequired {
                    prefix: String::from_utf8_lossy(&bytes).into_owned(),
                };
            }
        }
        Eval::Pass
    }

    // 簡略化した Zenzai の候補選択。nbest はスコアの良い順に並んでいる前提。
    // nbest[0] から評価を始め、FixRequired なら返された prefix で始まる未評価の
    // 候補のうち一番順位の良いものを評価する。候補が尽きたら、モデルの望む文は nbest に
    // 無いので from_nbest を None にして返す。評価回数は limit で打ち切る。
    pub fn select(
        &mut self,
        left_ctx: &str,
        right_ctx: &str,
        reading_hiragana: &str,
        nbest: &[String],
        limit: usize,
    ) -> Selected {
        self.select_within(left_ctx, right_ctx, reading_hiragana, nbest, limit, None, None).unwrap_or_else(|| Selected {
            text: nbest.first().cloned().unwrap_or_default(),
            from_nbest: None,
            evaluations: 0,
        })
    }

    // select と同じ。budget を過ぎるか cancel が立ったら、計算の途中でもやめて None を返す。
    #[allow(clippy::too_many_arguments)]
    pub fn select_within(
        &mut self,
        left_ctx: &str,
        right_ctx: &str,
        reading_hiragana: &str,
        nbest: &[String],
        limit: usize,
        budget: Option<Duration>,
        cancel: Option<&AtomicBool>,
    ) -> Option<Selected> {
        self.stop.set(budget, cancel);
        let r = self.select_inner(left_ctx, right_ctx, reading_hiragana, nbest, limit);
        self.stop.set(None, None);
        r
    }

    fn select_inner(
        &mut self,
        left_ctx: &str,
        right_ctx: &str,
        reading_hiragana: &str,
        nbest: &[String],
        limit: usize,
    ) -> Option<Selected> {
        if nbest.is_empty() {
            return Some(Selected {
                text: String::new(),
                from_nbest: None,
                evaluations: 0,
            });
        }

        let mut rejected = vec![false; nbest.len()];
        let mut constraint = String::new();
        let mut current = 0usize;
        let mut evaluations = 0usize;

        loop {
            if self.stop.hit() {
                return None;
            }
            if evaluations >= limit {
                let idx = (0..nbest.len())
                    .find(|&i| !rejected[i] && nbest[i].starts_with(&constraint))
                    .unwrap_or(0);
                return Some(Selected {
                    text: nbest[idx].clone(),
                    from_nbest: Some(idx),
                    evaluations,
                });
            }
            evaluations += 1;
            let e = self.evaluate(left_ctx, right_ctx, reading_hiragana, &nbest[current]);
            // 途中でやめた計算の結果は使わない
            if self.stop.hit() {
                return None;
            }
            match e {
                Eval::Pass => {
                    return Some(Selected {
                        text: nbest[current].clone(),
                        from_nbest: Some(current),
                        evaluations,
                    });
                }
                Eval::WholeResult { text } => {
                    return Some(Selected {
                        text,
                        from_nbest: None,
                        evaluations,
                    });
                }
                Eval::FixRequired { prefix } => {
                    rejected[current] = true;
                    constraint = prefix;
                    match (0..nbest.len())
                        .find(|&i| !rejected[i] && nbest[i].starts_with(&constraint))
                    {
                        Some(next) => current = next,
                        None => {
                            return Some(Selected {
                                text: constraint,
                                from_nbest: None,
                                evaluations,
                            });
                        }
                    }
                }
            }
        }
    }
}

impl Drop for Zenz {
    fn drop(&mut self) {
        unsafe {
            ffi::llama_batch_free(self.batch);
            ffi::llama_free(self.ctx);
            ffi::llama_model_free(self.model);
        }
    }
}
