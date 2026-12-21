#pragma once
#include "audio.hpp"
#include <span>
#include <vector>
namespace lf {
class CoreClient {
    struct Connection;
    std::unique_ptr<Connection> conn_;
public:
    explicit CoreClient(std::wstring isolated_test={});
    ~CoreClient();
    void open_queue(std::span<const std::filesystem::path> files,unsigned index);
    void step(int direction);
    void restart();
    void shuffle(bool enabled);
    enum class Stop { none, pending, acknowledged, failed };
    [[nodiscard]] Stop stop_state() const;
    struct Track { std::uint64_t identity{}; unsigned slot{}; std::wstring title; std::shared_ptr<const std::filesystem::path> local_file; };
    [[nodiscard]] Track track() const;
    struct QueueView {
        std::uint64_t version{};
        unsigned slot{};
        std::shared_ptr<const std::vector<std::wstring>> titles;
    };
    [[nodiscard]] QueueView queue_view() const;
    void choose(std::uint64_t version,unsigned index);
    bool seek(double fraction);
    void toggle_pause();
    void set_volume(float gain);
    void stop();
    [[nodiscard]] PlaybackStatus status() const;
    [[nodiscard]] std::uint64_t acknowledged_revision() const;
};
}
