//! Tuinazookeyの常駐の本体。辞書・モデル・学習を1つだけ持ち、各アプリのIME (DLL) から変換を頼まれる。
#![windows_subsystem = "windows"]

fn main() {
    tuinazookey::host_main();
}
