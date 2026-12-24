#include "voice_simd.h"

#include <immintrin.h>
#include <intrin.h>

#define VW 4
#define NS e1_sse
#include "voice_simd.inc"
namespace e1_avx2 { extern const E1Kernels K; }

static bool avx2() {
    int r[4];
    __cpuid(r, 1);
    const bool fma = r[2] & (1 << 12), osxsave = r[2] & (1 << 27);
    if (!fma || !osxsave || (_xgetbv(0) & 6) != 6) return false;
    __cpuidex(r, 7, 0);
    return r[1] & (1 << 5);
}

const E1Kernels& e1_kernels() {
    static const E1Kernels& k = avx2() ? e1_avx2::K : e1_sse::K;
    return k;
}
