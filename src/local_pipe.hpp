#pragma once
#include "win.hpp"
#include <sddl.h>
#include <stdexcept>
#include <vector>
#include <string>
#include <string_view>

namespace lf {
struct FreeLocal { void operator()(void* p) const noexcept { LocalFree(p); } };
using LocalMemory=std::unique_ptr<void,FreeLocal>;

inline std::wstring user_sid(HANDLE process) {
    HANDLE raw{};
    if (!OpenProcessToken(process,TOKEN_QUERY,&raw)) throw WinError{win_error(),L"Open process access token"};
    Event token(raw);
    DWORD bytes=0;
    GetTokenInformation(token.get(),TokenUser,nullptr,0,&bytes);
    if (!bytes) throw WinError{win_error(),L"Size process SID"};
    std::vector<std::byte> memory(bytes);
    if (!GetTokenInformation(token.get(),TokenUser,memory.data(),bytes,&bytes))
        throw WinError{win_error(),L"Get process SID"};
    LPWSTR sid=nullptr;
    if (!ConvertSidToStringSidW(reinterpret_cast<TOKEN_USER*>(memory.data())->User.Sid,&sid))
        throw WinError{win_error(),L"Encode process SID"};
    LocalMemory cleanup(sid);
    return sid;
}

struct LocalPipe {
    DWORD session=0;
    std::wstring sid=user_sid(GetCurrentProcess());
    std::wstring name;
    explicit LocalPipe(std::wstring_view isolated_test={}) {
        if (!ProcessIdToSessionId(GetCurrentProcessId(),&session))
            throw WinError{win_error(),L"Get interactive Windows session"};
        name=L"\\\\.\\pipe\\ListenFreeNext.native.dev.v3."+std::to_wstring(session)+L"."+sid;
        if (!isolated_test.empty()) {
            if (isolated_test.size()>40 || isolated_test.find_first_not_of(L"0123456789-")!=isolated_test.npos)
                throw WinError{E_INVALIDARG,L"Invalid test pipe namespace"};
            name+=L".test.";
            name+=isolated_test;
        }
    }
    Event create() const {
        PSECURITY_DESCRIPTOR sd=nullptr;
        auto descriptor=L"D:P(A;;GA;;;"+sid+L")";
        if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(descriptor.c_str(),SDDL_REVISION_1,&sd,nullptr))
            throw WinError{win_error(),L"Set current-user pipe access"};
        LocalMemory cleanup(sd);
        SECURITY_ATTRIBUTES attrs{sizeof(attrs),sd,FALSE};
        auto raw=CreateNamedPipeW(name.c_str(),PIPE_ACCESS_DUPLEX|FILE_FLAG_OVERLAPPED|FILE_FLAG_FIRST_PIPE_INSTANCE,
              PIPE_TYPE_MESSAGE|PIPE_READMODE_MESSAGE|PIPE_WAIT|PIPE_REJECT_REMOTE_CLIENTS,1,65536,65536,0,&attrs);
        if (raw==INVALID_HANDLE_VALUE) throw WinError{win_error(),L"Create private playback pipe"};
        return Event(raw);
    }
};

class OverlappedPipe {
    Event signal_=event(true);
    OVERLAPPED op_{};
    HANDLE pipe_;
public:
    explicit OverlappedPipe(HANDLE pipe):pipe_(pipe) { op_.hEvent=signal_.get(); }
    ~OverlappedPipe() = default;
    OVERLAPPED* prepare() noexcept {
        ResetEvent(signal_.get());
        op_=OVERLAPPED{};
        op_.hEvent=signal_.get();
        return &op_;
    }
    // A canceled operation is drained before the stack buffer/OVERLAPPED dies.
    template<class Continue> bool finish(DWORD error,DWORD& count,Continue keep_waiting,
                                         HANDLE wake=nullptr) {
        if (error!=ERROR_IO_PENDING) return false;
        const HANDLE waits[]{signal_.get(),wake};
        while (keep_waiting()) {
            // Pipe completion has priority when both handles are signaled.
            // An audio wake runs housekeeping, not cancellation or a new I/O.
            auto wait=WaitForMultipleObjects(wake ? 2u : 1u,waits,FALSE,200);
            if (wait==WAIT_OBJECT_0)
                return GetOverlappedResult(pipe_,&op_,&count,FALSE)!=FALSE;
            if (wait!=WAIT_TIMEOUT && !(wake && wait==WAIT_OBJECT_0+1)) break;
        }
        CancelIoEx(pipe_,&op_);
        GetOverlappedResult(pipe_,&op_,&count,TRUE);
        return false;
    }
};
}
