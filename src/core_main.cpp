// Independent local process owning the real decoder, PCM ring and WASAPI.
// StdIO remains available for diagnostics; the GUI uses a private local pipe.
#include "audio.hpp"
#include "core_protocol.hpp"
#include "local_pipe.hpp"
#include "play_queue.hpp"
#include "prefetch_policy.hpp"
#include <random>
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

std::string path_text(std::wstring_view name,std::size_t limit) {
    if (name.empty() || name.size()>limit) return {};
    const auto len=static_cast<int>(name.size());
    const auto n=WideCharToMultiByte(CP_UTF8,WC_ERR_INVALID_CHARS,name.data(),len,nullptr,0,nullptr,nullptr);
    if (!n || static_cast<std::size_t>(n)>limit) return {};
    std::string text(static_cast<std::size_t>(n),'\0');
    if (!WideCharToMultiByte(CP_UTF8,WC_ERR_INVALID_CHARS,name.data(),len,text.data(),n,nullptr,nullptr)) return {};
    for (unsigned char c:text) if (c<32||c==127) return {};
    return text;
}
std::string title(const std::filesystem::path& path) {
    auto name=path.stem().wstring();
    return name.size()<=255?path_text(name,1020):std::string{};
}
struct Session {
    Audio audio;
    PlayQueue queue;
    std::uint64_t revision=0;
    bool shuffle{};
    PrefetchPolicy prep;
    std::mt19937 rng{std::random_device{}()};
    bool accept_handoff() {
        if (!audio.take_handoff()) return false;
        const PrefetchKey expected{queue.version(),queue.identity(),queue.slot()+1};
        if (shuffle || !prep.take(expected) || !queue.advance(1,false)) {
            // Controller invariants failed. Do not continue a track under
            // the wrong queue identity.
            audio.stop();
            queue.clear();
            prep.invalidate();
        }
        ++revision;
        return true;
    }
    void fence_handoff() {
        // Atomically withdraw the old offer, or reconcile a completed seam
        // before a command changes queue identity or its playback mode.
        audio.withdraw_handoff();
        accept_handoff();
    }
    void invalidate_prefetch() {
        fence_handoff();
        prep.invalidate();
        audio.discard_prepared();
    }
    bool move(int direction,bool wrap,bool natural=false) {
        const auto previous=queue.identity();
        if (shuffle && direction>0 && queue.size()>1) {
            const auto old=queue.slot()-1;
            auto i=std::uniform_int_distribution<std::size_t>(0,queue.size()-2)(rng);
            queue.select(i+(i>=old));
        } else if (!queue.advance(direction,wrap)) return false;
        const auto& file=*queue.current();
        const auto match=prep.take({queue.version(),previous,queue.slot()});
        if (!(natural && !shuffle && match && audio.activate_prepared(file)))
            audio.open(file);
        ++revision;
        return true;
    }
    void tick() {
        accept_handoff();
        auto state=audio.status();
        if (state.state==Playback::ended) {
            // If the end snapshot raced the first check, distinguish a
            // submitted seam from a true endpoint drain.
            if (accept_handoff()) state=audio.status();
            else {
                try { move(1,false,true); }
                catch (...) { audio.stop(); queue.clear(); invalidate_prefetch(); }
                return;
            }
        }
        if (state.state==Playback::error && state.reused_endpoint) {
            try {
                if (audio.recover_endpoint()) { prep.invalidate(); ++revision; }
            } catch (...) { audio.stop(); queue.clear(); prep.invalidate(); ++revision; }
            return;
        }
        if (!shuffle && state.state==Playback::playing && queue.slot() && queue.slot()<queue.size()) {
            const auto slot=queue.slot();
            if (prep.schedule({queue.version(),queue.identity(),slot+1},
                              state.sample_rate,state.duration_frames,state.position())) {
                try { audio.prepare(queue.entries()[slot],true); }
                catch (...) {} // current playback must not depend on preparation.
            }
        }
    }
};
std::vector<std::filesystem::path> parse_queue(std::string_view payload,unsigned& index) {
    auto sep=payload.find('|');
    if (sep==payload.npos || !core::number(payload.substr(0,sep),index)) return {};
    payload.remove_prefix(sep+1);
    std::vector<std::filesystem::path> files;
    for (;;) {
        auto split=payload.find('|');
        auto item=local_path(payload.substr(0,split));
        if (item.empty() || files.size()>=256) return {};
        files.push_back(std::move(item));
        if (split==payload.npos) break;
        payload.remove_prefix(split+1);
    }
    if (index>=files.size()) return {};
    return files;
}

std::string reply(std::uint64_t id,std::string_view result,PlaybackStatus status,
                  std::uint64_t revision,bool paused,const PlayQueue& queue) {
    std::ostringstream out;
    out<<"LF1\t"<<id<<'\t'<<result<<'\t'<<state_name(status.state)
       <<'\t'<<revision<<'\t'<<status.sample_rate<<'\t'<<status.position()
       <<'\t'<<status.duration_frames<<'\t'<<status.missing_frames
       <<'\t'<<std::lround(status.volume*10000)
       <<'\t'<<(status.seekable?1:0)<<'\t'<<(paused?1:0)
       <<'\t'<<std::hex<<static_cast<std::uint32_t>(status.error)<<std::dec<<'\t'<<queue.identity()<<'\t'<<queue.slot()<<'\t'<<queue.version()<<'\t'<<(queue.current()?title(*queue.current()):std::string{})<<'\n';
    return std::move(out).str();
}

std::string dispatch(Session& session,core::Gate& gate,
                     std::string_view line,bool& exiting) {
    auto& audio=session.audio;
    auto& revision=session.revision;
    auto& queue=session.queue;
    const auto r=gate.accept(line);
    session.accept_handoff();
    auto status=audio.status();
    if (r.error!=core::Error::none)
        return reply(r.id,core::name(r.error),status,revision,audio.pause_requested(),queue);
    std::string_view result="ok";
        try {
            switch(r.op) {
                case Op::status: break;
                case Op::track_file: {
                    const auto current=queue.identity();
                    std::ostringstream out;
                    out<<"LFP1\t"<<r.id<<'\t'<<current<<'\t';
                    if (current==r.identity && queue.current())
                        out<<path_text(queue.current()->native(),core::max_line-64);
                    out<<'\n';
                    return std::move(out).str();
                }
                case Op::open: {
                    auto path=local_path(r.path);
                    if (path.empty()) { result="invalid_local_file"; break; }
                    session.invalidate_prefetch(); audio.open(path);
                    queue.replace({std::move(path)},0); ++revision; break;
                }
                case Op::queue: {
                    unsigned index=0;
                    auto files=parse_queue(r.path,index);
                    if (files.empty()) { result="invalid_local_file"; break; }
                    session.invalidate_prefetch(); audio.open(files[index]);
                    queue.replace(std::move(files),index);
                    ++revision; break;
                }
                case Op::queue_view: {
                    std::ostringstream out;
                    out<<"LFQ1\t"<<r.id<<'\t'<<queue.version()<<'\t'<<queue.size();
                    for (const auto& item:queue.entries()) {
                        auto name=title(item);
                        out<<'\t'<<(name.empty()?"(Track)":name);
                    }
                    out<<'\n';
                    return std::move(out).str();
                }
                case Op::select: {
                    std::uint64_t version=0;
                    unsigned index=0;
                    if (!core::selection(r.path,version,index) || !queue.matches(version,index)) {
                        result="stale_queue";
                        break;
                    }
                    session.invalidate_prefetch(); audio.open(queue.entries()[index]);
                    queue.select(index);
                    ++revision;
                    break;
                }
                case Op::next: case Op::previous:
                    session.invalidate_prefetch();
                    if (!session.move(r.op==Op::next?1:-1,true)) result="queue_empty";
                    break;
                case Op::restart:
                    session.invalidate_prefetch();
                    if (auto file=queue.current()) {
                        audio.open(*file); queue.select(queue.slot()-1); ++revision;
                    } else result="queue_empty";
                    break;
                case Op::shuffle: session.invalidate_prefetch(); session.shuffle=r.value!=0; ++revision; break;
                case Op::pause:
                case Op::resume: {
                    if (status.state!=Playback::playing && status.state!=Playback::opening &&
                        status.state!=Playback::paused) { result="not_playing"; break; }
                    const bool desired=r.op==Op::pause;
                    if (audio.pause_requested()!=desired) { audio.set_paused(desired); ++revision; }
                    break;
                }
                case Op::stop: audio.stop(); session.prep.invalidate(); queue.clear(); ++revision; break;
                case Op::seek:
                    session.invalidate_prefetch();
                    if (audio.seek(r.value/10000.0)) ++revision;
                    else result="seek_unavailable";
                    break;
                case Op::volume: audio.set_volume(static_cast<float>(r.value)/10000); ++revision; break;
                case Op::quit: audio.stop(); session.prep.invalidate(); queue.clear(); ++revision; exiting=true; break;
            }
            session.accept_handoff();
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
    if (r.op==Op::status && status.state==Playback::ended) {
        session.tick();
        status=audio.status();
    }
    return reply(r.id,result,status,revision,audio.pause_requested(),queue);
}

int run_stdio() {
    std::ios::sync_with_stdio(false);
    Session session;
    core::Gate gate;
    core::LineReader input;
    std::string_view line;
    bool exiting=false;
    while (!exiting) {
        auto read=input.next(std::cin,line);
        if (read!=core::Read::line) return read==core::Read::closed ? 0 : 2;
        std::cout<<dispatch(session,gate,line,exiting)<<std::flush;
        if (!std::cout) return 3;
    }
    return 0;
}

int serve(std::wstring_view isolated={}) {
    auto pipe=LocalPipe(isolated).create();
    OverlappedPipe async(pipe.get());
    Session session;
    const auto audio_completed=session.audio.completion_event();
    bool exiting=false;
    std::array<char,core::max_line+2> input{};
    while (!exiting) {
        auto idle_since=GetTickCount64();
        auto waiting=[&] {
            session.tick();
            auto s=session.audio.status().state;
            auto now=GetTickCount64();
            if (s==Playback::playing || s==Playback::paused || s==Playback::opening)
                idle_since=now;
            return now-idle_since<15000;
        };
        if (!ConnectNamedPipe(pipe.get(),async.prepare())) {
            auto e=GetLastError();
            DWORD ignored=0;
            if (e!=ERROR_PIPE_CONNECTED && !async.finish(e,ignored,waiting,audio_completed)) break;
        }
        core::Gate gate;  // IDs belong to this connection, not the audio session.
        while (!exiting) {
            session.tick();
            DWORD size=0;
            if (!ReadFile(pipe.get(),input.data(),static_cast<DWORD>(input.size()),&size,async.prepare()) &&
                !async.finish(GetLastError(),size,[&]{session.tick(); return true;},audio_completed)) break;
            if (!size || input[size-1]!='\n') break;
            auto response=dispatch(session,gate,{input.data(),size-1},exiting);
            DWORD sent=0;
            auto end=GetTickCount64()+3000;
            if ((!WriteFile(pipe.get(),response.data(),static_cast<DWORD>(response.size()),&sent,async.prepare()) &&
                 !async.finish(GetLastError(),sent,[&]{session.tick(); return GetTickCount64()<end;},audio_completed)) ||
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
