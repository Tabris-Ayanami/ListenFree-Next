#include "renderer.hpp"
#include "glass.hpp"
#include "ui/theme/glass_text.hpp"
#include "progress_damage.hpp"
#include "ui/icons/island_icons.hpp"
#include <d2d1_1.h>
#include <d3d11.h>
#include <d3dcompiler.h>
#include <dcomp.h>
#include <dwrite.h>
#include <dxgi1_2.h>
#include <algorithm>
#include <array>
#include <cstring>
#include <cwchar>

namespace lf {
Layout::Layout(float w,float h) noexcept {
    const float cx=w*.5f, y=h-96;
    side={16,16,215,h-16};
    island={16,y,w-16,h-16};
    open={w-122,27,w-29,59};
    search={w-393,27,w-132,59};
    list={235,124,w-24,std::max(124.f,y-10.f)};
    cover={29,y+11,68,y+50}; title={80,y+7,cx-103,y+52};
    back={cx-92,y+8,cx-44,y+50}; play={cx-27,y+6,cx+27,y+51}; next={cx+44,y+8,cx+92,y+50};
    fav={w-229,y+9,w-194,y+51}; mode={w-190,y+9,w-155,y+51}; queue={w-151,y+9,w-116,y+51};
    volume={w-112,y+9,w-77,y+51}; collapse={w-73,y+9,w-38,y+51};
    progress={89,y+59,w-89,y+72};
}
namespace {
D2D1_RECT_F d2d(Box b) { return D2D1::RectF(b.x,b.y,b.r,b.b); }
constexpr auto clear=D2D1_COLOR_F{0.037f,0.043f,0.064f,1.f};
constexpr auto normal=D2D1_COLOR_F{0.94f,0.96f,1.f,1.f};
constexpr auto muted=D2D1_COLOR_F{0.62f,0.68f,0.78f,1.f};
D2D1_COLOR_F ink(ui::Srgb c) {
    return {c.r/255.f,c.g/255.f,c.b/255.f,1.f};
}
constexpr auto accent=D2D1_COLOR_F{0.99f,0.50f,0.61f,1.f};
}
struct Renderer::Gpu {
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    ComPtr<IDXGISwapChain1> swap;
    ComPtr<IDCompositionDevice> composition;
    ComPtr<IDCompositionTarget> target;
    ComPtr<IDCompositionVisual> visual;
    ComPtr<ID2D1Factory1> factory2d;
    ComPtr<ID2D1Device> device2d;
    ComPtr<ID2D1DeviceContext> draw;
    ComPtr<IDWriteFactory> write;
    ComPtr<IDWriteTextFormat> body, heading, center, small, island_title, island_credits;
    const ui::Palette island_theme=ui::theme_tokens(ui::ThemeMode::dark);
    const float island_text_limit=ui::dark_text_background_limit(island_theme);
    ComPtr<IDWriteInlineObject> ellipsis;
    ComPtr<ID2D1SolidColorBrush> brush;
    ComPtr<ID2D1PathGeometry> transport_triangle;
    struct IslandIcon {
        ComPtr<ID2D1PathGeometry> geometry;
        bool fill{};
        float stroke{};
    };
    std::array<std::array<IslandIcon,ui::kAllIconVariants.size()>,ui::kAllIconIds.size()> island_icons{};
    ComPtr<ID2D1StrokeStyle> island_stroke;
    ComPtr<ID3D11VertexShader> vs;
    ComPtr<ID3D11PixelShader> ps;
    ComPtr<ID3D11Buffer> layout;
    ComPtr<ID3D11SamplerState> sampler;
    ComPtr<ID3D11Texture2D> texture, back, static_glass;
    ComPtr<ID3D11ShaderResourceView> scene;
    ComPtr<ID3D11RenderTargetView> static_target;
    ComPtr<ID2D1Bitmap1> scene_bitmap, display_bitmap, artwork;
    std::shared_ptr<const TrackArt> artwork_data;
    unsigned w{},h{};
    float cached_dpi{};
    bool strip_enabled{true}, frame_valid{};

    Gpu(HWND hwnd) {
        check(D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_HARDWARE,nullptr,D3D11_CREATE_DEVICE_BGRA_SUPPORT,
              nullptr,0,D3D11_SDK_VERSION,device.GetAddressOf(),nullptr,context.GetAddressOf()),L"Create D3D11 hardware device");
        ComPtr<IDXGIDevice> dx;
        check(device.As(&dx),L"Get DXGI device");
        ComPtr<IDXGIAdapter> adapter;
        check(dx->GetAdapter(adapter.GetAddressOf()),L"Get graphics adapter");
        ComPtr<IDXGIFactory2> factory;
        check(adapter->GetParent(IID_PPV_ARGS(factory.GetAddressOf())),L"Get DXGI factory");
        DXGI_SWAP_CHAIN_DESC1 desc{};
        desc.Width=1; desc.Height=1; desc.Format=DXGI_FORMAT_B8G8R8A8_UNORM;
        desc.SampleDesc.Count=1; desc.BufferUsage=DXGI_USAGE_RENDER_TARGET_OUTPUT;
        desc.BufferCount=2; desc.Scaling=DXGI_SCALING_STRETCH;
        desc.SwapEffect=DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
        desc.AlphaMode=DXGI_ALPHA_MODE_PREMULTIPLIED;
        check(factory->CreateSwapChainForComposition(device.Get(),&desc,nullptr,swap.GetAddressOf()),L"Create composition swap chain");
        check(DCompositionCreateDevice(dx.Get(),IID_PPV_ARGS(composition.GetAddressOf())),L"Create DirectComposition device");
        check(composition->CreateTargetForHwnd(hwnd,TRUE,target.GetAddressOf()),L"Target player window");
        check(composition->CreateVisual(visual.GetAddressOf()),L"Create player visual");
        check(visual->SetContent(swap.Get()),L"Bind composition visual");
        check(target->SetRoot(visual.Get()),L"Set composition root");
        check(composition->Commit(),L"Commit player visual");

        check(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED,__uuidof(ID2D1Factory1),nullptr,reinterpret_cast<void**>(factory2d.GetAddressOf())),L"Create Direct2D factory");
        check(factory2d->CreateDevice(dx.Get(),device2d.GetAddressOf()),L"Create Direct2D device");
        check(device2d->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE,draw.GetAddressOf()),L"Create Direct2D context");
        check(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED,__uuidof(IDWriteFactory),
              reinterpret_cast<IUnknown**>(write.GetAddressOf())),L"Create DirectWrite factory");
        body=font(14,DWRITE_FONT_WEIGHT_NORMAL);
        heading=font(26,DWRITE_FONT_WEIGHT_SEMI_BOLD);
        center=font(16,DWRITE_FONT_WEIGHT_SEMI_BOLD);
        small=font(island_theme.fonts.caption.size_dip,DWRITE_FONT_WEIGHT_NORMAL);
        island_title=font(island_theme.fonts.island_title.size_dip,DWRITE_FONT_WEIGHT_SEMI_BOLD);
        island_credits=font(island_theme.fonts.secondary.size_dip,DWRITE_FONT_WEIGHT_NORMAL);
        check(center->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER),L"Set text alignment");
        check(write->CreateEllipsisTrimmingSign(body.Get(),ellipsis.GetAddressOf()),L"Create ellipsis");
        DWRITE_TRIMMING trim{DWRITE_TRIMMING_GRANULARITY_CHARACTER,0,0};
        check(body->SetTrimming(&trim,ellipsis.Get()),L"Trim long titles");
        check(island_title->SetTrimming(&trim,ellipsis.Get()),L"Trim island title");
        check(island_credits->SetTrimming(&trim,ellipsis.Get()),L"Trim island credits");
        check(draw->CreateSolidColorBrush(normal,brush.GetAddressOf()),L"Create drawing brush");

        check(factory2d->CreatePathGeometry(transport_triangle.GetAddressOf()),L"Create transport icon");
        ComPtr<ID2D1GeometrySink> triangle_sink;
        check(transport_triangle->Open(triangle_sink.GetAddressOf()),L"Open transport icon");
        triangle_sink->BeginFigure(D2D1::Point2F(-5,-7),D2D1_FIGURE_BEGIN_FILLED);
        triangle_sink->AddLine(D2D1::Point2F(6,0));
        triangle_sink->AddLine(D2D1::Point2F(-5,7));
        triangle_sink->EndFigure(D2D1_FIGURE_END_CLOSED);
        check(triangle_sink->Close(),L"Close transport icon");
        build_island_icons();
        auto compile=[&](const char* entry,const char* profile) {
            ComPtr<ID3DBlob> object, errors;
            auto hr=D3DCompile(shader_source,sizeof(shader_source)-1,"glass.hlsl",nullptr,nullptr,
                              entry,profile,D3DCOMPILE_ENABLE_STRICTNESS|D3DCOMPILE_OPTIMIZATION_LEVEL3,0,
                              object.GetAddressOf(),errors.GetAddressOf());
            if (errors) OutputDebugStringA(static_cast<const char*>(errors->GetBufferPointer()));
            check(hr,L"Compile glass shader");
            return object;
        };
        auto v=compile("VS","vs_4_0"),p=compile("PS","ps_4_0");
        check(device->CreateVertexShader(v->GetBufferPointer(),v->GetBufferSize(),nullptr,vs.GetAddressOf()),L"Create vertex shader");
        check(device->CreatePixelShader(p->GetBufferPointer(),p->GetBufferSize(),nullptr,ps.GetAddressOf()),L"Create glass pixel shader");
        D3D11_BUFFER_DESC buffer{};
        buffer.ByteWidth=80; buffer.Usage=D3D11_USAGE_DEFAULT; buffer.BindFlags=D3D11_BIND_CONSTANT_BUFFER;
        check(device->CreateBuffer(&buffer,nullptr,layout.GetAddressOf()),L"Create glass layout buffer");
        D3D11_SAMPLER_DESC sd{};
        sd.Filter=D3D11_FILTER_MIN_MAG_MIP_LINEAR; sd.AddressU=sd.AddressV=sd.AddressW=D3D11_TEXTURE_ADDRESS_CLAMP;
        sd.ComparisonFunc=D3D11_COMPARISON_NEVER; sd.MaxLOD=D3D11_FLOAT32_MAX;
        check(device->CreateSamplerState(&sd,sampler.GetAddressOf()),L"Create shader sampler");
    }

    ComPtr<IDWriteTextFormat> font(float size,DWRITE_FONT_WEIGHT weight) {
        ComPtr<IDWriteTextFormat> f;
        check(write->CreateTextFormat(L"Segoe UI",nullptr,weight,DWRITE_FONT_STYLE_NORMAL,
              DWRITE_FONT_STRETCH_NORMAL,size,L"",f.GetAddressOf()),L"Create text format");
        check(f->SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP),L"Set text wrapping");
        check(f->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER),L"Set paragraph alignment");
        return f;
    }
    ComPtr<ID2D1Bitmap1> bitmap(ID3D11Texture2D* source) {
        ComPtr<IDXGISurface> surface;
        check(source->QueryInterface(IID_PPV_ARGS(surface.GetAddressOf())),L"Get drawing surface");
        D2D1_BITMAP_PROPERTIES1 flags{};
        flags.pixelFormat={DXGI_FORMAT_B8G8R8A8_UNORM,D2D1_ALPHA_MODE_PREMULTIPLIED};
        flags.dpiX=flags.dpiY=96;
        flags.bitmapOptions=D2D1_BITMAP_OPTIONS_TARGET|D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
        ComPtr<ID2D1Bitmap1> result;
        check(draw->CreateBitmapFromDxgiSurface(surface.Get(),&flags,result.GetAddressOf()),L"Wrap Direct2D surface");
        return result;
    }
    void resize(unsigned width,unsigned height) {
        draw->SetTarget(nullptr);
        context->ClearState();
        display_bitmap.Reset(); scene_bitmap.Reset();
        static_target.Reset(); static_glass.Reset(); back.Reset(); scene.Reset(); texture.Reset();
        cached_dpi=0;
        frame_valid=false;
        context->Flush();
        check(swap->ResizeBuffers(0,width,height,DXGI_FORMAT_UNKNOWN,0),L"Resize composition swap chain");
        check(swap->GetBuffer(0,IID_PPV_ARGS(back.GetAddressOf())),L"Get back buffer");
        display_bitmap=bitmap(back.Get());
        D3D11_TEXTURE2D_DESC desc{};
        desc.Width=width; desc.Height=height; desc.ArraySize=desc.MipLevels=1;
        desc.Format=DXGI_FORMAT_B8G8R8A8_UNORM; desc.SampleDesc.Count=1;
        desc.BindFlags=D3D11_BIND_RENDER_TARGET;
        check(device->CreateTexture2D(&desc,nullptr,static_glass.GetAddressOf()),L"Create cached glass surface");
        check(device->CreateRenderTargetView(static_glass.Get(),nullptr,static_target.GetAddressOf()),L"Create cached glass target");
        w=width; h=height;
    }
    void label(std::wstring_view str,Box rect,IDWriteTextFormat* format,D2D1_COLOR_F color=normal) {
        if (str.empty() || rect.r<=rect.x || rect.b<=rect.y) return;
        brush->SetColor(color);
        draw->DrawText(str.data(),static_cast<UINT32>(str.size()),format,d2d(rect),brush.Get(),D2D1_DRAW_TEXT_OPTIONS_CLIP);
    }
    void rounded(Box b,float radius,D2D1_COLOR_F color) {
        brush->SetColor(color);
        draw->FillRoundedRectangle(D2D1::RoundedRect(d2d(b),radius,radius),brush.Get());
    }
    void background(float width,float height) {
        draw->Clear(clear);
        // Procedural, original cover-like color fields; not borrowed artwork.
        for (int i=22;i>0;--i) {
            const float f=static_cast<float>(i)/22;
            brush->SetColor(D2D1_COLOR_F{.46f,.15f,.30f,.019f});
            draw->FillEllipse(D2D1::Ellipse(D2D1::Point2F(width*.65f,height*.08f),width*.70f*f,height*.66f*f),brush.Get());
            brush->SetColor(D2D1_COLOR_F{.14f,.29f,.61f,.013f});
            draw->FillEllipse(D2D1::Ellipse(D2D1::Point2F(width*.18f,height*.85f),width*.46f*f,height*.49f*f),brush.Get());
        }
    }
    void song_list(const Layout& l,const View& ui) {
        label(ui.show_queue ? L"播放队列" : L"本地歌曲",{l.list.x,70,l.list.r,112},heading.Get());
        if (l.list.r<=l.list.x || l.list.b<=l.list.y) return;
        draw->PushAxisAlignedClip(d2d(l.list),D2D1_ANTIALIAS_MODE_ALIASED);
        auto count=ui.show_queue?ui.queue_titles.size():ui.paths.size();
        for (int i=ui.first;i>=0 && i<static_cast<int>(count);++i) {
            float y=l.list.y+static_cast<float>(i-ui.first)*Layout::row;
            if (y>=l.list.b) break;
            if (i==ui.active) rounded({l.list.x,y+1,l.list.r,y+49},9,{.25f,.22f,.31f,.8f});
            float tint=static_cast<float>(i%5)*.064f;
            rounded({l.list.x+6,y+6,l.list.x+44,y+44},7,{.25f+tint,.29f,.42f,1.f});
            auto name=ui.show_queue?ui.queue_titles[i]:ui.paths[i].stem().wstring();
            label(name,{l.list.x+56,y,l.list.r-4,y+50},body.Get());
        }
        if (!count) label(ui.show_queue?L"播放队列为空":L"打开本地文件，或拖入音乐后点击歌曲播放。",
                                   {l.list.x,136,l.list.r,187},body.Get(),muted);
        draw->PopAxisAlignedClip();
    }
    static std::wstring clock(std::uint64_t samples,unsigned rate) {
        auto s=rate?samples/rate:0;
        wchar_t output[24]{};
        std::swprintf(output,24,L"%llu:%02llu",static_cast<unsigned long long>(s/60),static_cast<unsigned long long>(s%60));
        return output;
    }
    void transport(Box b,int direction,bool pause=false) {
        const float x=(b.x+b.r)*.5f,y=(b.y+b.b)*.5f;
        if (pause) {
            rounded({x-6,y-7,x-2,y+7},1,normal);
            rounded({x+2,y-7,x+6,y+7},1,normal);
            return;
        }
        const float sign=direction<0 ? -1.f : 1.f;
        const float shift=direction ? 2.f*sign : 1.f;
        brush->SetColor(normal);
        draw->SetTransform(D2D1::Matrix3x2F::Scale(sign,1.f) *
                           D2D1::Matrix3x2F::Translation(x-shift,y));
        draw->FillGeometry(transport_triangle.Get(),brush.Get());
        draw->SetTransform(D2D1::Matrix3x2F::Identity());
        if (direction) {
            const float edge=x+6.f*sign;
            rounded({edge-1.25f,y-7,edge+1.25f,y+7},.7f,normal);
        }
    }
    void build_island_icons() {
        auto props=D2D1::StrokeStyleProperties(D2D1_CAP_STYLE_ROUND,D2D1_CAP_STYLE_ROUND,
              D2D1_CAP_STYLE_ROUND,D2D1_LINE_JOIN_ROUND);
        check(static_cast<ID2D1Factory*>(factory2d.Get())->CreateStrokeStyle(
            &props,nullptr,0,island_stroke.GetAddressOf()),L"Create island icon stroke");
        for (auto id:ui::kAllIconIds) for (auto variant:ui::kAllIconVariants) {
            const auto meta=ui::icon_meta(id,variant);
            if (meta.fallback_applied || meta.resolved_variant!=variant) continue;
            auto& entry=island_icons[static_cast<unsigned>(id)][static_cast<unsigned>(variant)];
            entry.fill=meta.paint_mode==ui::PaintMode::fill;
            entry.stroke=meta.stroke_width_dip;
            check(factory2d->CreatePathGeometry(entry.geometry.GetAddressOf()),L"Create island icon path");
            ComPtr<ID2D1GeometrySink> sink;
            check(entry.geometry->Open(sink.GetAddressOf()),L"Open island icon path");
            bool open=false;
            const auto point=[](ui::Point2f p) { return D2D1::Point2F(p.x,p.y); };
            for (const auto& step:ui::icon_path(id,variant)) {
                switch (step.verb) {
                    case ui::PathVerb::move:
                        if (open) sink->EndFigure(D2D1_FIGURE_END_OPEN);
                        sink->BeginFigure(point(step.p1),entry.fill?D2D1_FIGURE_BEGIN_FILLED:D2D1_FIGURE_BEGIN_HOLLOW);
                        open=true;
                        break;
                    case ui::PathVerb::line:
                        sink->AddLine(point(step.p1));
                        break;
                    case ui::PathVerb::quadratic: {
                        const D2D1_QUADRATIC_BEZIER_SEGMENT b{point(step.p1),point(step.p2)};
                        sink->AddQuadraticBezier(&b);
                        break;
                    }
                    case ui::PathVerb::cubic: {
                        const D2D1_BEZIER_SEGMENT b{point(step.p1),point(step.p2),point(step.p3)};
                        sink->AddBezier(&b);
                        break;
                    }
                    case ui::PathVerb::close:
                        sink->EndFigure(D2D1_FIGURE_END_CLOSED);
                        open=false;
                        break;
                }
            }
            if (open) sink->EndFigure(D2D1_FIGURE_END_OPEN);
            check(sink->Close(),L"Close island icon path");
        }
    }
    void island_icon(Box b,ui::IconId id,ui::IconVariant canonical,D2D1_COLOR_F color=normal) {
        const auto& icon=island_icons[static_cast<unsigned>(id)][static_cast<unsigned>(canonical)];
        if (!icon.geometry) return;
        const float d=ui::kIconGridSize;
        D2D1_MATRIX_3X2_F before{};
        draw->GetTransform(&before);
        draw->SetTransform(D2D1::Matrix3x2F::Translation((b.x+b.r-d)*.5f,(b.y+b.b-d)*.5f));
        brush->SetColor(color);
        if (icon.fill) draw->FillGeometry(icon.geometry.Get(),brush.Get());
        else draw->DrawGeometry(icon.geometry.Get(),brush.Get(),icon.stroke,island_stroke.Get());
        draw->SetTransform(&before);
    }
    void update_artwork(const std::shared_ptr<const TrackArt>& next) {
        if (artwork_data==next) return;
        artwork.Reset();
        artwork_data=next;
        if (!next||next->bgra.empty()) return;
        const auto pixel=D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM,D2D1_ALPHA_MODE_PREMULTIPLIED);
        const auto props=D2D1::BitmapProperties1(D2D1_BITMAP_OPTIONS_NONE,pixel,96.f,96.f);
        if (FAILED(draw->CreateBitmap(D2D1::SizeU(next->width,next->height),next->bgra.data(),
                       next->width*4,&props,artwork.GetAddressOf()))) artwork.Reset();
    }
    void progress_strip(const Layout& l,const View& ui,float width) {
        rounded(l.progress,4,ink(island_theme.progress_track));
        auto fraction=ui.audio.duration_frames ?
            std::clamp(double(ui.audio.position())/double(ui.audio.duration_frames),0.,1.) : 0.;
        if (ui.seek_preview>=0) fraction=ui.seek_preview;
        const auto position=ui.seek_preview>=0 ?
            static_cast<std::uint64_t>(fraction*static_cast<double>(ui.audio.duration_frames)) : ui.audio.position();
        if (fraction>0) rounded({l.progress.x,l.progress.y,l.progress.x+
            static_cast<float>(fraction)*(l.progress.r-l.progress.x),l.progress.b},4,ink(island_theme.progress_fill));
        label(clock(position,ui.audio.sample_rate),{29,l.progress.y,80,l.progress.b},small.Get(),ink(island_theme.secondary_text));
        label(clock(ui.audio.duration_frames,ui.audio.sample_rate),{width-80,l.progress.y,width-24,l.progress.b},small.Get(),ink(island_theme.secondary_text));
    }
    void foreground(const Layout& l,const View& ui,float width,float height) {
        label(L"ListenFree",{32,26,187,69},heading.Get());
        constexpr std::array nav{L"发现",L"歌单",L"电台",L"歌曲",L"专辑",L"艺术家",L"我的收藏"};
        for (std::size_t i=0;i<nav.size();++i) {
            float y=82+static_cast<float>(i)*36;
            if (i==3) rounded({25,y,207,y+34},8,{.56f,.25f,.41f,.36f});
            label(nav[i],{38,y,193,y+34},body.Get(),i==3 ? normal : muted);
        }
        rounded(l.open,9,{.76f,.31f,.43f,.56f});
        label(L"打开音乐",l.open,center.Get());
        rounded(l.search,9,{.55f,.58f,.74f,.15f});
        label(ui.query.empty()?L"搜索本地歌曲":ui.query,{l.search.x+10,l.search.y,l.search.r-10,l.search.b},body.Get(),muted);
        if (!ui.island_small) {
            rounded(l.cover,8,{.47f,.29f,.54f,1});
            update_artwork(ui.art);
            if (artwork) {
                const auto source=artwork->GetSize();
                const float size=std::min(source.width,source.height);
                const float x=(source.width-size)*.5f,y=(source.height-size)*.5f;
                const auto crop=D2D1::RectF(x,y,x+size,y+size);
                const auto dest=d2d(l.cover);
                draw->DrawBitmap(artwork.Get(),&dest,1.f,D2D1_INTERPOLATION_MODE_LINEAR,&crop,nullptr);
            } else label(L"♪",l.cover,center.Get());
            const auto title=ui.art&&!ui.art->title.empty()?std::wstring_view(ui.art->title):ui.detail;
            label(title.empty()?L"尚未播放":title,{l.title.x,l.title.y,l.title.r,l.title.y+27},island_title.Get(),ink(island_theme.primary_text));
            const wchar_t* state=L"本地播放";
            switch(ui.audio.state) {
                case Playback::opening: state=L"正在打开文件"; break;
                case Playback::paused: state=L"暂停"; break;
                case Playback::ended: state=L"播放结束"; break;
                case Playback::error: state=L"播放失败"; break;
                default: break;
            }
            const bool special=ui.audio.state==Playback::opening||ui.audio.state==Playback::error;
            std::wstring credits;
            if (!special&&ui.art) {
                credits=ui.art->artist;
                if (!ui.art->album.empty()) {
                    if (!credits.empty()) credits+=L" · ";
                    credits+=ui.art->album;
                }
            }
            label(credits.empty()?state:credits,{l.title.x,l.title.y+24,l.title.r,l.title.b},island_credits.Get(),ink(island_theme.secondary_text));
            using Id=lf::ui::IconId;
            using Variant=lf::ui::IconVariant;
            island_icon(l.fav,Id::favorite,ui.active_favorite?Variant::active:Variant::default_state,
                        ui.active_favorite?accent:normal);
            island_icon(l.mode,Id::mode,ui.shuffle?Variant::shuffle:Variant::list_loop,ui.shuffle?accent:normal);
            island_icon(l.queue,Id::queue,ui.show_queue?Variant::active:Variant::default_state,
                        ui.show_queue?accent:normal);
            const float v=ui.audio.volume;
            island_icon(l.volume,Id::volume,v<=0.f?Variant::muted:
                        v<.34f?Variant::volume_low:v<.67f?Variant::volume_medium:Variant::volume_high);
            island_icon(l.collapse,Id::collapse,Variant::default_state);
            if (ui.volume_open) {
                Box track{l.volume.x+10,l.volume.y-110,l.volume.r-10,l.volume.y-9};
                rounded({track.x-9,track.y-9,track.r+9,track.b+9},13,{.10f,.13f,.23f,.96f});
                rounded(track,6,{.53f,.6f,.75f,.36f});
                if (ui.audio.volume>0)
                    rounded({track.x,track.b-(track.b-track.y)*ui.audio.volume,track.r,track.b},6,accent);
            }
        } else island_icon({width-85,height-58,width-40,height-19},lf::ui::IconId::collapse,lf::ui::IconVariant::collapsed);
        transport(l.back,-1); transport(l.next,1);
        rounded(l.play,14,{.95f,.66f,.75f,.17f});
        transport(l.play,0,ui.audio.state==Playback::playing);
    }
    void rebuild_glass(const Layout& l,float dpi,float dw,float dh) {
        D3D11_TEXTURE2D_DESC desc{};
        desc.Width=w; desc.Height=h; desc.ArraySize=desc.MipLevels=1;
        desc.Format=DXGI_FORMAT_B8G8R8A8_UNORM; desc.SampleDesc.Count=1;
        desc.BindFlags=D3D11_BIND_SHADER_RESOURCE|D3D11_BIND_RENDER_TARGET;
        check(device->CreateTexture2D(&desc,nullptr,texture.GetAddressOf()),L"Create glass build texture");
        check(device->CreateShaderResourceView(texture.Get(),nullptr,scene.GetAddressOf()),L"Create glass build view");
        scene_bitmap=bitmap(texture.Get());
        draw->SetTarget(scene_bitmap.Get());
        draw->BeginDraw();
        background(dw,dh);
        check(draw->EndDraw(),L"Draw scene");
        draw->SetTarget(nullptr);
        auto scale=[&](Box b) { return Box{b.x*dpi,b.y*dpi,b.r*dpi,b.b*dpi}; };
        struct Constants { float w,h,dpi,text_limit; Box side,island,title,time; };
        static_assert(sizeof(Constants)==80);
        Constants c{static_cast<float>(w),static_cast<float>(h),dpi,island_text_limit,
                    scale(l.side),scale(l.island),scale(l.title),
                    scale({29,l.progress.y,dw-24,l.progress.b})};
        context->UpdateSubresource(layout.Get(),0,nullptr,&c,0,0);
        D3D11_VIEWPORT vp{0,0,c.w,c.h,0,1};
        context->RSSetViewports(1,&vp);
        context->OMSetRenderTargets(1,static_target.GetAddressOf(),nullptr);
        context->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        context->VSSetShader(vs.Get(),nullptr,0);
        context->PSSetShader(ps.Get(),nullptr,0);
        context->PSSetConstantBuffers(0,1,layout.GetAddressOf());
        context->PSSetSamplers(0,1,sampler.GetAddressOf());
        context->PSSetShaderResources(0,1,scene.GetAddressOf());
        context->Draw(3,0);
        ID3D11ShaderResourceView* unbound=nullptr;
        context->PSSetShaderResources(0,1,&unbound);
        context->OMSetRenderTargets(0,nullptr,nullptr);
        scene_bitmap.Reset(); scene.Reset(); texture.Reset();
        cached_dpi=dpi;
    }
    bool paint_progress(const Layout& l,const View& ui,float dw,float dpi) {
        const auto rows=progress_damage(h,dpi,l.progress.y,l.progress.b);
        if (!rows) return false;
        const D3D11_BOX bounds{0,rows.top,0,w,rows.bottom,1};
        context->CopySubresourceRegion(back.Get(),0,0,rows.top,0,static_glass.Get(),0,&bounds);
        draw->SetTarget(display_bitmap.Get());
        draw->BeginDraw();
        draw->PushAxisAlignedClip(D2D1::RectF(0,static_cast<float>(rows.top)/dpi,dw,
                         static_cast<float>(rows.bottom)/dpi),D2D1_ANTIALIAS_MODE_ALIASED);
        progress_strip(l,ui,dw);
        draw->PopAxisAlignedClip();
        check(draw->EndDraw(),L"Draw playback progress");
        draw->SetTarget(nullptr);
        RECT r{0,static_cast<LONG>(rows.top),static_cast<LONG>(w),static_cast<LONG>(rows.bottom)};
        DXGI_PRESENT_PARAMETERS parameters{1,&r,nullptr,nullptr};
        auto hr=swap->Present1(1,0,&parameters);
        if (hr==DXGI_ERROR_INVALID_CALL || hr==DXGI_ERROR_UNSUPPORTED || hr==E_INVALIDARG) {
            strip_enabled=false;
            frame_valid=false;
            return false;
        }
        check(hr,L"Present playback progress");
        frame_valid=hr==S_OK;
        return true;
    }
    void paint(unsigned width,unsigned height,float dpi,const View& ui,bool progress_only) {
        if (!width || !height) return;
        if (w!=width || h!=height) resize(width,height);
        const auto dw=static_cast<float>(width)/dpi,dh=static_cast<float>(height)/dpi;
        const Layout l(dw,dh);
        draw->SetDpi(96*dpi,96*dpi);
        if (cached_dpi!=dpi) {
            frame_valid=false;
            rebuild_glass(l,dpi,dw,dh);
        }
        if (progress_only&&strip_enabled&&frame_valid&&!ui.island_small&&paint_progress(l,ui,dw,dpi))
            return;
        // No refraction of UI glyphs. The stable backdrop is shaded only
        // on resize/DPI changes; list and controls remain pixel sharp.
        context->CopyResource(back.Get(),static_glass.Get());
        draw->SetTarget(display_bitmap.Get());
        draw->BeginDraw();
        song_list(l,ui);
        foreground(l,ui,dw,dh);
        if (!ui.island_small) progress_strip(l,ui,dw);
        check(draw->EndDraw(),L"Draw player controls");
        draw->SetTarget(nullptr);
        const auto hr=swap->Present(1,0);
        check(hr,L"Present player");
        frame_valid=hr==S_OK;
    }
};

Renderer::Renderer(HWND hwnd):gpu_(std::make_unique<Gpu>(hwnd)) {}
Renderer::~Renderer()=default;
void Renderer::paint(unsigned w,unsigned h,float dpi,const View& view,bool progress_only) {
    gpu_->paint(w,h,dpi,view,progress_only);
}
}
