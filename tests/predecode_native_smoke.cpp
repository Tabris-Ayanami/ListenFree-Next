#include "audio.hpp"
#include <array>
#include <chrono>
#include <fstream>
#include <thread>
using namespace std::chrono_literals;

int verify_prepare(unsigned frames) {
    try {
        std::array<wchar_t,MAX_PATH> dir{},name{};
        auto size=GetTempPathW(static_cast<DWORD>(dir.size()),dir.data());
        if (!size || size>=dir.size() || !GetTempFileNameW(dir.data(),L"lfn",0,name.data())) return 2;
        struct Remove { const wchar_t* path; ~Remove(){ DeleteFileW(path); } } temp{name.data()};
        {
            std::ofstream out(std::filesystem::path(name.data()),std::ios::binary|std::ios::trunc);
            auto u16=[&](unsigned i) { out.put(static_cast<char>(i)); out.put(static_cast<char>(i>>8)); };
            auto u32=[&](unsigned i) { u16(i); u16(i>>16); };
            out.write("RIFF",4); u32(36+frames*2);
            out.write("WAVEfmt ",8); u32(16); u16(1); u16(1); u32(48000);
            u32(96000); u16(2); u16(16);
            out.write("data",4); u32(frames*2);
            for (unsigned i=0;i<frames;++i) u16(i%31);
            if (!out) return 3;
        }
        // MF determines the source container via the extension.
        auto wave=std::filesystem::path(name.data()); wave+=L".wav";
        if (!MoveFileW(name.data(),wave.c_str())) return 4;
        Remove wave_cleanup{wave.c_str()};
        lf::Audio audio;
        audio.prepare(wave);
        const auto deadline=std::chrono::steady_clock::now()+5s;
        while (!audio.prepared(wave) && std::chrono::steady_clock::now()<deadline)
            std::this_thread::sleep_for(10ms);
        if (!audio.prepared(wave) || audio.status().state!=lf::Playback::idle ||
            audio.status().submitted || audio.prepared(std::filesystem::path(name.data()))) return 5;
        audio.discard_prepared();
        if (audio.prepared(wave) || WaitForSingleObject(audio.completion_event(),0)!=WAIT_TIMEOUT) return 6;
        if (frames==1200) {
            // The original temporary filename no longer exists after MoveFileW.
            // A decoder failure before readiness must not leave an output wait
            // hanging during Stop or accidentally signal natural completion.
            audio.open(std::filesystem::path(name.data()));
            const auto fail_by=std::chrono::steady_clock::now()+3s;
            while (audio.status().state==lf::Playback::opening &&
                   std::chrono::steady_clock::now()<fail_by) std::this_thread::sleep_for(10ms);
            if (audio.status().state!=lf::Playback::error || audio.status().submitted) return 8;
            audio.stop();
            if (audio.status().state!=lf::Playback::idle ||
                WaitForSingleObject(audio.completion_event(),0)!=WAIT_TIMEOUT) return 9;
        }
        return 0;
    } catch (...) { return 7; }
}


// Below the prefill threshold, the decoder reaches EOF before it parks;
// above ring capacity it must also be cancellable with unread source data.
// Neither preparation may start or signal completion on a WASAPI endpoint.
int main() {
    if (auto result=verify_prepare(1200)) return result;
    if (auto result=verify_prepare(69600)) return result+10;
}
