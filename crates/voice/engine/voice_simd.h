// 音響モデルの積和の入口。CPUがAVX2とFMAに対応していれば、その版を使う
#pragma once
#include <cstddef>

struct E1Kernels {
    float (*dot)(const float*, const float*, int);
    void (*axpy)(float, const float*, float*, int);
    void (*linear)(const float* w, const float* b, int out, int in, const float* x, int T, float* y);
};
const E1Kernels& e1_kernels();
