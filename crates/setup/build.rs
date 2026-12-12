// アプリのアイコン (枡) と版の情報を、入れるプログラムのリソースに入れる。
use std::path::PathBuf;

fn rc_exe() -> Option<PathBuf> {
    let base = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut vers: Vec<PathBuf> = std::fs::read_dir(&base).ok()?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.join("x64").join("rc.exe").exists()).collect();
    vers.sort();
    vers.pop().map(|p| p.join("x64").join("rc.exe"))
}

fn main() {
    println!("cargo:rerun-if-changed=setup.rc");
    println!("cargo:rerun-if-changed=../tsf/res/app.ico");
    let Some(rc) = rc_exe() else {
        println!("cargo:warning=rc.exeが見つからないので、アイコンを入れずにビルドする");
        return;
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("setup.res");
    let st = std::process::Command::new(rc).args(["/nologo", "/fo"]).arg(&out).arg("setup.rc").status().expect("rc.exe");
    assert!(st.success(), "rc.exe failed");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
