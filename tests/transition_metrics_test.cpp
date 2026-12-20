#include "transition_metrics.hpp"
int main() {
    using namespace lf;
    PcmFormat a{PcmKind::extensible_pcm,48000,2,32,24,8,3};
    auto b=a;
    if (!same_pcm_layout(a,b)) return 1;
    b.speaker_mask=12;
    if (same_pcm_layout(a,b)) return 2;
    b=a; b.valid_bits=32;
    if (same_pcm_layout(a,b)) return 3;
    b=a; b.rate=44100;
    if (same_pcm_layout(a,b) || same_pcm_layout({},{})) return 4;
    PcmFormat p{PcmKind::pcm,48000,2,32,32,8,0};
    if (!same_pcm_layout(p,p) || same_pcm_layout(p,a)) return 5;
    if (elapsed_ms(0,200,1000) || elapsed_ms(100,99,1000) ||
        elapsed_ms(100,200,0) || elapsed_ms(100,350,1000)!=250.) return 6;
}
