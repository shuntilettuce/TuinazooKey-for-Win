# 音声入力のエンジン

shunti IMEの音声入力のエンジンです (MIT、`LICENSE`)。`crates/kkc/engine`とは版が違うので、別のプログラム`tuinazookey-voice.exe`に組み込みます。

| ファイル | 中身 |
|-|-|
| `voice_core.h`・`voice_e1.h` | 音を音素の確率の列にする (`voice_e3.bin`) |
| `voice_heard_core.h`・`voice_ph.inc`・`pos_voice.h` | 音素の列を漢字かな交じりの文にする (`voice_xs3l0.bin`)。`voice_ph.inc`は`engine.cpp`が読み込む |
| `engine.cpp`・`engine.h`・`engine_simd.h`・`engine_avx2.cpp` | 変換エンジン |
| `glide.*`・`glide_nn.*` | グライド入力。使わないが、`engine.cpp`がつなぐのでビルドには要る |
| `voice_simd.*`・`voice_simd_avx2.cpp` | 音のモデルの行列計算。CPUが対応している時だけAVX2を使う |

TuinazooKeyで足した所は`TuinazooKey:`のコメントで始まります。表をファイルではなく文字列で渡す口、エッジの品詞を返す口、音のモデルの行列計算 (`voice_simd.*`) です。
