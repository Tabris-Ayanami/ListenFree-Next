// Tests the production overlapped wait with a signalled audio-style event
// before connection, then cancels a second pending connect cleanly.
#include "local_pipe.hpp"

int main() {
    try {
        using namespace lf;
        const LocalPipe named(std::to_wstring(GetCurrentProcessId())+L"-"+std::to_wstring(GetTickCount64()));
        auto server=named.create();
        auto wake=event();
        OverlappedPipe op(server.get());
        DWORD count=0;
        Event client;
        if (ConnectNamedPipe(server.get(),op.prepare())) return 1;
        const DWORD error=GetLastError();
        if (error!=ERROR_IO_PENDING || !SetEvent(wake.get())) return 2;
        unsigned calls=0;
        if (!op.finish(error,count,[&] {
                if (++calls==1) return true;
                // No client connected yet. The only valid immediate wake
                // was our event, which must have been consumed, not polled.
                if (calls!=2 || WaitForSingleObject(wake.get(),0)!=WAIT_TIMEOUT) return false;
                auto h=CreateFileW(named.name.c_str(),GENERIC_READ|GENERIC_WRITE,0,nullptr,
                                   OPEN_EXISTING,0,nullptr);
                if (h==INVALID_HANDLE_VALUE) return false;
                client.reset(h);
                return true;
            },wake.get()) || calls!=2) return 3;
        client.reset();
        if (!DisconnectNamedPipe(server.get())) return 4;
        if (ConnectNamedPipe(server.get(),op.prepare())) return 5;
        const DWORD pending=GetLastError();
        if (pending!=ERROR_IO_PENDING || op.finish(pending,count,[]{return false;},wake.get())) return 6;
        return 0;
    } catch (...) { return 7; }
}
