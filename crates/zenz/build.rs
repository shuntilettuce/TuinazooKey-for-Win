// zenz-v3.2-small の推論に使う llama.cpp (b4846) を cmake クレートで静的ビルドする。
// CPU 専用。MSVC のランタイムは Rust の側 (既定は /MD、crt-static なら /MT) に合わせる。
use std::path::{Path, PathBuf};

fn find_lib_dir(root: &Path, names: &[&str]) -> Option<PathBuf> {
    fn has_all(dir: &Path, names: &[&str]) -> bool {
        names.iter().all(|n| dir.join(format!("{n}.lib")).is_file())
    }

    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if has_all(&dir, names) {
            return Some(dir);
        }
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                }
            }
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let target = std::env::var("TARGET").unwrap();
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if arch == "aarch64" {
        // ggml は MSVC の ARM64 に対応していない。計算の無いビルドにする (src/none.rs)
        return;
    }
    let msvc = target.contains("msvc");
    let x86_64 = arch == "x86_64";
    let x86 = arch == "x86";

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let lib_dir = out_dir.join("llama-libs");
    std::fs::create_dir_all(&lib_dir).unwrap();

    let mut cfg = cmake::Config::new("llama.cpp");
    cfg.define("BUILD_SHARED_LIBS", "OFF")
        .define("GGML_BACKEND_DL", "OFF")
        .define("GGML_CUDA", "OFF")
        .define("GGML_VULKAN", "OFF")
        .define("GGML_METAL", "OFF")
        .define("GGML_OPENMP", "OFF")
        .define("GGML_NATIVE", "OFF")
        .define("LLAMA_BUILD_TESTS", "OFF")
        .define("LLAMA_BUILD_EXAMPLES", "OFF")
        .define("LLAMA_BUILD_TOOLS", "OFF")
        .define("LLAMA_BUILD_SERVER", "OFF")
        .define("LLAMA_BUILD_COMMON", "OFF")
        .define("LLAMA_CURL", "OFF")
        // cmake 4 でも b4846 の cmake_minimum_required をそのまま通す。
        .define("CMAKE_POLICY_VERSION_MINIMUM", "3.5")
        .define("CMAKE_ARCHIVE_OUTPUT_DIRECTORY", &lib_dir)
        .define("CMAKE_ARCHIVE_OUTPUT_DIRECTORY_RELEASE", &lib_dir)
        .define("CMAKE_ARCHIVE_OUTPUT_DIRECTORY_DEBUG", &lib_dir)
        .define("CMAKE_ARCHIVE_OUTPUT_DIRECTORY_RELWITHDEBINFO", &lib_dir)
        .define("CMAKE_ARCHIVE_OUTPUT_DIRECTORY_MINSIZEREL", &lib_dir);

    if x86_64 {
        cfg.define("GGML_AVX2", "ON");
    } else {
        // i686 では AVX2 を使わない。32 ビットは古い CPU でも動くよう AVX 系も切る。
        cfg.define("GGML_AVX2", "OFF");
        if x86 {
            cfg.define("GGML_AVX", "OFF")
                .define("GGML_BMI2", "OFF")
                .define("GGML_AVX_VNNI", "OFF")
                .define("GGML_AVX512", "OFF")
                .define("GGML_AVX512_VBMI", "OFF")
                .define("GGML_AVX512_VNNI", "OFF")
                .define("GGML_AVX512_BF16", "OFF");
        }
    }

    if msvc {
        let inside = std::env::var("CARGO_CFG_TARGET_FEATURE").is_ok_and(|f| f.split(',').any(|f| f == "crt-static"));
        cfg.static_crt(inside).define("CMAKE_MSVC_RUNTIME_LIBRARY", if inside { "MultiThreaded" } else { "MultiThreadedDLL" });
        // 既定の Release フラグが最適化なしになっていたので明示する。
        // __FILE__ にビルドしたPCのパス (ユーザー名) を残さない
        let trim = format!("/O2 /Ob2 /DNDEBUG \"/d1trimfile:{}\\\\\"", std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
        cfg.define("CMAKE_C_FLAGS_RELEASE", &trim).define("CMAKE_CXX_FLAGS_RELEASE", &trim);
        if x86 {
            // Visual Studio ジェネレータで 32 ビット (Win32) をターゲットにする。
            std::env::set_var("CMAKE_GENERATOR_PLATFORM", "Win32");
        }
    }

    let dst = cfg.build();

    let wanted = ["llama", "ggml", "ggml-base", "ggml-cpu"];
    let found = [lib_dir.clone(), dst.clone(), out_dir.clone()]
        .iter()
        .find_map(|d| find_lib_dir(d, &wanted))
        .unwrap_or_else(|| panic!("llama.cpp の静的ライブラリが見つからない: {}", lib_dir.display()));

    println!("cargo:rustc-link-search=native={}", found.display());
    for name in wanted {
        println!("cargo:rustc-link-lib=static={name}");
    }
    // ggml の CPU 判定が Windows のレジストリ API (RegOpenKeyExA など) を使う。
    if target.contains("windows") {
        println!("cargo:rustc-link-lib=advapi32");
    }
}
