#include "core_client.hpp"
#include <chrono>
#include <cmath>
#include <thread>

using namespace std::chrono_literals;
int main() {
    try {
        lf::CoreClient client;
        client.set_volume(.37f);
        const auto deadline=std::chrono::steady_clock::now()+4s;
        while (std::chrono::steady_clock::now()<deadline) {
            auto s=client.status();
            if (s.state==lf::Playback::error) return 2;
            if (client.acknowledged_revision()>=1)
                return s.state==lf::Playback::idle && std::abs(s.volume-.37f)<.0001f &&
                    !client.seek(.5) ? 0 : 3;
            std::this_thread::sleep_for(10ms);
        }
    } catch (...) { return 4; }
    return 5;
}
