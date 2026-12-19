#pragma once
#include <windows.h>
#include <wrl/client.h>
#include <memory>

namespace lf {
using Microsoft::WRL::ComPtr;
struct WinError { HRESULT code; const wchar_t* operation; };
inline void check(HRESULT hr, const wchar_t* operation) {
    if (FAILED(hr)) throw WinError{hr,operation};
}
inline HRESULT win_error() noexcept {
    auto code=GetLastError();
    return code ? HRESULT_FROM_WIN32(code) : E_FAIL;
}
struct CloseEvent { void operator()(void* p) const noexcept { CloseHandle(p); } };
using Event=std::unique_ptr<void,CloseEvent>;
inline Event event(bool manual=false) {
    Event e(CreateEventW(nullptr,manual,FALSE,nullptr));
    if (!e) throw WinError{win_error(),L"CreateEvent"};
    return e;
}
struct Apartment {
    explicit Apartment(DWORD mode) { check(CoInitializeEx(nullptr,mode),L"COM initialization"); }
    ~Apartment() { CoUninitialize(); }
    Apartment(const Apartment&)=delete;
};
}
