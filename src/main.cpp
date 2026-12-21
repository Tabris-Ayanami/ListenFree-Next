#include "renderer.hpp"
#include "core_client.hpp"
#include <commdlg.h>
#include <shellapi.h>
#include <windowsx.h>
#include <algorithm>
#include <cwchar>
#include <cwctype>
#include <numeric>
#include <random>
#include <set>
#include <string>
#include <vector>

namespace {
using namespace lf;
constexpr UINT tick_id=1;
void alert(HWND window,const wchar_t* kind,WinError error) {
    wchar_t message[256]{};
    std::swprintf(message,256,L"%ls\nHRESULT: 0x%08lX",error.operation,static_cast<unsigned long>(error.code));
    MessageBoxW(window,message,kind,MB_OK|MB_ICONERROR);
}
struct App {
    HWND hwnd{};
    CoreClient audio;
    TrackArtReader track_art;
    std::filesystem::path art_path;
    std::unique_ptr<Renderer> render;
    std::vector<std::filesystem::path> files,visible;
    std::vector<int> indices;
    std::set<int> favorites;
    int current{-1}, scroll{};
    bool show_queue{}, collapsed{}, shuffle{}, volume_hover{}, grabbing{}, searching{};
    float saved_gain{1};
    bool seeking{};
    double seek_preview{-1};
    std::wstring search,title;
    Playback last{Playback::idle};
    std::uint64_t last_second{};
    unsigned initial_polls{};
    bool stopping{}, close_after_stop{};
    ULONGLONG stop_deadline{};
    std::uint64_t shown_track{}, drawn_queue_version{}, last_queue_version{};
    std::size_t drawn_queue_size{};
    int queue_scroll{};
    bool full_paint{true}, progress_paint{};
    std::mt19937 random{std::random_device{}()};

    float scale() const { return static_cast<float>(GetDpiForWindow(hwnd))/96.f; }
    Layout layout() const {
        RECT r{}; GetClientRect(hwnd,&r);
        return Layout(static_cast<float>(r.right)/scale(),static_cast<float>(r.bottom)/scale());
    }
    void dirty() {
        full_paint=true;
        InvalidateRect(hwnd,nullptr,FALSE);
    }
    void dirty_progress() {
        progress_paint=true;
        InvalidateRect(hwnd,nullptr,FALSE);
    }
    void rebuild() {
        auto lower=[](std::wstring s) {
            for (auto& c:s) c=static_cast<wchar_t>(std::towlower(c));
            return s;
        };
        auto q=lower(search);
        indices.clear(); visible.clear();
        for (int i=0;i<static_cast<int>(files.size());++i)
            if (q.empty() || lower(files[i].filename().wstring()).find(q)!=std::wstring::npos) {
                indices.push_back(i); visible.push_back(files[i]);
            }
        scroll=0;
        dirty();
    }
    int add(const std::filesystem::path& path) {
        const auto p=std::filesystem::absolute(path);
        DWORD f=GetFileAttributesW(p.c_str());
        if (f==INVALID_FILE_ATTRIBUTES || (f&FILE_ATTRIBUTE_DIRECTORY)) return -1;
        auto i=std::find(files.begin(),files.end(),p);
        if (i!=files.end()) return static_cast<int>(i-files.begin());
        files.push_back(p);
        return static_cast<int>(files.size()-1);
    }
    void load_art(const std::filesystem::path& path) {
        if (art_path==path) return;
        art_path=path;
        track_art.request(hwnd,art_path);
    }
    void begin(int index) {
        if (index<0 || index>=static_cast<int>(files.size())) return;
        if (stopping) return;
        audio.open_queue(files,static_cast<unsigned>(index));
        current=index;
        title=files[index].stem().wstring();
        load_art({});
        last=Playback::opening;
        last_second=0;
        SetTimer(hwnd,tick_id,150,nullptr);
        dirty();
    }
    void dialog() {
        std::vector<wchar_t> path(32768);
        OPENFILENAMEW ofn{};
        ofn.lStructSize=sizeof(ofn); ofn.hwndOwner=hwnd;
        ofn.lpstrFilter=L"音乐\0*.wav;*.mp3;*.flac;*.m4a;*.aac;*.wma\0所有文件\0*.*\0";
        ofn.lpstrFile=path.data(); ofn.nMaxFile=static_cast<DWORD>(path.size());
        ofn.Flags=OFN_EXPLORER|OFN_FILEMUSTEXIST|OFN_PATHMUSTEXIST|OFN_NOCHANGEDIR|OFN_ALLOWMULTISELECT;
        if (!GetOpenFileNameW(&ofn)) {
            if (auto result=CommDlgExtendedError()) alert(hwnd,L"打开文件",WinError{HRESULT_FROM_WIN32(result),L"File dialog"});
            return;
        }
        const wchar_t* entry=path.data()+std::wcslen(path.data())+1;
        int first=-1;
        if (!*entry) first=add(path.data());
        else for (;*entry;entry+=std::wcslen(entry)+1) {
            auto found=add(std::filesystem::path(path.data())/entry);
            if (first<0) first=found;
        }
        search.clear(); rebuild();
        if (first>=0) begin(first);
    }
    void drop(HDROP handle) {
        struct DropGuard { HDROP handle; ~DropGuard(){DragFinish(handle);} } drop_guard{handle};
        auto count=DragQueryFileW(handle,0xFFFFFFFF,nullptr,0);
        int first=-1;
        for (UINT i=0;i<count;++i) {
            auto n=DragQueryFileW(handle,i,nullptr,0);
            std::wstring path(static_cast<std::size_t>(n)+1,L'\0');
            if (!n || DragQueryFileW(handle,i,path.data(),n+1)!=n) continue;
            path.resize(n);
            auto index=add(path);
            if (first<0) first=index;
        }
        search.clear(); rebuild();
        if (first>=0) begin(first);
    }
    void step(int direction) {
        if (stopping) return;
        if (!audio.track().identity && current<0 && !files.empty()) {begin(0); return;}
        audio.step(direction);
        SetTimer(hwnd,tick_id,150,nullptr);
    }
    void request_stop() {
        if (stopping) return;
        audio.stop();
        stopping=true;
        stop_deadline=GetTickCount64()+11000;
        SetTimer(hwnd,tick_id,150,nullptr);
    }
    void play() {
        if (stopping) return;
        switch(audio.status().state) {
            case Playback::opening: case Playback::playing: case Playback::paused:
                audio.toggle_pause();
                SetTimer(hwnd,tick_id,150,nullptr);
                break;
            default:
                if (audio.track().identity) { audio.restart(); SetTimer(hwnd,tick_id,150,nullptr); }
                else if (!files.empty()) begin(current>=0 ? current : 0);
                else dialog();
        }
    }
    void timer() {
        if (stopping) {
            auto reply=audio.stop_state();
            if (reply==CoreClient::Stop::acknowledged) {
                stopping=false; current=-1; title.clear(); shown_track=0;
                load_art({});
                if (close_after_stop) { DestroyWindow(hwnd); return; }
                close_after_stop=false;
                last=Playback::opening;
                dirty();
            } else if (reply==CoreClient::Stop::failed || GetTickCount64()>=stop_deadline) {
                stopping=false; close_after_stop=false;
                last=Playback::error; // do not repeat the generic IPC alert
                alert(hwnd,L"停止播放未确认",{E_FAIL,L"Could not confirm the background player stopped"});
            } else return;
        }
        const auto a=audio.status();
        const auto track=audio.track();
        const auto queue=audio.queue_view();
        if (queue.version!=last_queue_version) {
            last_queue_version=queue.version; queue_scroll=0; dirty();
        }
        if (track.identity && track.identity!=shown_track) {
            shown_track=track.identity;
            if (files.empty()) show_queue=true;
            title=track.title;
            if (track.local_file) {
                const auto item=std::find(files.begin(),files.end(),*track.local_file);
                current=item==files.end()?-1:static_cast<int>(item-files.begin());
                load_art(*track.local_file);
            } else if (track.slot && track.slot<=files.size() &&
                       files[track.slot-1].stem().wstring()==track.title) {
                current=static_cast<int>(track.slot)-1;
                load_art(files[track.slot-1]);
            } else {
                current=-1;
                load_art({});
            }
            dirty();
        }
        if (a.state==Playback::error && last!=Playback::error) {
            last=a.state;
            KillTimer(hwnd,tick_id);
            dirty();
            alert(hwnd,L"播放失败",WinError{a.error,a.operation?a.operation:L"Audio playback"});
            return;
        }
        if (a.state==Playback::idle && current<0 && audio.acknowledged_revision()>=1) title.clear();
        if (a.state==Playback::paused || a.state==Playback::ended || a.state==Playback::error ||
            (a.state==Playback::idle && (++initial_polls>=36 || last!=Playback::idle)))
            KillTimer(hwnd,tick_id);
        auto seconds=a.sample_rate ? a.position()/a.sample_rate : 0;
        const bool state_changed=last!=a.state;
        const bool second_changed=last_second!=seconds;
        last=a.state; last_second=seconds;
        if (!IsIconic(hwnd)) {
            if (state_changed) dirty();
            else if (second_changed&&!collapsed&&!seeking) dirty_progress();
        }
    }
    void draw() {
        RECT r{}; GetClientRect(hwnd,&r);
        if (!render || IsIconic(hwnd) || r.right<=0 || r.bottom<=0) return;
        auto active=std::find(indices.begin(),indices.end(),current);
        int selection=active==indices.end() ? -1 : static_cast<int>(active-indices.begin());
        auto queue=audio.queue_view();
        auto titles=queue.titles ? std::span<const std::wstring>(*queue.titles) : std::span<const std::wstring>{};
        drawn_queue_version=queue.version;
        drawn_queue_size=titles.size();
        View v{visible,show_queue?queue_scroll:scroll,show_queue?static_cast<int>(queue.slot)-1:selection,
               volume_hover,show_queue,collapsed,shuffle,
               favorites.contains(current),title,search,audio.status(),seek_preview,titles,track_art.current()};
        if (title.empty() && (v.audio.state==Playback::playing || v.audio.state==Playback::paused))
            v.detail=L"后台播放";
        render->paint(static_cast<unsigned>(r.right),static_cast<unsigned>(r.bottom),scale(),v,progress_paint&&!full_paint);
        full_paint=false; progress_paint=false;
    }
    Box volume_slider(Layout l) const {
        return {l.volume.x-3,l.volume.y-119,l.volume.r+3,l.volume.y};
    }
    void slider(Layout l,float y) {
        audio.set_volume(1.f-(y-(l.volume.y-110))/101.f);
        dirty();
    }
    double seek_fraction(Layout l,float x) const {
        return std::clamp(static_cast<double>((x-l.progress.x)/(l.progress.r-l.progress.x)),0.,1.);
    }
    void release_pointer(float x) {
        if (seeking) {
            const auto fraction=seek_fraction(layout(),x);
            seeking=false;
            seek_preview=-1;
            ReleaseCapture();
            if (audio.seek(fraction)) {
                last=Playback::opening;
                last_second=0;
                SetTimer(hwnd,tick_id,150,nullptr);
            }
            dirty();
        } else if (grabbing) {
            grabbing=false;
            ReleaseCapture();
        }
    }
    void cancel_pointer() {
        grabbing=false;
        if (seeking) {
            seeking=false;
            seek_preview=-1;
            dirty();
        }
    }
    void click(float x,float y) {
        auto l=layout();
        searching=l.search.has(x,y);
        if (searching) return;
        if (l.open.has(x,y)) dialog();
        else if (!collapsed && audio.status().seekable &&
                 Box{l.progress.x,l.progress.y-5,l.progress.r,l.progress.b+5}.has(x,y)) {
            seeking=true;
            seek_preview=seek_fraction(l,x);
            SetCapture(hwnd);
        } else if (l.play.has(x,y)) play();
        else if (l.back.has(x,y)) step(-1);
        else if (l.next.has(x,y)) step(1);
        else if (collapsed && x>l.collapse.x && y>=l.island.y) collapsed=false;
        else if (!collapsed && l.collapse.has(x,y)) { collapsed=true; volume_hover=false; }
        else if (!collapsed && l.fav.has(x,y) && current>=0) {
            if (!favorites.erase(current)) favorites.insert(current);
        } else if (!collapsed && l.mode.has(x,y)) { audio.shuffle(!shuffle); shuffle=!shuffle; }
        else if (!collapsed && l.queue.has(x,y)) show_queue=!show_queue;
        else if (!collapsed && l.volume.has(x,y)) {
            auto gain=audio.status().volume;
            if (gain>0) { saved_gain=gain; audio.set_volume(0); }
            else audio.set_volume(saved_gain);
        } else if (!collapsed && volume_hover && volume_slider(l).has(x,y)) {
            grabbing=true; SetCapture(hwnd); slider(l,y);
        } else if (!l.island.has(x,y) && l.list.has(x,y)) {
            auto idx=(show_queue?queue_scroll:scroll)+static_cast<int>((y-l.list.y)/Layout::row);
            if (show_queue) {
                if (!stopping && idx>=0 && static_cast<std::size_t>(idx)<drawn_queue_size) {
                    audio.choose(drawn_queue_version,static_cast<unsigned>(idx));
                    SetTimer(hwnd,tick_id,150,nullptr);
                }
            } else if (idx>=0 && idx<static_cast<int>(indices.size())) begin(indices[idx]);
        }
        dirty();
    }
    void mouse(float x,float y) {
        auto l=layout();
        if (seeking) { seek_preview=seek_fraction(l,x); dirty(); return; }
        if (grabbing) { slider(l,y); return; }
        bool on=!collapsed && (l.volume.has(x,y) || (volume_hover && volume_slider(l).has(x,y)));
        if (on!=volume_hover) { volume_hover=on; dirty(); }
        TRACKMOUSEEVENT leave{sizeof(leave),TME_LEAVE,hwnd,0}; TrackMouseEvent(&leave);
    }
    void wheel(float x,float y,int delta) {
        auto l=layout();
        if (!collapsed && (l.volume.has(x,y) || (volume_hover && volume_slider(l).has(x,y))))
            audio.set_volume(audio.status().volume+static_cast<float>(delta)/WHEEL_DELTA*.05f);
        else if (l.list.has(x,y)) {
            auto rows=std::max(1,static_cast<int>((l.island.y-l.list.y)/Layout::row));
            auto& offset=show_queue?queue_scroll:scroll;
            auto count=show_queue?drawn_queue_size:indices.size();
            offset=std::clamp(offset-(delta>0?3:-3),0,std::max(0,static_cast<int>(count)-rows));
        }
        dirty();
    }
};

LRESULT CALLBACK window_proc(HWND w,UINT message,WPARAM wp,LPARAM lp) {
    auto app=reinterpret_cast<App*>(GetWindowLongPtrW(w,GWLP_USERDATA));
    if (message==WM_NCCREATE) {
        app=static_cast<App*>(reinterpret_cast<CREATESTRUCTW*>(lp)->lpCreateParams);
        app->hwnd=w;
        SetWindowLongPtrW(w,GWLP_USERDATA,reinterpret_cast<LONG_PTR>(app));
    }
    if (!app) return DefWindowProcW(w,message,wp,lp);
    try {
        switch(message) {
            case WM_ERASEBKGND: return 1;
            case WM_SIZE: if (wp!=SIZE_MINIMIZED) app->dirty(); return 0;
            case WM_GETMINMAXINFO: {
                auto* minmax=reinterpret_cast<MINMAXINFO*>(lp);
                auto scale=app->scale();
                minmax->ptMinTrackSize={static_cast<LONG>(780*scale),static_cast<LONG>(455*scale)};
                return 0;
            }
            case WM_DPICHANGED: {
                auto& r=*reinterpret_cast<const RECT*>(lp);
                SetWindowPos(w,nullptr,r.left,r.top,r.right-r.left,r.bottom-r.top,SWP_NOZORDER|SWP_NOACTIVATE);
                app->dirty(); return 0;
            }
            case WM_PAINT: {
                PAINTSTRUCT paint{};
                BeginPaint(w,&paint);
                try { app->draw(); } catch (...) { EndPaint(w,&paint); throw; }
                EndPaint(w,&paint);
                return 0;
            }
            case TrackArtReader::ready: app->dirty(); return 0;
            case WM_TIMER: if (wp==tick_id) app->timer(); return 0;
            case WM_DROPFILES: app->drop(reinterpret_cast<HDROP>(wp)); return 0;
            case WM_LBUTTONDOWN:
                app->click(static_cast<float>(GET_X_LPARAM(lp))/app->scale(),static_cast<float>(GET_Y_LPARAM(lp))/app->scale()); return 0;
            case WM_LBUTTONUP:
                app->release_pointer(static_cast<float>(GET_X_LPARAM(lp))/app->scale()); return 0;
            case WM_CAPTURECHANGED: app->cancel_pointer(); return 0;
            case WM_MOUSEMOVE:
                app->mouse(static_cast<float>(GET_X_LPARAM(lp))/app->scale(),static_cast<float>(GET_Y_LPARAM(lp))/app->scale()); return 0;
            case WM_MOUSELEAVE:
                if (!app->grabbing) { app->volume_hover=false; app->dirty(); } return 0;
            case WM_MOUSEWHEEL: {
                POINT p{GET_X_LPARAM(lp),GET_Y_LPARAM(lp)};
                ScreenToClient(w,&p);
                app->wheel(static_cast<float>(p.x)/app->scale(),static_cast<float>(p.y)/app->scale(),GET_WHEEL_DELTA_WPARAM(wp));
                return 0;
            }
            case WM_KEYDOWN:
                if (GetKeyState(VK_CONTROL)<0 && GetKeyState(VK_SHIFT)<0 && wp=='Q') {
                    app->request_stop();
                    return 0;
                }
                if (GetKeyState(VK_CONTROL)<0 && wp=='O') { app->dialog(); return 0; }
                if (GetKeyState(VK_CONTROL)<0 && wp=='F') { app->searching=true; return 0; }
                if (wp==VK_SPACE && !app->searching && !(lp&(1L<<30))) { app->play(); return 0; }
                if (wp==VK_ESCAPE) { app->searching=false; app->search.clear(); app->rebuild(); return 0; }
                break;
            case WM_CHAR:
                if (app->searching) {
                    if (wp==L'\b' && !app->search.empty()) app->search.pop_back();
                    else if (wp>=32 && wp!=127 && app->search.size()<128) app->search.push_back(static_cast<wchar_t>(wp));
                    else return 0;
                    app->rebuild(); return 0;
                }
                break;
            case WM_CLOSE:
                if (app->stopping) { app->close_after_stop=true; return 0; }
                break;
            case WM_DESTROY: PostQuitMessage(0); return 0;
        }
    } catch (const WinError& e) {
        if (message==WM_PAINT) { app->render.reset(); DestroyWindow(w); }
        alert(message==WM_PAINT ? nullptr : w,L"ListenFree Next",e);
        return 0;
    } catch (...) {
        if (message==WM_PAINT) { app->render.reset(); DestroyWindow(w); }
        alert(message==WM_PAINT ? nullptr : w,L"ListenFree Next",{E_FAIL,L"Unexpected application error"});
        return 0;
    }
    return DefWindowProcW(w,message,wp,lp);
}
}
int WINAPI wWinMain(HINSTANCE instance,HINSTANCE,PWSTR,int show) {
    try {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        Apartment com(COINIT_APARTMENTTHREADED);
        App app;
        WNDCLASSW cls{};
        cls.hInstance=instance; cls.lpszClassName=L"ListenFreeNextMain";
        cls.hCursor=LoadCursorW(nullptr,IDC_ARROW); cls.lpfnWndProc=window_proc;
        if (!RegisterClassW(&cls)) throw WinError{win_error(),L"Register player window"};
        auto w=CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP,cls.lpszClassName,L"ListenFree Next",
                               WS_OVERLAPPEDWINDOW,CW_USEDEFAULT,CW_USEDEFAULT,1120,730,
                               nullptr,nullptr,instance,&app);
        if (!w) throw WinError{win_error(),L"Create player window"};
        app.render=std::make_unique<Renderer>(w);
        DragAcceptFiles(w,TRUE);
        ShowWindow(w,show);
        SetTimer(w,tick_id,150,nullptr);
        int argc=0;
        struct LocalFreeArgs { void operator()(wchar_t** args) const noexcept {LocalFree(args);} };
        std::unique_ptr<wchar_t*,LocalFreeArgs> args(CommandLineToArgvW(GetCommandLineW(),&argc));
        int first=-1;
        for (int i=1;args && i<argc;++i) {
            auto added=app.add(args.get()[i]);
            if (first<0) first=added;
        }
        if (first>=0) { app.rebuild(); app.begin(first); }
        MSG message{};
        BOOL result;
        while ((result=GetMessageW(&message,nullptr,0,0))>0) {
            TranslateMessage(&message); DispatchMessageW(&message);
        }
        return result<0 ? 1 : static_cast<int>(message.wParam);
    } catch (const WinError& e) {
        alert(nullptr,L"ListenFree Next 无法启动",e);
    } catch (...) {
        alert(nullptr,L"ListenFree Next 无法启动",{E_FAIL,L"Unexpected initialization error"});
    }
    return 1;
}
