// Headless end-to-end check using the same Media Foundation/WASAPI core as the UI.
#include "audio.hpp"
#include <charconv>
#include <chrono>
#include <cwchar>
#include <system_error>
#include <thread>

using namespace std::chrono_literals;
namespace {
bool number(const wchar_t* input,std::uint64_t& out) {
    char narrow[21];
    auto n=std::wcslen(input);
    if (!n || n>20) return false;
    for (std::size_t i=0;i<n;++i) {
        if (input[i]<L'0' || input[i]>L'9') return false;
        narrow[i]=static_cast<char>(input[i]);
    }
    const auto parsed=std::from_chars(narrow,narrow+n,out);
    return parsed.ec==std::errc{} && parsed.ptr==narrow+n && out>0;
}
void report(const lf::PlaybackStatus& status,const wchar_t* result) {
    std::wprintf(L"result=%ls rate_hz=%u channels=%u bits_per_sample=%u decoded_frames=%llu "
        L"submitted_frames=%llu drained_lower_bound=%llu missing_frames=%llu timeline_origin=%llu hr=0x%08lX\n",
        result,status.sample_rate,status.channels,status.bits,
        static_cast<unsigned long long>(status.decoded),
        static_cast<unsigned long long>(status.submitted),
        static_cast<unsigned long long>(status.rendered_estimate),
        static_cast<unsigned long long>(status.missing_frames),
        static_cast<unsigned long long>(status.timeline_origin),
        static_cast<unsigned long>(status.error));
    if (status.operation && FAILED(status.error))
        std::fwprintf(stderr,L"Audio stage: %ls\n",status.operation);
}
}
int wmain(int argc,wchar_t** argv) {
    if (argc==2 && std::wcscmp(argv[1],L"--help")==0) {
        std::wprintf(L"ListenFreeNextCheck.exe <local audio file> [expected frames] [--seek-half]\n"
                     L"Plays at 20%% stream volume on the default WASAPI endpoint. "
                     L"Use a file shorter than 25 seconds. No file path is printed.\n");
        return 0;
    }
    const bool half=argc==4 && std::wcscmp(argv[3],L"--seek-half")==0;
    std::uint64_t expected=0;
    if (argc<2 || (argc>3 && !half) || (argc>=3 && !number(argv[2],expected))) {
        std::fwprintf(stderr,L"Usage: ListenFreeNextCheck.exe <local audio file> [expected frames] [--seek-half]\n");
        return 2;
    }
    try {
        auto file=std::filesystem::absolute(argv[1]);
        std::error_code ec;
        if (!std::filesystem::is_regular_file(file,ec)) {
            std::fwprintf(stderr,L"Input is not a readable local audio file.\n");
            return 2;
        }
        lf::Audio player;
        player.set_volume(.20f);
        player.open(std::move(file));
        auto deadline=std::chrono::steady_clock::now()+30s;
        bool did_seek=false;
        while (std::chrono::steady_clock::now()<deadline) {
            auto status=player.status();
            if (status.state==lf::Playback::error) {
                report(status,L"playback_error");
                return 3;
            }
            if (half && !did_seek && status.state==lf::Playback::playing) {
                if (!player.seek(.5)) {
                    report(status,L"seek_unavailable");
                    return 4;
                }
                did_seek=true;
                continue;
            }
            if (status.state==lf::Playback::ended) {
                const bool pass=status.decoded && status.decoded==status.submitted &&
                    status.submitted==status.rendered_estimate && !status.missing_frames &&
                    (!expected || expected==status.submitted) &&
                    (!half || (did_seek && status.timeline_origin>0));
                report(status,pass ? L"wasapi_drained" : L"frame_check_failed");
                return pass ? 0 : 4;
            }
            std::this_thread::sleep_for(20ms);
        }
        report(player.status(),L"timeout");
        return 5;
    } catch (const lf::WinError& e) {
        lf::PlaybackStatus status{.state=lf::Playback::error,.error=e.code,.operation=e.operation};
        report(status,L"setup_error");
        return 3;
    } catch (...) {
        std::fwprintf(stderr,L"Audio diagnostic could not start.\n");
        return 3;
    }
}
