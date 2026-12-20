#include "core_client.hpp"
#include <chrono>
#include <cmath>
#include <thread>

using namespace std::chrono_literals;
bool expect_gain(lf::CoreClient& connection) {
    const auto deadline=std::chrono::steady_clock::now()+4s;
    while (std::chrono::steady_clock::now()<deadline) {
        auto s=connection.status();
        if (s.state==lf::Playback::error) return false;
        if (connection.acknowledged_revision()>=1)
            return s.state==lf::Playback::idle && std::abs(s.volume-.37f)<.0001f &&
                !connection.seek(.5);
        std::this_thread::sleep_for(10ms);
    }
    return false;
}
int main() {
    try {
        // This endpoint is distinct from the user's live application.
        auto tag=std::to_wstring(GetCurrentProcessId())+L"-"+std::to_wstring(GetTickCount64());
        {
            lf::CoreClient first(tag);
            first.set_volume(.37f);
            if (!expect_gain(first)) return 2;
        }
        {
            lf::CoreClient second(tag);
            if (!expect_gain(second)) return 3; // no new volume command
            second.stop();
            const auto deadline=std::chrono::steady_clock::now()+3s;
            while (second.stop_state()==lf::CoreClient::Stop::pending &&
                   std::chrono::steady_clock::now()<deadline) std::this_thread::sleep_for(10ms);
            if (second.stop_state()!=lf::CoreClient::Stop::acknowledged ||
                second.track().identity || second.status().state!=lf::Playback::idle) return 5;
        }
        return 0;
    } catch (...) { return 4; }
}
