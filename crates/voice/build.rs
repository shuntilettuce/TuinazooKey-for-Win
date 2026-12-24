// 声を聞き取るエンジン (C++17) を組み込む。変換のエンジン (crates/kkc) とは版が違うので、別のプログラムにする。
fn main() {
    let x86 = matches!(std::env::var("CARGO_CFG_TARGET_ARCH").as_deref(), Ok("x86_64" | "x86"));
    let mut b = cc::Build::new();
    b.cpp(true)
        .files(["engine/engine.cpp", "engine/glide.cpp", "engine/glide_nn.cpp", "engine/voice_simd.cpp", "src/bridge.cpp"])
        .opt_level(2)
        .warnings(false)
        .flag("/std:c++17")
        .flag("/utf-8")
        .flag("/EHsc")
        .define("NOMINMAX", None)
        .define("_USE_MATH_DEFINES", None)
        .define("_CRT_SECURE_NO_WARNINGS", None);
    b.compile("voice_engine");
    if x86 {
        cc::Build::new().cpp(true).files(["engine/engine_avx2.cpp", "engine/voice_simd_avx2.cpp"]).opt_level(2).flag("/std:c++17").flag("/utf-8").flag("/arch:AVX2").warnings(false).compile("voice_avx2");
    }
    println!("cargo:rerun-if-changed=engine");
    println!("cargo:rerun-if-changed=src/bridge.cpp");
}
