// アイコンと版の情報をDLLのリソースに入れる (rc.exeはWindows SDKのものを探す)。
use std::path::PathBuf;

fn rc_exe() -> Option<PathBuf> {
    let base = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut vers: Vec<PathBuf> = std::fs::read_dir(&base).ok()?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.join("x64").join("rc.exe").exists()).collect();
    vers.sort();
    vers.pop().map(|p| p.join("x64").join("rc.exe"))
}

fn main() {
    println!("cargo:rerun-if-changed=res/tuinazookey.rc");
    println!("cargo:rerun-if-changed=res/app.ico");
    println!("cargo:rerun-if-changed=res/tsu.ico");
    println!("cargo:rerun-if-changed=res/alpha.ico");
    println!("cargo:rerun-if-changed=res/ai.ico");
    println!("cargo:rerun-if-changed=res/sumi.ico");
    let Some(rc) = rc_exe() else {
        println!("cargo:warning=rc.exeが見つからないので、アイコンを入れずにビルドする");
        return;
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("tuinazookey.res");
    let st = std::process::Command::new(rc)
        .args(["/nologo", "/fo"])
        .arg(&out)
        .arg("res/tuinazookey.rc")
        .status()
        .expect("rc.exe");
    assert!(st.success(), "rc.exe failed");
    println!("cargo:rustc-link-arg-cdylib={}", out.display());
    // 設定だけを出す本体 (--prefs) の窓にも同じアイコンを出す
    println!("cargo:rustc-link-arg-bin=tuinazookey-host={}", out.display());
}
