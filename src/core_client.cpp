#include "core_client.hpp"
#include "core_protocol.hpp"
#include "local_pipe.hpp"
#include <array>
#include <bit>
#include <cmath>
#include <deque>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

namespace lf {
namespace {
std::filesystem::path sibling() {
    std::wstring image(32768,L'\0');
    const auto n=GetModuleFileNameW(nullptr,image.data(),static_cast<DWORD>(image.size()));
    if (!n || n>=image.size()) throw WinError{win_error(),L"Find player directory"};
    image.resize(n);
    return std::filesystem::path(image).parent_path()/L"ListenFreeNextCore.exe";
}
std::string utf8(std::wstring_view path) {
    if (path.empty() || path.size()>core::max_line-32) throw WinError{E_INVALIDARG,L"Local file path"};
    auto len=static_cast<int>(path.size());
    auto n=WideCharToMultiByte(CP_UTF8,WC_ERR_INVALID_CHARS,path.data(),len,nullptr,0,nullptr,nullptr);
    if (!n || static_cast<unsigned>(n)>core::max_line-32) throw WinError{E_INVALIDARG,L"Encode local file path"};
    std::string result(static_cast<std::size_t>(n),'\0');
    if (WideCharToMultiByte(CP_UTF8,WC_ERR_INVALID_CHARS,path.data(),len,result.data(),n,nullptr,nullptr)!=n)
        throw WinError{win_error(),L"Encode local file path"};
    for (unsigned char c:result)
        if (c<32 || c==127) throw WinError{E_INVALIDARG,L"Invalid local file path"};
    return result;
}
std::wstring wide(std::string_view text) {
    if (text.empty()) return {};
    auto len=static_cast<int>(text.size());
    auto n=MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,text.data(),len,nullptr,0);
    if (!n) throw WinError{E_FAIL,L"Read playback track title"};
    std::wstring result(static_cast<std::size_t>(n),L'\0');
    if (MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,text.data(),len,result.data(),n)!=n)
        throw WinError{E_FAIL,L"Decode playback track title"};
    return result;
}
Playback read_state(std::string_view s) {
    if (s=="opening") return Playback::opening;
    if (s=="playing") return Playback::playing;
    if (s=="paused") return Playback::paused;
    if (s=="ended") return Playback::ended;
    if (s=="error") return Playback::error;
    return Playback::idle;
}
}

struct CoreClient::Connection {
    struct Command { core::Op op; std::string text; };
    Event pipe,wake=event(),quit=event(true);
    std::wstring isolated;
    mutable std::mutex lock;
    std::deque<Command> pending;
    PlaybackStatus snapshot{};
    Track track_info{};
    QueueView current_queue{};
    Stop stop_status{Stop::none};
    bool desired_pause{}, dead{};
    std::uint64_t acknowledged{};
    std::jthread worker;

    explicit Connection(std::wstring tag):isolated(std::move(tag)) {
        worker=std::jthread([this]{ run(); });
    }
    ~Connection() {
        SetEvent(quit.get());
        worker.join();
        pipe.reset(); // Disconnect only; the background core is not killed.
    }
    void connect() {
        LocalPipe identity(isolated);
        auto exe=sibling();
        bool started=false;
        const auto end=GetTickCount64()+2500;
        while (!exiting() && GetTickCount64()<end) {
            auto raw=CreateFileW(identity.name.c_str(),GENERIC_READ|GENERIC_WRITE,0,nullptr,OPEN_EXISTING,
                      FILE_FLAG_OVERLAPPED|SECURITY_SQOS_PRESENT|SECURITY_IDENTIFICATION,nullptr);
            if (raw!=INVALID_HANDLE_VALUE) {
                Event connected(raw);
                ULONG pid=0;
                DWORD session=0;
                if (!GetNamedPipeServerProcessId(raw,&pid) || !ProcessIdToSessionId(pid,&session) ||
                    session!=identity.session) throw WinError{E_ACCESSDENIED,L"Unrecognized playback server session"};
                Event server(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,FALSE,pid));
                std::wstring image(32768,L'\0');
                DWORD length=static_cast<DWORD>(image.size());
                if (!server || user_sid(server.get())!=identity.sid ||
                    !QueryFullProcessImageNameW(server.get(),0,image.data(),&length) ||
                    CompareStringOrdinal(image.data(),static_cast<int>(length),exe.c_str(),static_cast<int>(exe.native().size()),TRUE)!=CSTR_EQUAL)
                    throw WinError{E_ACCESSDENIED,L"Unrecognized playback server executable"};
                DWORD mode=PIPE_READMODE_MESSAGE;
                if (!SetNamedPipeHandleState(raw,&mode,nullptr,nullptr))
                    throw WinError{win_error(),L"Set playback message mode"};
                pipe=std::move(connected);
                return;
            }
            auto error=GetLastError();
            if (error!=ERROR_FILE_NOT_FOUND && error!=ERROR_PIPE_BUSY)
                throw WinError{HRESULT_FROM_WIN32(error),L"Open local playback pipe"};
            if (error==ERROR_FILE_NOT_FOUND && !started) {
                auto command=L"\""+exe.native()+L"\" --serve";
                if (!isolated.empty()) command+=L" "+isolated;
                STARTUPINFOW start{};
                start.cb=sizeof(start);
                PROCESS_INFORMATION pi{};
                if (!CreateProcessW(exe.c_str(),command.data(),nullptr,nullptr,FALSE,
                                    CREATE_NO_WINDOW,nullptr,nullptr,&start,&pi))
                    throw WinError{win_error(),L"Start ListenFreeNextCore.exe next to the player"};
                CloseHandle(pi.hThread);
                CloseHandle(pi.hProcess);
                started=true;
            }
            WaitForSingleObject(quit.get(),20);
        }
        if (!exiting()) throw WinError{HRESULT_FROM_WIN32(ERROR_TIMEOUT),L"Connect to playback core (another window may be connected)"};
    }

    void enqueue(core::Op op,std::string text) { // Caller holds lock.
        if (dead) throw WinError{HRESULT_FROM_WIN32(ERROR_BROKEN_PIPE),L"Playback core is disconnected; restart the player"};
        if (op==core::Op::volume && !pending.empty() && pending.back().op==op)
            pending.back().text=std::move(text);
        else {
            if (pending.size()>=32) throw WinError{HRESULT_FROM_WIN32(ERROR_BUSY),L"Playback core command queue is full"};
            pending.push_back({op,std::move(text)});
        }
        SetEvent(wake.get());
    }
    bool exiting() const { return WaitForSingleObject(quit.get(),0)==WAIT_OBJECT_0; }
    std::string transaction(std::string_view cmd,std::uint64_t id) {
        const auto request="LF1\t"+std::to_string(id)+"\t"+std::string(cmd)+"\n";
        const auto end=GetTickCount64()+5000;
        auto waiting=[&] {return !exiting() && GetTickCount64()<end;};
        OverlappedPipe async(pipe.get());
        DWORD sent=0;
        if ((!WriteFile(pipe.get(),request.data(),static_cast<DWORD>(request.size()),&sent,async.prepare()) &&
             !async.finish(GetLastError(),sent,waiting)) || sent!=request.size())
            throw WinError{HRESULT_FROM_WIN32(ERROR_BROKEN_PIPE),L"Send playback command"};
        std::array<char,core::max_line+1> reply;
        DWORD size=0;
        if ((!ReadFile(pipe.get(),reply.data(),static_cast<DWORD>(reply.size()),&size,async.prepare()) &&
             !async.finish(GetLastError(),size,waiting)) || !size || reply[size-1]!='\n')
            throw WinError{HRESULT_FROM_WIN32(ERROR_TIMEOUT),L"Read playback reply"};
        return {reply.data(),size-1};
    }
    void run() noexcept {
        try {
            connect();
            bool active=true; // first status also verifies the protocol.
            std::uint64_t id=0, queue_version=0;
            std::uint64_t file_track=0;
            bool supports_track_file=true;
            std::shared_ptr<const std::filesystem::path> file;
            auto titles=std::make_shared<const std::vector<std::wstring>>();
            HANDLE events[]{quit.get(),wake.get()};
            while (!exiting()) {
                Command command{core::Op::status,"status"};
                {
                    std::lock_guard g(lock);
                    if (!pending.empty()) { command=std::move(pending.front()); pending.pop_front(); }
                }
                auto raw=transaction(command.text,++id);
                if (exiting()) break;
                core::Reply response;
                if (!core::response(raw,id,response)) throw WinError{E_FAIL,L"Invalid playback core protocol reply"};
                if (response.queue_version!=queue_version) {
                    auto listing=transaction("queue_view",++id);
                    if (exiting()) break;
                    std::vector<std::string_view> names;
                    if (!core::queue_names(listing,id,response.queue_version,names))
                        throw WinError{E_FAIL,L"Invalid playback queue snapshot"};
                    auto parsed=std::make_shared<std::vector<std::wstring>>();
                    parsed->reserve(names.size());
                    for (auto name:names) parsed->push_back(wide(name));
                    titles=std::move(parsed);
                    queue_version=response.queue_version;
                }
                if (response.slot>titles->size())
                    throw WinError{E_FAIL,L"Invalid active queue slot"};
                if (response.track!=file_track) {
                    file.reset();
                    if (response.track && supports_track_file) {
                        const auto loc=transaction("track_file\t"+std::to_string(response.track),++id);
                        if (exiting()) break;
                        std::uint64_t verified{};
                        std::string_view bytes;
                        if (core::track_file(loc,id,verified,bytes)) {
                            if (verified!=response.track) continue; // track changed during the round trip
                            if (!bytes.empty()) {
                                try { file=std::make_shared<const std::filesystem::path>(wide(bytes)); }
                                catch (const WinError&) { /* metadata is optional */ }
                            }
                        } else {
                            core::Reply legacy;
                            if (core::response(loc,id,legacy)&&legacy.result=="unknown_op")
                                supports_track_file=false;
                        }
                    }
                    file_track=response.track;
                }
                PlaybackStatus s{};
                s.state=read_state(response.state);
                s.error=static_cast<HRESULT>(std::bit_cast<std::int32_t>(response.hr));
                s.operation=L"Media Foundation / WASAPI playback core";
                s.sample_rate=response.rate;
                s.rendered_estimate=response.position;
                s.duration_frames=response.duration;
                s.volume=static_cast<float>(response.gain)/10000;
                s.seekable=response.seekable!=0;
                s.missing_frames=response.missing;
                active=s.state==Playback::opening || s.state==Playback::playing ||
                       (s.state==Playback::paused && !response.paused);
                if (response.result!="ok" && response.result!="not_playing" &&
                    response.result!="seek_unavailable" && response.result!="queue_empty" && response.result!="stale_queue") {
                    s.state=Playback::error;
                    s.operation=response.result=="invalid_local_file" ? L"Local file is missing or unsupported by the playback core" :
                                                                         L"Playback core rejected the command";
                    if (SUCCEEDED(s.error)) s.error=E_FAIL;
                }
                {
                    std::lock_guard g(lock);
                    if (command.op==core::Op::stop)
                        stop_status=response.result=="ok" && s.state==Playback::idle && !response.track ?
                                    Stop::acknowledged : Stop::failed;
                    if (!pending.empty()) continue; // Don't displace newer UI intent.
                    snapshot=s;
                    track_info={response.track,response.slot,wide(response.title),file};
                    current_queue={queue_version,response.slot,titles};
                    acknowledged=response.revision;
                    desired_pause=response.paused!=0;
                }
                auto wait=WaitForMultipleObjects(2,events,FALSE,active?120:INFINITE);
                if (wait==WAIT_FAILED) throw WinError{win_error(),L"Wait for playback command"};
            }
        } catch (const WinError& e) { fail(e.code,e.operation); }
        catch (...) { fail(E_FAIL,L"Playback connection failed"); }
        pipe.reset();
    }
    void fail(HRESULT hr,const wchar_t* action) noexcept {
        std::lock_guard g(lock);
        dead=true; pending.clear();
        if (stop_status==Stop::pending) stop_status=Stop::failed;
        snapshot.state=Playback::error;
        snapshot.error=hr;
        snapshot.operation=action;
    }
};
CoreClient::CoreClient(std::wstring tag):conn_(std::make_unique<Connection>(std::move(tag))) {}
CoreClient::~CoreClient()=default;
PlaybackStatus CoreClient::status() const {
    std::lock_guard g(conn_->lock);
    return conn_->snapshot;
}
std::uint64_t CoreClient::acknowledged_revision() const {
    std::lock_guard g(conn_->lock);
    return conn_->acknowledged;
}
CoreClient::Track CoreClient::track() const {
    std::lock_guard g(conn_->lock);
    return conn_->track_info;
}
CoreClient::QueueView CoreClient::queue_view() const {
    std::lock_guard g(conn_->lock);
    return conn_->current_queue;
}
void CoreClient::choose(std::uint64_t version,unsigned index) {
    std::lock_guard g(conn_->lock);
    if (conn_->stop_status==Stop::pending) return;
    conn_->enqueue(core::Op::select,"select\t"+std::to_string(version)+"|"+std::to_string(index));
}
CoreClient::Stop CoreClient::stop_state() const {
    std::lock_guard g(conn_->lock);
    return conn_->stop_status;
}
void CoreClient::open_queue(std::span<const std::filesystem::path> files,unsigned index) {
    if (index>=files.size() || files.size()>256) throw WinError{E_INVALIDARG,L"Local playback queue supports up to 256 tracks"};
    auto command="queue\t"+std::to_string(index);
    for (const auto& file:files) {
        auto name=utf8(file.native());
        if (name.find('|')!=name.npos || command.size()+name.size()+1>core::max_line-32)
            throw WinError{E_INVALIDARG,L"Local playback queue is too large"};
        command+='|'; command+=name;
    }
    std::lock_guard g(conn_->lock);
    if (conn_->stop_status==Stop::pending) return;
    conn_->enqueue(core::Op::queue,std::move(command));
    auto gain=conn_->snapshot.volume;
    conn_->snapshot={.state=Playback::opening,.volume=gain};
    conn_->track_info={};
    conn_->desired_pause=false;
}
void CoreClient::step(int direction) {
    std::lock_guard g(conn_->lock);
    if (conn_->stop_status!=Stop::pending)
        conn_->enqueue(direction>0?core::Op::next:core::Op::previous,direction>0?"next":"previous");
}
void CoreClient::restart() {
    std::lock_guard g(conn_->lock);
    if (conn_->stop_status!=Stop::pending) conn_->enqueue(core::Op::restart,"restart");
}
void CoreClient::shuffle(bool enabled) {
    std::lock_guard g(conn_->lock);
    if (conn_->stop_status!=Stop::pending)
        conn_->enqueue(core::Op::shuffle,enabled?"shuffle\t1":"shuffle\t0");
}
bool CoreClient::seek(double fraction) {
    std::lock_guard g(conn_->lock);
    if (conn_->stop_status==Stop::pending || !conn_->snapshot.seekable || !std::isfinite(fraction)) return false;
    conn_->enqueue(core::Op::seek,"seek\t"+std::to_string(std::lround(std::clamp(fraction,0.,1.)*10000)));
    conn_->snapshot.state=Playback::opening;
    return true;
}
void CoreClient::set_volume(float gain) {
    auto v=std::clamp(gain,0.f,1.f);
    std::lock_guard g(conn_->lock);
    conn_->enqueue(core::Op::volume,"volume\t"+std::to_string(std::lround(v*10000)));
    conn_->snapshot.volume=v;
}
void CoreClient::stop() {
    std::lock_guard g(conn_->lock);
    conn_->pending.clear();
    conn_->enqueue(core::Op::stop,"stop");
    conn_->stop_status=Stop::pending;
}
void CoreClient::toggle_pause() {
    std::lock_guard g(conn_->lock);
    if (conn_->stop_status==Stop::pending) return;
    bool pause=!conn_->desired_pause;
    conn_->enqueue(pause?core::Op::pause:core::Op::resume,pause?"pause":"resume");
    conn_->desired_pause=pause;
}
}
