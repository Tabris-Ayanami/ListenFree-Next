#pragma once
#include "audio.hpp"
#include "track_art.hpp"
#include <filesystem>
#include <memory>
#include <span>

namespace lf {
struct Box {
    float x,y,r,b;
    bool has(float px,float py) const noexcept { return px>=x && px<r && py>=y && py<b; }
};
struct Layout {
    Box side{}, island{}, open{}, search{}, list{}, volume{};
    Box cover{}, title{}, back{}, play{}, next{}, fav{}, mode{}, queue{}, collapse{}, progress{};
    static constexpr float row=52;
    Layout(float w,float h) noexcept;
};
struct View {
    std::span<const std::filesystem::path> paths;
    int first{}, active{-1};
    bool volume_open{}, show_queue{}, island_small{}, shuffle{}, active_favorite{};
    std::wstring_view detail, query;
    PlaybackStatus audio;
    double seek_preview{-1};
    std::span<const std::wstring> queue_titles;
    std::shared_ptr<const TrackArt> art;
};
class Renderer {
    struct Gpu;
    std::unique_ptr<Gpu> gpu_;
public:
    explicit Renderer(HWND);
    ~Renderer();
    void paint(unsigned width,unsigned height,float dpi,const View&,bool progress_only=false);
};
}
