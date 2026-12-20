#pragma once
#include "win.hpp"
#include <condition_variable>
#include <filesystem>
#include <memory>
#include <mutex>
#include <thread>
#include <vector>
namespace lf {
struct TrackArt {
    std::wstring title, artist, album;
    unsigned width{},height{};
    std::vector<std::uint8_t> bgra;
};
class TrackArtReader {
    struct Request { HWND window{}; std::filesystem::path file; std::uint64_t generation{}; };
    std::mutex lock_;
    std::condition_variable_any changed_;
    Request pending_;
    std::uint64_t generation_{};
    std::shared_ptr<const TrackArt> result_;
    std::jthread worker_; // joins before destroying the state it uses
    void run(std::stop_token stop);
public:
    static constexpr UINT ready=WM_APP+48;
    void request(HWND window,const std::filesystem::path& file);
    std::shared_ptr<const TrackArt> current();
};
}
