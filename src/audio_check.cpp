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
bool complete(const lf::PlaybackStatus& s) noexcept {
    return s.state==lf::Playback::ended && s.decoded && s.decoded==s.submitted &&
           s.submitted==s.rendered_estimate && !s.missing_frames;
}
lf::PlaybackStatus wait_end(lf::Audio& audio,const std::filesystem::path* prepare=nullptr) {
    const auto deadline=std::chrono::steady_clock::now()+30s;
    bool requested=false;
    do {
        auto s=audio.status();
        if (s.state==lf::Playback::ended || s.state==lf::Playback::error) return s;
        if (prepare && !requested && s.state==lf::Playback::playing) {
            audio.prepare(*prepare);
            requested=true;
        }
        std::this_thread::sleep_for(2ms);
    } while (std::chrono::steady_clock::now()<deadline);
    throw lf::WinError{HRESULT_FROM_WIN32(ERROR_TIMEOUT),L"Transition diagnostic timed out"};
}
int transitions(int argc,wchar_t** argv) {
    std::uint64_t pairs=3;
    if ((argc!=4 && argc!=5) || (argc==5 && (!number(argv[4],pairs) || pairs>10))) return 2;
    auto a=std::filesystem::absolute(argv[2]), b=std::filesystem::absolute(argv[3]);
    std::error_code ec;
    if (!std::filesystem::is_regular_file(a,ec) || !std::filesystem::is_regular_file(b,ec)) return 2;
    LARGE_INTEGER hz{};
    if (!QueryPerformanceFrequency(&hz) || hz.QuadPart<=0) return 3;
    std::uint64_t count_a=0,count_b=0;
    std::wprintf(L"pair,mode,drain_to_submit_ms,drain_to_start_ms,a_frames,b_frames,exact_layout\n");
    for (std::uint64_t i=0;i<pairs;++i) for (unsigned leg=0;leg<2;++leg) {
        const bool warm=((i+leg)%2)==1;
        lf::Audio audio(true);
        audio.set_volume(.20f);
        audio.open(a);
        auto left=wait_end(audio,warm ? &b : nullptr);
        if (!complete(left)) { report(left,L"source_not_drained"); return 4; }
        if (warm) {
            if (!audio.activate_prepared(b)) {
                std::fwprintf(stderr,L"Prepared decoder was not ready at the boundary; do not count as an A/B pair.\n");
                return 4;
            }
        } else audio.open(b);
        auto right=wait_end(audio);
        auto interval=lf::elapsed_ms(left.drain_qpc,right.first_submit_qpc,static_cast<std::uint64_t>(hz.QuadPart));
        auto started=lf::elapsed_ms(left.drain_qpc,right.endpoint_start_qpc,static_cast<std::uint64_t>(hz.QuadPart));
        if (!complete(right) || !interval || !started || (count_a && left.submitted!=count_a) ||
            (count_b && right.submitted!=count_b)) { report(right,L"transition_not_comparable"); return 4; }
        count_a=left.submitted;
        count_b=right.submitted;
        std::wprintf(L"%llu,%ls,%.3f,%.3f,%llu,%llu,%u\n",
            static_cast<unsigned long long>(i+1),warm?L"prepared":L"normal",*interval,*started,
            static_cast<unsigned long long>(count_a),static_cast<unsigned long long>(count_b),
            lf::same_pcm_layout(left.pcm,right.pcm)?1u:0u);
        std::fflush(stdout);
    }
    return 0;
}

int reuse_pair(int argc,wchar_t** argv) {
    std::uint64_t frames_a{},frames_b{};
    if (argc!=6 || !number(argv[4],frames_a) || !number(argv[5],frames_b)) return 2;
    const auto a=std::filesystem::absolute(argv[2]), b=std::filesystem::absolute(argv[3]);
    std::error_code ec;
    if (!std::filesystem::is_regular_file(a,ec) || !std::filesystem::is_regular_file(b,ec)) return 2;
    lf::Audio audio(true);
    audio.set_volume(.20f);
    audio.open_pair(a,b);
    const auto deadline=std::chrono::steady_clock::now()+45s;
    do {
        const auto left=audio.status(), right=audio.continuation_status();
        if (left.state==lf::Playback::error) { report(left,L"source_error"); return 3; }
        if (right.state==lf::Playback::ended) {
            const bool pass=left.state==lf::Playback::ended && left.decoded==frames_a &&
                left.submitted==frames_a && !left.missing_frames && left.endpoint_start_qpc &&
                !left.drain_qpc && complete(right) && right.submitted==frames_b &&
                right.first_submit_qpc && !right.endpoint_start_qpc;
            report(left,L"seam_a");
            report(right,pass?L"one_stream_pass":L"one_stream_frame_check_failed");
            return pass ? 0 : 4;
        }
        if (right.state==lf::Playback::error && right.submitted) {
            report(right,L"continuation_error");
            return 3;
        }
        if (left.state==lf::Playback::ended && left.drain_qpc) {
            // Not ready, incompatible format, or the endpoint already drained.
            // Exercise the normal reopen path, but never report a reuse pass.
            if (!complete(left) || left.submitted!=frames_a) { report(left,L"fallback_a_failed"); return 4; }
            audio.open(b);
            const auto fallback=wait_end(audio);
            const bool ok=complete(fallback) && fallback.submitted==frames_b && fallback.endpoint_start_qpc;
            report(fallback,ok?L"fallback_reopened":L"fallback_failed");
            return ok ? 6 : 4;
        }
        std::this_thread::sleep_for(2ms);
    } while (std::chrono::steady_clock::now()<deadline);
    report(audio.continuation_status(),L"reuse_timeout");
    return 5;
}

}
int wmain(int argc,wchar_t** argv) {
    if (argc>1 && std::wcscmp(argv[1],L"--reuse-pair")==0) {
        try { return reuse_pair(argc,argv); }
        catch(const lf::WinError& e) { report({.state=lf::Playback::error,.error=e.code,.operation=e.operation},L"reuse_error"); }
        catch(...) { std::fwprintf(stderr,L"Reuse diagnostic could not start.\n"); }
        return 3;
    }
    if (argc>1 && std::wcscmp(argv[1],L"--transition")==0) {
        try { return transitions(argc,argv); }
        catch(const lf::WinError& e) { report({.state=lf::Playback::error,.error=e.code,.operation=e.operation},L"transition_error"); }
        catch(...) { std::fwprintf(stderr,L"Transition diagnostic could not start.\n"); }
        return 3;
    }
    if (argc==2 && std::wcscmp(argv[1],L"--help")==0) {
        std::wprintf(L"ListenFreeNextCheck.exe <local audio file> [expected frames] [--seek-half]\n"
                     L"ListenFreeNextCheck.exe --transition <short A> <short B> [pairs 1-10]\n"
                     L"ListenFreeNextCheck.exe --reuse-pair <short WAV A> <short WAV B> <frames A> <frames B>\n"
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
