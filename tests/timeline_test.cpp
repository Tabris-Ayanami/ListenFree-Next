#include "timeline.hpp"
#include <limits>
int main() {
    using namespace lf;
    if (time_frames(25'000'000,48000)!=120000 ||
        trim_to_time(0,0,48000,512)!=0 ||
        trim_to_time(101,100,48000,512)!=0 ||
        trim_to_time(0,1,48000,512)!=1 ||
        trim_to_time(0,100'000,48000,512)!=480 ||
        trim_to_time(0,100'001,48000,512)!=481 ||
        trim_to_time(-10'000,0,44100,512)!=45 ||
        trim_to_time(-10'000'000,10'000'000,96000,512)!=512 ||
        trim_to_time(std::numeric_limits<std::int64_t>::min(),
                     std::numeric_limits<std::int64_t>::max(),768000,512)!=512 ||
        trim_to_time(0,100'000,48000,0)!=0) return 1;
}
