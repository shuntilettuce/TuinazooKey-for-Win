// 聞き取り (engine/voice_heard_core.h) をRustから呼ぶ橋渡し。
// 結果は1語1行の「表記 TAB 読み TAB 品詞の左ID TAB 右ID」(UTF-8)。読みは、普通の辞書から音に合う物を選んで付ける。
// その後ろに、その語から始まる別の聞き方 (聞き違いの候補) を「置き換わる表記 TAB 表記 TAB 読み TAB コストの差」の4つ組で続ける。
#include <algorithm>
#include <cctype>
#include <cmath>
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

std::vector<uint8_t> phones(const std::u16string& r, int lid) {
    uint8_t ph[256];
    const int n = kkc_voice_phones((const uint16_t*)r.data(), int(r.size()), lid, ph, 256);
    return std::vector<uint8_t>(ph, ph + std::max(n, 0));
}

// 1位の文の切れ目。どのエッジのmargも、そのエッジを通る一番よい文のコストなので、いつも最小の物を選べばよい
// (best_from は後ろのコストだけで選ぶので、前の語とのつながりが入らず、1位の文と違う道になる事がある)
std::vector<std::pair<int, int>> best_path(const voice::Tree& T) {
    std::vector<std::pair<int, int>> out;
    for (int p = 0; p < T.n; p = out.back().second) {
        const std::pair<const std::pair<int, int>, std::vector<voice::Tree::Cand>>* top = nullptr;
        for (auto it = T.span.lower_bound({p, 0}); it != T.span.end() && it->first.first == p; ++it)
            if (!top || it->second[0].marg < top->second[0].marg) top = &*it;
        if (!top) return {};
        out.push_back(top->first);
    }
    return out;
}

// 候補に出してよい字だけか。顔文字・絵文字・変体仮名などは、声の聞き違いとしては出さない
bool plain(const std::u16string& t) {
    return std::all_of(t.begin(), t.end(), [](char16_t c) {
        return kana(c) || (c >= 0x3400 && c <= 0x9FFF) || c == u'々' || c == u'〆' || (c < 0x80 && std::isalnum(int(c)));
    });
}

bool all_kana(const std::u16string& t) { return std::all_of(t.begin(), t.end(), kana); }

// 区間kの表記tの読み。辞書の読みのうち、聞いた音に一番近い物。同じなら品詞の合う物、次にコストの小さい物。
// 先に look_up で引いておく。guess なら、辞書に無い表記には聞いた音のかなを当てる
std::u16string reading_of(Voice& v, const std::vector<uint8_t>& ids, std::pair<int, int> k, const std::u16string& t, int lid, bool guess) {
    if (all_kana(t)) return hira(t);
    const auto u = v.user.find(t);
    if (u != v.user.end()) return u->second;
    const int a = std::min(k.first, int(ids.size())), z = std::min(k.second, int(ids.size()));
    const std::vector<uint8_t> heard(ids.begin() + a, ids.begin() + std::max(a, z));
    std::u16string r;
    std::tuple<int, int, int> top{1 << 30, 0, 0};
    for (auto& c : v.readings[t]) {
        const std::tuple<int, int, int> x{distance(heard, phones(c.text, c.lid)), c.lid != lid, c.cost};
        if (x < top) { top = x; r = c.text; }
    }
    if (r.empty() && guess) {
        uint16_t buf[256];
        const int nk = kkc_voice_kana(heard.data(), int(heard.size()), buf, 256);
        r.assign((const char16_t*)buf, size_t(std::max(nk, 0)));
    }
    return r;
}

// 音を比べるための読み。助詞の「は」「へ」は「わ」「え」と読む
std::u16string spoken(const std::u16string& t, const std::u16string& r) { return t == u"は" ? u"わ" : t == u"へ" ? u"え" : r; }

// 語 from〜to を、別の聞き方の語の並びに置き換えた物
struct Other { int from, to; std::vector<std::pair<std::pair<int, int>, std::u16string>> words; double cost; };

// 1つの語から始まる別の聞き方の数と、置き換える語の数の上限
constexpr size_t OTHERS = 24;
constexpr int OTHER_SPAN = 4;
// 別の聞き方にするコストの差の上限。書き起こしのある211文では、正しい候補はすべて8000より小さかった
constexpr double OTHER_FAR = 8000;

// 1位の文のi番目の語から始まる、別の聞き方。後ろの切れ目がずれる物は、1位の切れ目に戻る所まで後ろの語をつなぐ
std::vector<Other> others(const voice::Tree& T, const std::vector<std::pair<int, int>>& path, size_t i, double top) {
    std::vector<Other> out;
    for (int q : T.ends_from(path[i].first)) {
        std::vector<std::pair<std::pair<int, int>, std::u16string>> tail;
        size_t j = i;
        int at = q;
        bool met = false;
        for (;;) {
            while (j < path.size() && path[j].second < at) j++;
            if (j >= path.size() || j >= i + size_t(OTHER_SPAN)) break;
            if (path[j].second == at) { met = true; break; }
            const auto b = T.best_from(at);
            if (b.empty()) break;
            tail.push_back({b[0], T.text_of(b[0])});
            at = b[0].second;
        }
        if (!met) continue;
        for (auto& c : T.span.at({path[i].first, q})) {
            if (c.marg - top >= OTHER_FAR || !plain(c.text)) continue;
            Other o{int(i), int(j), {{{path[i].first, q}, c.text}}, c.marg};
            o.words.insert(o.words.end(), tail.begin(), tail.end());
            out.push_back(std::move(o));
        }
    }
    std::stable_sort(out.begin(), out.end(), [](const Other& a, const Other& b) { return a.cost < b.cost; });
    if (out.size() > OTHERS) out.resize(OTHERS);
    return out;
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
    const auto path = best_path(R.tree);
    if (path.empty()) return v.out.c_str();
    const double top = R.tree.span.at(path[0])[0].marg;
    auto text_at = [&](const std::pair<int, int>& k) -> const std::u16string& { return R.tree.span.at(k)[0].text; };

    // 経路の語の品詞。同じ区間・同じ表記のエッジが複数あれば、1位の文を通る物
    kkc_engine* e = v.hr.engine();
    std::vector<int32_t> s(1 << 18), en(1 << 18), pos(1 << 19);
    std::vector<double> mg(1 << 18), sf(1 << 18);
    std::vector<uint16_t> sb(1 << 22);
    const int m = kkc_ph_edges(e, s.data(), en.data(), mg.data(), sf.data(), int(s.size()), sb.data(), int(sb.size()));
    if (m <= 0) return v.out.c_str();
    kkc_ph_edge_pos(e, pos.data(), m);
    std::map<std::pair<int, int>, std::pair<double, int>> best;
    for (auto& k : path) best[k] = {1e300, -1};
    for (int i = 0, w = 0; i < m; i++) {
        const char16_t* t = (const char16_t*)&sb[size_t(w)];
        while (sb[size_t(w)]) w++;
        w++;
        const std::pair<int, int> k{s[size_t(i)], en[size_t(i)]};
        auto it = best.find(k);
        if (it != best.end() && mg[size_t(i)] < it->second.first && text_at(k) == t) it->second = {mg[size_t(i)], i};
    }

    std::vector<std::vector<Other>> other(path.size());
    for (size_t i = 0; i < path.size(); i++) other[i] = others(R.tree, path, i, top);

    std::vector<std::u16string> want;
    auto ask = [&](const std::u16string& t) { if (!all_kana(t) && !v.user.count(t)) want.push_back(t); };
    for (auto& k : path) ask(text_at(k));
    for (auto& o : other) for (auto& x : o) for (auto& w : x.words) ask(w.second);
    look_up(v, want);

    std::vector<std::u16string> texts, reads;
    std::vector<std::pair<int, int>> ids;
    for (auto& k : path) {
        const int b = best[k].second;
        ids.push_back(b < 0 ? std::make_pair(0, 0) : std::make_pair(pos[size_t(2 * b)], pos[size_t(2 * b + 1)]));
        texts.push_back(text_at(k));
        reads.push_back(reading_of(v, R.heard, k, texts.back(), ids.back().first, true));
    }
    for (size_t i = 0; i < path.size(); i++) {
        v.out += utf8(texts[i]) + "\t" + utf8(reads[i]) + "\t" + std::to_string(ids[i].first) + "\t" + std::to_string(ids[i].second);
        for (auto& o : other[i]) {
            std::u16string was, text, read, a, b;
            bool known = true;
            for (int j = o.from; j <= o.to; j++) {
                was += texts[size_t(j)];
                a += spoken(texts[size_t(j)], reads[size_t(j)]);
            }
            for (auto& w : o.words) {
                const auto r = reading_of(v, R.heard, w.first, w.second, -1, false);
                known &= !r.empty();
                text += w.second;
                read += r;
                b += spoken(w.second, r);
            }
            // 音が同じ物は、普通の変換の候補から選べる
            if (!known || text == was || phones(a, -1) == phones(b, -1)) continue;
            v.out += "\t" + utf8(was) + "\t" + utf8(text) + "\t" + utf8(read) + "\t" + std::to_string(int(std::lround(o.cost - top)));
        }
        v.out += "\n";
    }
    return v.out.c_str();
}

uint8_t* tzv_make_lex_ph(const uint8_t* lex, size_t n, size_t* out) { return kkc_make_lex_ph(lex, n, out); }
void tzv_free(void* p) { kkc_free_buf(p); }
}
