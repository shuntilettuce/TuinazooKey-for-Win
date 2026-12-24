// /arch:AVX2でビルドする。呼ぶのはvoice_simd.cppのe1_kernelsだけ
#include "voice_simd.h"

#include <immintrin.h>

#define VW 8
#define NS e1_avx2
#include "voice_simd.inc"
