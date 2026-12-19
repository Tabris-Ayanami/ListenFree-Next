#pragma once
#include "audio.hpp"
namespace lf {
class CoreClient {
    struct Connection;
    std::unique_ptr<Connection> conn_;
public:
    CoreClient();
    ~CoreClient();
    void open(const std::filesystem::path& path);
    bool seek(double fraction);
    void toggle_pause();
    void set_volume(float gain);
    [[nodiscard]] PlaybackStatus status() const;
    [[nodiscard]] std::uint64_t acknowledged_revision() const;
};
}
