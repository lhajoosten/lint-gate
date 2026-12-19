#pragma once
namespace media {
struct Decoder {
    Decoder(int a, int b) : value(0) {
        if (a) {
            if (b) value = 1;
        }
    }
    Decoder() = default;
    int declaration(int a, int b, int c);
    int process(int x) const {
        if (x) return 1;
        return 0;
    }
    int process(double x) const {
        return x ? 1 : 0;
    }
    int process(int x) {
        return x ? 1 : 0;
    }
    template <typename T> int convert(T x, int y = 0);
    int value;
};
}
