#include "core_client.hpp"
#include "core_protocol.hpp"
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
struct Attributes {
    std::vector<std::byte> storage;
    LPPROC_THREAD_ATTRIBUTE_LIST list{};
    Attributes() {
        SIZE_T size=0;
        InitializeProcThreadAttributeList(nullptr,1,0,&size);
        if (!size) throw WinError{win_error(),L"Size child handle list"};
        storage.resize(size);
        auto p=reinterpret_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(storage.data());
        if (!InitializeProcThreadAttributeList(p,1,0,&size))
            throw WinError{win_error(),L"Initialize child handle list"};
        list=p;
    }
    ~Attributes() { DeleteProcThreadAttributeList(list); }
};
std::filesystem::path sibling() {
    std::wstring image(32768,L'\0');
    const auto n=GetModuleFileNameW(nullptr,image.data(),static_cast<DWORD>(image.size()));
    if (!n || n>=image.size()) throw WinError{win_error(),L"Find player directory"};
    image.resize(n);
    return std::filesystem::path(image).parent_path()/L"ListenFreeNextCore.exe";
}
void pipe_pair(Event& receive,Event& send) {
    SECURITY_ATTRIBUTES attr{sizeof(attr),nullptr,TRUE};
    HANDLE r{},w{};
    if (!CreatePipe(&r,&w,&attr,65536)) throw WinError{win_error(),L"Create core control pipe"};
    receive.reset(r); send.reset(w);
}
void private_handle(HANDLE handle) {
    if (!SetHandleInformation(handle,HANDLE_FLAG_INHERIT,0))
        throw WinError{win_error(),L"Protect parent pipe handle"};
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
    Event process,output,input, wake=event(), quit=event(true), done=event(true);
    mutable std::mutex lock;
    std::deque<Command> pending;
    PlaybackStatus snapshot{};
    bool desired_pause{}, dead{};
    std::uint64_t acknowledged{};
    std::jthread worker;

    Connection() {
        Event child_in,child_out;
        pipe_pair(child_in,input);
        pipe_pair(output,child_out);
        private_handle(input.get());
        private_handle(output.get());
        SECURITY_ATTRIBUTES sa{sizeof(sa),nullptr,TRUE};
        auto nul=CreateFileW(L"NUL",GENERIC_WRITE,FILE_SHARE_READ|FILE_SHARE_WRITE,&sa,
                             OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,nullptr);
        if (nul==INVALID_HANDLE_VALUE) throw WinError{win_error(),L"Prepare child diagnostics handle"};
        Event child_err(nul);
        HANDLE handles[]{child_in.get(),child_out.get(),child_err.get()};
        Attributes attrs;
        if (!UpdateProcThreadAttribute(attrs.list,0,PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                                       handles,sizeof(handles),nullptr,nullptr))
            throw WinError{win_error(),L"Restrict child handle inheritance"};
        STARTUPINFOEXW start{};
        start.StartupInfo.cb=sizeof(start);
        start.StartupInfo.dwFlags=STARTF_USESTDHANDLES;
        start.StartupInfo.hStdInput=child_in.get();
        start.StartupInfo.hStdOutput=child_out.get();
        start.StartupInfo.hStdError=child_err.get();
        start.lpAttributeList=attrs.list;
        auto exe=sibling();
        PROCESS_INFORMATION pi{};
        if (!CreateProcessW(exe.c_str(),nullptr,nullptr,nullptr,TRUE,
            EXTENDED_STARTUPINFO_PRESENT|CREATE_NO_WINDOW,nullptr,nullptr,&start.StartupInfo,&pi))
            throw WinError{win_error(),L"Start ListenFreeNextCore.exe next to the player"};
        process.reset(pi.hProcess);
        CloseHandle(pi.hThread);
        child_in.reset(); child_out.reset(); child_err.reset();
        try { worker=std::jthread([this]{ run(); }); }
        catch (...) { TerminateProcess(process.get(),1); throw; }
    }
    ~Connection() {
        SetEvent(quit.get());
        if (WaitForSingleObject(done.get(),800)!=WAIT_OBJECT_0)
            TerminateProcess(process.get(),1);
        worker.join(); // Terminating the child breaks the pipe if the broker is blocked.
        input.reset();
        if (WaitForSingleObject(process.get(),800)!=WAIT_OBJECT_0)
            TerminateProcess(process.get(),1);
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
        DWORD sent=0;
        if (!WriteFile(input.get(),request.data(),static_cast<DWORD>(request.size()),&sent,nullptr) ||
            sent!=request.size()) throw WinError{HRESULT_FROM_WIN32(ERROR_BROKEN_PIPE),L"Send playback command"};
        std::string response;
        std::array<char,512> buf{};
        const auto end=GetTickCount64()+5000;
        while (!exiting()) {
            if (GetTickCount64()>=end) throw WinError{HRESULT_FROM_WIN32(ERROR_TIMEOUT),L"Playback core response timeout"};
            DWORD ready=0;
            if (!PeekNamedPipe(output.get(),nullptr,0,nullptr,&ready,nullptr))
                throw WinError{win_error(),L"Read playback core pipe"};
            if (!ready) {
                WaitForSingleObject(quit.get(),10);
                continue;
            }
            DWORD read=0;
            if (!ReadFile(output.get(),buf.data(),std::min<DWORD>(ready,512),&read,nullptr) || !read)
                throw WinError{win_error(),L"Read playback core reply"};
            response.append(buf.data(),read);
            auto newline=response.find('\n');
            if (response.size()>512 || (newline!=response.npos && newline+1!=response.size()))
                throw WinError{E_FAIL,L"Invalid playback core reply framing"};
            if (newline!=response.npos) { response.pop_back(); return response; }
        }
        return {};
    }
    void run() noexcept {
        try {
            bool active=true; // first status also verifies the protocol.
            std::uint64_t id=0;
            HANDLE events[]{quit.get(),wake.get(),process.get()};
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
                    response.result!="seek_unavailable") {
                    s.state=Playback::error;
                    s.operation=response.result=="invalid_local_file" ? L"Local file is missing or unsupported by the playback core" :
                                                                         L"Playback core rejected the command";
                    if (SUCCEEDED(s.error)) s.error=E_FAIL;
                }
                {
                    std::lock_guard g(lock);
                    if (!pending.empty()) continue; // Don't displace newer UI intent.
                    snapshot=s;
                    acknowledged=response.revision;
                    desired_pause=response.paused!=0;
                }
                auto wait=WaitForMultipleObjects(3,events,FALSE,active?120:INFINITE);
                if (wait==WAIT_OBJECT_0+2) throw WinError{HRESULT_FROM_WIN32(ERROR_BROKEN_PIPE),L"Playback core exited"};
                if (wait==WAIT_FAILED) throw WinError{win_error(),L"Wait for playback command"};
            }
        } catch (const WinError& e) { fail(e.code,e.operation); }
        catch (...) { fail(E_FAIL,L"Playback connection failed"); }
        SetEvent(done.get());
    }
    void fail(HRESULT hr,const wchar_t* action) noexcept {
        std::lock_guard g(lock);
        dead=true; pending.clear();
        snapshot.state=Playback::error;
        snapshot.error=hr;
        snapshot.operation=action;
    }
};
CoreClient::CoreClient():conn_(std::make_unique<Connection>()) {}
CoreClient::~CoreClient()=default;
PlaybackStatus CoreClient::status() const {
    std::lock_guard g(conn_->lock);
    return conn_->snapshot;
}
std::uint64_t CoreClient::acknowledged_revision() const {
    std::lock_guard g(conn_->lock);
    return conn_->acknowledged;
}
void CoreClient::open(const std::filesystem::path& path) {
    auto command="open\t"+utf8(path.native());
    std::lock_guard g(conn_->lock);
    conn_->enqueue(core::Op::open,std::move(command));
    auto gain=conn_->snapshot.volume;
    conn_->snapshot={.state=Playback::opening,.volume=gain};
    conn_->desired_pause=false;
}
bool CoreClient::seek(double fraction) {
    std::lock_guard g(conn_->lock);
    if (!conn_->snapshot.seekable || !std::isfinite(fraction)) return false;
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
void CoreClient::toggle_pause() {
    std::lock_guard g(conn_->lock);
    bool pause=!conn_->desired_pause;
    conn_->enqueue(pause?core::Op::pause:core::Op::resume,pause?"pause":"resume");
    conn_->desired_pause=pause;
}
}
