// 聞き取り (engine/voice_heard_core.h) をRustから呼ぶ橋渡し。
// 結果は1語1行の「表記 TAB 読み TAB 品詞の左ID TAB 右ID」(UTF-8)。読みは、普通の辞書から音に合う物を選んで付ける。
#include <algorithm>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <map>
#include <string>
#include <tuple>
#include <unordered_map>
#include <vector>

#include "../engine/pos_voice.h"
#include "../engine/voice_heard_core.h"

namespace {

// 普通の辞書 (kkc_lex_clean.bin、版1)。並びはengine.cppのkkc_make_lex_phと同じ
struct Dict {
    struct Ent { uint32_t soff; uint16_t slen, lid, rid, pad; int32_t cost; };
    int32_t nread = 0;
    const uint32_t *r_off = nullptr, *e_first = nullptr;
    const Ent* ents = nullptr;
    const uint16_t *r_blob = nullptr, *s_blob = nullptr;

    bool open(const uint8_t* b, size_t size) {
        if (!b || size < 72 || std::memcmp(b, "KKL2", 4)) return false;
        int32_t v[13];
        std::memcpy(v, b + 4, sizeof v);
        if (v[0] != 1) return false;
        int64_t nr16, ns16;
        std::memcpy(&nr16, b + 56, 8);
        std::memcpy(&ns16, b + 64, 8);
        size_t off = 72;
        auto arr = [&](size_t n) { off = (off + 7) & ~size_t(7); const uint8_t* p = b + off; off += n; return off <= size ? p : nullptr; };
        const uint8_t* conn = arr(size_t(v[9]) * size_t(v[9]) * (v[10] ? 2 : 4));
        r_off = (const uint32_t*)arr(size_t(v[11] + 1) * 4);
        e_first = (const uint32_t*)arr(size_t(v[11] + 1) * 4);
        ents = (const Ent*)arr(size_t(v[12]) * 16);
        r_blob = (const uint16_t*)arr(size_t(nr16) * 2);
        s_blob = (const uint16_t*)arr(size_t(ns16) * 2);
        nread = v[11];
        return conn && r_off && e_first && ents && r_blob && s_blob;
    }
};

struct Reading { std::u16string text; int lid; int cost; };

std::string utf8(const std::u16string& s) {
    std::string o;
    for (size_t i = 0; i < s.size(); i++) {
        uint32_t c = s[i];
        if (c >= 0xD800 && c < 0xDC00 && i + 1 < s.size()) c = 0x10000 + ((c - 0xD800) << 10) + (s[++i] - 0xDC00);
        if (c < 0x80) o += char(c);
        else if (c < 0x800) { o += char(0xC0 | c >> 6); o += char(0x80 | (c & 63)); }
        else if (c < 0x10000) { o += char(0xE0 | c >> 12); o += char(0x80 | (c >> 6 & 63)); o += char(0x80 | (c & 63)); }
        else { o += char(0xF0 | c >> 18); o += char(0x80 | (c >> 12 & 63)); o += char(0x80 | (c >> 6 & 63)); o += char(0x80 | (c & 63)); }
    }
    return o;
}

bool kana(char16_t c) { return (c >= 0x3041 && c <= 0x3096) || (c >= 0x30A1 && c <= 0x30FA) || c == 0x30FC; }

std::u16string hira(std::u16string s) {
    for (auto& c : s) if (c >= 0x30A1 && c <= 0x30F6) c = char16_t(c - 0x60);
    return s;
}

template <class T> int distance(const std::vector<T>& a, const std::vector<T>& b) {
    std::vector<int> d(b.size() + 1);
    for (size_t j = 0; j <= b.size(); j++) d[j] = int(j);
    for (size_t i = 1; i <= a.size(); i++) {
        int prev = d[0];
        d[0] = int(i);
        for (size_t j = 1; j <= b.size(); j++) {
            const int keep = d[j];
            d[j] = std::min({d[j] + 1, d[j - 1] + 1, prev + (a[i - 1] != b[j - 1])});
            prev = keep;
        }
    }
    return d[b.size()];
}

struct Voice {
    voice::HeardRecognizer hr;
    Dict dict;
    std::unordered_map<std::u16string, std::vector<Reading>> readings;   // 表記 -> 辞書の読み
    std::unordered_map<std::u16string, std::u16string> user;             // 単語登録した語の表記 -> 読み
    std::string out;
};

// まだ引いていない表記の読みを、辞書を1回なめてまとめて引く
void look_up(Voice& v, const std::vector<std::u16string>& want) {
    std::unordered_map<std::u16string, std::vector<Reading>*> todo;
    std::vector<bool> first(65536);
    size_t longest = 0;
    for (auto& s : want) {
        if (s.empty() || v.readings.count(s)) continue;
        todo[s] = &v.readings[s];
        first[s[0]] = true;
        longest = std::max(longest, s.size());
    }
    if (todo.empty()) return;
    std::u16string key;
    for (int32_t r = 0; r < v.dict.nread; r++)
        for (uint32_t j = v.dict.e_first[r]; j < v.dict.e_first[r + 1]; j++) {
            const Dict::Ent& e = v.dict.ents[j];
            if (e.slen == 0 || e.slen > longest) continue;
            const char16_t* s = (const char16_t*)v.dict.s_blob + e.soff;
            if (!first[s[0]]) continue;
            key.assign(s, e.slen);
            auto it = todo.find(key);
            if (it == todo.end()) continue;
            const char16_t* p = (const char16_t*)v.dict.r_blob;
            it->second->push_back({std::u16string(p + v.dict.r_off[r], p + v.dict.r_off[r + 1]), e.lid, e.cost});
        }
}

}  // namespace

extern "C" {

void* tzv_open(const uint8_t* lex_ph, size_t nl, const uint8_t* model, size_t nm, const uint8_t* e3, size_t n3, const char* ops,
               const uint16_t* variants, size_t nv, const uint8_t* lex, size_t nx) {
    Voice* v = new Voice;
    if (!v->dict.open(lex, nx) || !v->hr.open(lex_ph, nl, model, nm, e3, n3, ops, std::u16string((const char16_t*)variants, nv))) {
        delete v;
        return nullptr;
    }
    return v;
}

void tzv_words_clear(void* h) {
    Voice& v = *(Voice*)h;
    v.user.clear();
    kkc_voice_words_clear(v.hr.engine());
}

int tzv_word_add(void* h, const uint16_t* r, int nr, const uint16_t* s, int ns, int cost) {
    Voice& v = *(Voice*)h;
    if (!kkc_voice_word_add(v.hr.engine(), r, nr, s, ns, cost)) return 0;
    v.user[std::u16string((const char16_t*)s, size_t(ns))] = std::u16string((const char16_t*)r, size_t(nr));
    return 1;
}

// pcm: 16kHz、モノラル、-1〜1。msに音響と変換にかかった時間 (ミリ秒) を書く
const char* tzv_recognize(void* h, const float* pcm, int n, double* ms) {
    Voice& v = *(Voice*)h;
    v.out.clear();
    const voice::HeardResult R = v.hr.recognize(pcm, n);
    if (ms) { ms[0] = R.ac_ms; ms[1] = R.conv_ms; }
    const auto path = R.tree.best_from(0);
    if (path.empty() || path.back().second != R.tree.n) return v.out.c_str();

    // 経路の語の品詞。同じ区間・同じ表記のエッジが複数あれば、最後までのコストが最小の物
    kkc_engine* e = v.hr.engine();
    std::vector<int32_t> s(1 << 18), en(1 << 18), pos(1 << 19);
    std::vector<double> mg(1 << 18), sf(1 << 18);
    std::vector<uint16_t> sb(1 << 22);
    const int m = kkc_ph_edges(e, s.data(), en.data(), mg.data(), sf.data(), int(s.size()), sb.data(), int(sb.size()));
    if (m <= 0) return v.out.c_str();
    kkc_ph_edge_pos(e, pos.data(), m);
    std::map<std::pair<int, int>, std::pair<double, int>> best;
    for (int i = 0, w = 0; i < m; i++) {
        const char16_t* t = (const char16_t*)&sb[size_t(w)];
        while (sb[size_t(w)]) w++;
        w++;
        const std::pair<int, int> k{s[size_t(i)], en[size_t(i)]};
        if (R.tree.text_of(k) != t) continue;
        auto it = best.find(k);
        if (it == best.end() || sf[size_t(i)] < it->second.first) best[k] = {sf[size_t(i)], i};
    }

    std::vector<std::u16string> want;
    for (auto& k : path) {
        const auto t = R.tree.text_of(k);
        if (!std::all_of(t.begin(), t.end(), kana) && !v.user.count(t)) want.push_back(t);
    }
    look_up(v, want);
    for (auto& k : path) {
        const auto t = R.tree.text_of(k);
        const auto b = best.find(k);
        const int lid = b == best.end() ? 0 : pos[size_t(2 * b->second.second)], rid = b == best.end() ? 0 : pos[size_t(2 * b->second.second + 1)];
        std::u16string r;
        if (std::all_of(t.begin(), t.end(), kana)) r = hira(t);
        else if (v.user.count(t)) r = v.user[t];
        else {
            // 聞いた音に一番近い読み。同じなら品詞の合う物、次にコストの小さい物
            const int a = std::min(k.first, int(R.heard.size())), z = std::min(k.second, int(R.heard.size()));
            const std::vector<uint8_t> heard(R.heard.begin() + a, R.heard.begin() + std::max(a, z));
            std::tuple<int, int, int> top{1 << 30, 0, 0};
            for (auto& c : v.readings[t]) {
                uint8_t ph[256];
                const int np = kkc_voice_phones((const uint16_t*)c.text.data(), int(c.text.size()), c.lid, ph, 256);
                const std::tuple<int, int, int> x{distance(heard, std::vector<uint8_t>(ph, ph + std::max(np, 0))), c.lid != lid, c.cost};
                if (x < top) { top = x; r = c.text; }
            }
            if (r.empty()) {
                uint16_t buf[256];
                const int nk = kkc_voice_kana(heard.data(), int(heard.size()), buf, 256);
                r.assign((const char16_t*)buf, size_t(std::max(nk, 0)));
            }
        }
        v.out += utf8(t) + "\t" + utf8(r) + "\t" + std::to_string(lid) + "\t" + std::to_string(rid) + "\n";
    }
    return v.out.c_str();
}

uint8_t* tzv_make_lex_ph(const uint8_t* lex, size_t n, size_t* out) { return kkc_make_lex_ph(lex, n, out); }
void tzv_free(void* p) { kkc_free_buf(p); }
}
