#include "decoder.hpp"
namespace media {
template <typename T>
int Decoder::convert(T x, int y) {
    auto callback = [](int a, int b) {
        if (a) {
            if (b) return 1;
        }
        return 0;
    };
#if defined(ONE) && defined(TWO)
    if (x && y) {
        for (auto v : x) { if (v) break; }
    }
#else
    while (y) { --y; }
#endif
    return callback(y, y);
}
int __stdcall callback(int x, int y) {
    switch (x) {
        case 0: return y ? 1 : 0;
        default: return 0;
    }
}
int __cdecl no_arguments(void) { return 0; }
}
