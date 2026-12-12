// shuntelligence Open v2のエンジン (C++17) をこのクレートに組み込む。
fn main() {
    let target = std::env::var("TARGET").unwrap();
    let msvc = target.contains("msvc");
    let x86 = target.starts_with("x86_64") || target.starts_with("i686");

    let mut b = cc::Build::new();
    b.cpp(true)
        .file("engine/engine.cpp")
        .file("engine/glide.cpp")
        .file("engine/glide_nn.cpp")
        .opt_level(2)
        .warnings(false);
    if msvc {
        b.flag("/std:c++17").flag("/utf-8").flag("/EHsc").define("NOMINMAX", None).define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        b.flag("-std=c++17");
    }
    b.compile("kkc_engine");

    // MSVCではAVX2版の行列計算を別に /arch:AVX2でビルドする。CPUが対応している時だけengine.cppが呼ぶ
    if msvc && x86 {
        cc::Build::new()
            .cpp(true)
            .file("engine/engine_avx2.cpp")
            .opt_level(2)
            .flag("/std:c++17")
            .flag("/utf-8")
            .flag("/arch:AVX2")
            .warnings(false)
            .compile("kkc_avx2");
    }
    for f in ["engine.cpp", "engine.h", "engine_avx2.cpp", "engine_simd.h", "glide.cpp", "glide_nn.cpp", "voice_ph.inc"] {
        println!("cargo:rerun-if-changed=engine/{f}");
    }
}
