// 音響モデルの計算 (voice_e1.h) で時間のかかる積和。voice_simd.cpp (どのCPUでも動く版) と
// voice_simd_avx2.cpp (/arch:AVX2の版) が、同じこのファイルをNSとVWを変えて読み込む。
namespace NS {
#if VW == 8
typedef __m256 V;
static inline V load(const float* p) { return _mm256_loadu_ps(p); }
static inline V madd(V a, V b, V c) { return _mm256_fmadd_ps(a, b, c); }
static inline V zero() { return _mm256_setzero_ps(); }
static inline V set1(float x) { return _mm256_set1_ps(x); }
static inline void store(float* p, V v) { _mm256_storeu_ps(p, v); }
static inline float sum(V v) {
    __m128 a = _mm_add_ps(_mm256_castps256_ps128(v), _mm256_extractf128_ps(v, 1));
    a = _mm_add_ps(a, _mm_movehl_ps(a, a));
    return _mm_cvtss_f32(_mm_add_ss(a, _mm_shuffle_ps(a, a, 1)));
}
#else
typedef __m128 V;
static inline V load(const float* p) { return _mm_loadu_ps(p); }
static inline V madd(V a, V b, V c) { return _mm_add_ps(_mm_mul_ps(a, b), c); }
static inline V zero() { return _mm_setzero_ps(); }
static inline V set1(float x) { return _mm_set1_ps(x); }
static inline void store(float* p, V v) { _mm_storeu_ps(p, v); }
static inline float sum(V a) {
    a = _mm_add_ps(a, _mm_movehl_ps(a, a));
    return _mm_cvtss_f32(_mm_add_ss(a, _mm_shuffle_ps(a, a, 1)));
}
#endif

static float dot(const float* a, const float* b, int n) {
    V s = zero(), t = zero();
    int i = 0;
    for (; i + 2 * VW <= n; i += 2 * VW) {
        s = madd(load(a + i), load(b + i), s);
        t = madd(load(a + i + VW), load(b + i + VW), t);
    }
    float r = sum(s) + sum(t);
    for (; i < n; i++) r += a[i] * b[i];
    return r;
}

// y[i] += p * v[i]
static void axpy(float p, const float* v, float* y, int n) {
    const V q = set1(p);
    int i = 0;
    for (; i + VW <= n; i += VW) store(y + i, madd(q, load(v + i), load(y + i)));
    for (; i < n; i++) y[i] += p * v[i];
}

// 全結合: y[t][o] = b[o] + Σ w[o][i] x[t][i]。重みを4行ずつ、時間の全部に当てる (重みがキャッシュに残る)
static void linear(const float* w, const float* b, int out, int in, const float* x, int T, float* y) {
    int o = 0;
    for (; o + 4 <= out; o += 4) {
        const float *w0 = w + size_t(o) * in, *w1 = w0 + in, *w2 = w1 + in, *w3 = w2 + in;
        for (int t = 0; t < T; t++) {
            const float* v = x + size_t(t) * in;
            V a0 = zero(), a1 = zero(), a2 = zero(), a3 = zero(), b0 = zero(), b1 = zero(), b2 = zero(), b3 = zero();
            int i = 0;
            for (; i + 2 * VW <= in; i += 2 * VW) {
                const V p = load(v + i), q = load(v + i + VW);
                a0 = madd(load(w0 + i), p, a0); b0 = madd(load(w0 + i + VW), q, b0);
                a1 = madd(load(w1 + i), p, a1); b1 = madd(load(w1 + i + VW), q, b1);
                a2 = madd(load(w2 + i), p, a2); b2 = madd(load(w2 + i + VW), q, b2);
                a3 = madd(load(w3 + i), p, a3); b3 = madd(load(w3 + i + VW), q, b3);
            }
            float s0 = b[o] + sum(a0) + sum(b0), s1 = b[o + 1] + sum(a1) + sum(b1), s2 = b[o + 2] + sum(a2) + sum(b2), s3 = b[o + 3] + sum(a3) + sum(b3);
            for (; i < in; i++) { s0 += w0[i] * v[i]; s1 += w1[i] * v[i]; s2 += w2[i] * v[i]; s3 += w3[i] * v[i]; }
            float* r = y + size_t(t) * out + o;
            r[0] = s0; r[1] = s1; r[2] = s2; r[3] = s3;
        }
    }
    for (; o < out; o++)
        for (int t = 0; t < T; t++) y[size_t(t) * out + o] = b[o] + dot(w + size_t(o) * in, x + size_t(t) * in, in);
}

extern const E1Kernels K = {dot, axpy, linear};
}  // namespace NS
