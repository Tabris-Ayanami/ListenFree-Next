// Independent local process owning the real decoder, PCM ring and WASAPI.
// StdIO remains available for diagnostics; the GUI uses a private local pipe.
#include "audio.hpp"
#include "core_protocol.hpp"
#include "local_pipe.hpp"
#include <sstream>
#include <cmath>
#include <iomanip>
#include <iostream>
#include <system_error>

namespace {
using namespace lf;
using lf::core::Op;

const char* state_name(Playback state) {
    switch(state) {
        case Playback::opening: return "opening";
        case Playback::playing: return "playing";
        case Playback::paused: return "paused";
        case Playback::ended: return "ended";
        case Playback::error: return "error";
        default: return "idle";
    }
}

std::filesystem::path local_path(std::string_view bytes) {
    // The command channel is local; refuse URLs, devices, UNC paths,
    // relative paths, ADS, and mapped remote roots.
    if (bytes.size()<4 || !((bytes[0]>='a' && bytes[0]<='z') ||
                            (bytes[0]>='A' && bytes[0]<='Z')) ||
        bytes[1]!=':' || (bytes[2]!='\\' && bytes[2]!='/') ||
        bytes.find(':',2)!=bytes.npos) return {};
    const auto n=static_cast<int>(bytes.size());
    const auto chars=MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,bytes.data(),n,nullptr,0);
    if (!chars) return {};
    std::wstring path(static_cast<std::size_t>(chars),L'\0');
    if (MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,bytes.data(),n,path.data(),chars)!=chars) return {};
    auto drive=std::wstring{path[0],L':',L'\\'};
    auto type=GetDriveTypeW(drive.c_str());
    if (type!=DRIVE_FIXED && type!=DRIVE_REMOVABLE && type!=DRIVE_CDROM && type!=DRIVE_RAMDISK) return {};
    std::error_code ec;
    // This is input validation, not a sandbox: filesystem links are resolved
    // under the current user's normal access and are not a privilege boundary.
    if (!std::filesystem::is_regular_file(path,ec)) return {};
    return std::filesystem::path(path);
}

std::string reply(std::uint64_t id,std::string_view result,PlaybackStatus status,
                  std::uint64_t revision,bool paused) {
    std::ostringstream out;
    out<<"LF1\t"<<id<<'\t'<<result<<'\t'<<state_name(status.state)
       <<'\t'<<revision<<'\t'<<status.sample_rate<<'\t'<<status.position()
       <<'\t'<<status.duration_frames<<'\t'<<status.missing_frames
       <<'\t'<<std::lround(status.volume*10000)
       <<'\t'<<(status.seekable?1:0)<<'\t'<<(paused?1:0)
       <<'\t'<<std::hex<<static_cast<std::uint32_t>(status.error)<<'\n';
    return std::move(out).str();
}

std::string dispatch(Audio& audio,std::uint64_t& revision,core::Gate& gate,
                     std::string_view line,bool& exiting) {
    const auto r=gate.accept(line);
    auto status=audio.status();
    if (r.error!=core::Error::none)
        return reply(r.id,core::name(r.error),status,revision,audio.pause_requested());
    std::string_view result="ok";
        try {
            switch(r.op) {
                case Op::status: break;
                case Op::open: {
                    auto path=local_path(r.path);
                    if (path.empty()) { result="invalid_local_file"; break; }
                    audio.open(std::move(path)); ++revision; break;
                }
                case Op::pause:
                case Op::resume: {
                    if (status.state!=Playback::playing && status.state!=Playback::opening &&
                        status.state!=Playback::paused) { result="not_playing"; break; }
                    const bool desired=r.op==Op::pause;
                    if (audio.pause_requested()!=desired) { audio.set_paused(desired); ++revision; }
                    break;
                }
                case Op::stop: audio.stop(); ++revision; break;
                case Op::seek:
                    if (audio.seek(r.value/10000.0)) ++revision;
                    else result="seek_unavailable";
                    break;
                case Op::volume: audio.set_volume(static_cast<float>(r.value)/10000); ++revision; break;
                case Op::quit: audio.stop(); ++revision; exiting=true; break;
            }
            status=audio.status();
        } catch(const WinError& e) {
            status=audio.status();
            status.error=e.code;
            result="command_failed";
        } catch (...) {
            status=audio.status();
            status.error=E_FAIL;
            result="command_failed";
        }
    return reply(r.id,result,status,revision,audio.pause_requested());
}

int run_stdio() {
    std::ios::sync_with_stdio(false);
    Audio audio;
    core::Gate gate;
    std::uint64_t revision=0;
    core::LineReader input;
    std::string_view line;
    bool exiting=false;
    while (!exiting) {
        auto read=input.next(std::cin,line);
        if (read!=core::Read::line) return read==core::Read::closed ? 0 : 2;
        std::cout<<dispatch(audio,revision,gate,line,exiting)<<std::flush;
        if (!std::cout) return 3;
    }
    return 0;
}

int serve(std::wstring_view isolated={}) {
    auto pipe=LocalPipe(isolated).create();
    OverlappedPipe async(pipe.get());
    Audio audio;
    std::uint64_t revision=0;
    bool exiting=false;
    std::array<char,core::max_line+2> input{};
    while (!exiting) {
        auto idle_since=GetTickCount64();
        auto waiting=[&] {
            auto s=audio.status().state;
            auto now=GetTickCount64();
            if (s==Playback::playing || s==Playback::paused || s==Playback::opening)
                idle_since=now;
            return now-idle_since<15000;
        };
        if (!ConnectNamedPipe(pipe.get(),async.prepare())) {
            auto e=GetLastError();
            DWORD ignored=0;
            if (e!=ERROR_PIPE_CONNECTED && !async.finish(e,ignored,waiting)) break;
        }
        core::Gate gate;  // IDs belong to this connection, not the audio session.
        while (!exiting) {
            DWORD size=0;
            if (!ReadFile(pipe.get(),input.data(),static_cast<DWORD>(input.size()),&size,async.prepare()) &&
                !async.finish(GetLastError(),size,[]{return true;})) break;
            if (!size || input[size-1]!='\n') break;
            auto response=dispatch(audio,revision,gate,{input.data(),size-1},exiting);
            DWORD sent=0;
            auto end=GetTickCount64()+3000;
            if ((!WriteFile(pipe.get(),response.data(),static_cast<DWORD>(response.size()),&sent,async.prepare()) &&
                 !async.finish(GetLastError(),sent,[&]{return GetTickCount64()<end;})) ||
                sent!=response.size()) break;
        }
        DisconnectNamedPipe(pipe.get());
    }
    return 0;
}
}

int main(int argc,char** argv) {
    try {
        if (argc==1) return run_stdio();
        if (argc>=2 && argc<=3 && std::string_view(argv[1])=="--serve") {
            std::wstring tag;
            if (argc==3) for (unsigned char c:std::string_view(argv[2])) tag+=wchar_t(c);
            return serve(tag);
        }
        return 2;
    } catch (...) { return 3; }
}
