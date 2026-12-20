// Optional, audible Windows test. Use three short identical-format PCM WAVs.
#include "audio.hpp"
#include <chrono>
#include <cstdio>
#include <thread>
using namespace std::chrono_literals;

int wmain(int argc,wchar_t** argv) {
    if (argc!=4) return 2;
    try {
        lf::Audio audio(true);
        audio.set_volume(.2f);
        audio.open(std::filesystem::absolute(argv[1]));
        unsigned slot=1;
        bool offered=false;
        const auto deadline=std::chrono::steady_clock::now()+35s;
        while (std::chrono::steady_clock::now()<deadline) {
            if (audio.take_handoff()) {
                ++slot;
                offered=false;
                const auto state=audio.status();
                if (slot>3 || !state.reused_endpoint || state.endpoint_start_qpc ||
                    !state.first_submit_qpc || !state.submitted) return 3;
            }
            const auto state=audio.status();
            if (state.state==lf::Playback::error) return 4;
            if (state.state==lf::Playback::ended) {
                // A may have signaled its end concurrently with this poll.
                // An actual drain stamps QPC; a splice does not.
                if (!state.drain_qpc) continue;
                if (slot!=3 || !state.reused_endpoint || state.submitted!=state.decoded ||
                    !state.decoded || state.missing_frames) return 5;
                std::puts("two_same_stream_handoffs");
                return 0;
            }
            if (state.state==lf::Playback::playing && !offered && slot<3) {
                audio.prepare(std::filesystem::absolute(argv[slot+1]),true);
                offered=true;
            }
            std::this_thread::sleep_for(2ms);
        }
        return 6;
    } catch (...) { return 7; }
}
