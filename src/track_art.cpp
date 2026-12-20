#include "track_art.hpp"
#include "flac_tags.hpp"
#include <fstream>
#include <wincodec.h>

namespace lf {
namespace {
void cover_pixels(TrackArt& out,std::vector<std::uint8_t>& bytes) {
    if (bytes.empty()) return;
    ComPtr<IWICImagingFactory> wic;
    if (FAILED(CoCreateInstance(CLSID_WICImagingFactory,nullptr,CLSCTX_INPROC_SERVER,
                                IID_PPV_ARGS(wic.GetAddressOf())))) return;
    ComPtr<IWICStream> stream;
    ComPtr<IWICBitmapDecoder> decoder;
    ComPtr<IWICBitmapFrameDecode> frame;
    if (FAILED(wic->CreateStream(stream.GetAddressOf()))||
        FAILED(stream->InitializeFromMemory(bytes.data(),static_cast<DWORD>(bytes.size())))||
        FAILED(wic->CreateDecoderFromStream(stream.Get(),nullptr,WICDecodeMetadataCacheOnDemand,decoder.GetAddressOf()))||
        FAILED(decoder->GetFrame(0,frame.GetAddressOf()))) return;
    UINT w=0,h=0;
    if (FAILED(frame->GetSize(&w,&h))||!w||!h||w>4096||h>4096) return;
    ComPtr<IWICBitmapScaler> scaler;
    const auto longest=std::max(w,h);
    if (longest>128) {
        w=std::max(1u,w*128u/longest); h=std::max(1u,h*128u/longest);
        if (FAILED(wic->CreateBitmapScaler(scaler.GetAddressOf()))||
            FAILED(scaler->Initialize(frame.Get(),w,h,WICBitmapInterpolationModeFant))) return;
    }
    ComPtr<IWICFormatConverter> cvt;
    IWICBitmapSource* source=scaler?static_cast<IWICBitmapSource*>(scaler.Get()):frame.Get();
    if (FAILED(wic->CreateFormatConverter(cvt.GetAddressOf()))||
        FAILED(cvt->Initialize(source,GUID_WICPixelFormat32bppPBGRA,WICBitmapDitherTypeNone,
                               nullptr,0.0,WICBitmapPaletteTypeCustom))) return;
    const auto size=w*h*4;
    std::vector<std::uint8_t> pixels(size);
    if (FAILED(cvt->CopyPixels(nullptr,w*4,size,pixels.data()))) return;
    out.width=w; out.height=h;
    out.bgra=std::move(pixels);
}
}
void TrackArtReader::request(HWND window,const std::filesystem::path& file) {
    std::lock_guard guard(lock_);
    result_.reset();
    pending_={window,file,++generation_};
    if (!file.empty()&&!worker_.joinable())
        worker_=std::jthread([this](std::stop_token stop){run(stop);});
    changed_.notify_one();
}
std::shared_ptr<const TrackArt> TrackArtReader::current() {
    std::lock_guard guard(lock_);
    return result_;
}
void TrackArtReader::run(std::stop_token stop) {
    const auto com=CoInitializeEx(nullptr,COINIT_MULTITHREADED);
    std::uint64_t seen{};
    while (!stop.stop_requested()) {
        Request request;
        {
            std::unique_lock guard(lock_);
            if (!changed_.wait(guard,stop,[&]{return pending_.generation!=seen;})) break;
            request=pending_;
            seen=request.generation;
        }
        if (request.file.empty()) continue;
        try {
            std::ifstream in(request.file,std::ios::binary);
            auto tag=flac::read_local(in);
            auto value=std::make_shared<TrackArt>();
            value->title.assign(tag.title.begin(),tag.title.end());
            value->artist.assign(tag.artist.begin(),tag.artist.end());
            value->album.assign(tag.album.begin(),tag.album.end());
            if (SUCCEEDED(com)) cover_pixels(*value,tag.cover);
            if (!value->title.empty()||!value->artist.empty()||!value->album.empty()||!value->bgra.empty()) {
                std::lock_guard guard(lock_);
                if (generation_!=request.generation||stop.stop_requested()) continue;
                result_=std::move(value);
                PostMessageW(request.window,ready,0,0);
            }
        } catch (...) { /* metadata is optional; leave file name and placeholder */ }
    }
    if (SUCCEEDED(com)) CoUninitialize();
}
}
