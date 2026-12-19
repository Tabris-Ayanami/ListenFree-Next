#pragma once
#include "win.hpp"
#include <cstdint>
#include <filesystem>
#include <memory>

namespace lf {
enum class Playback { idle, opening, playing, paused, ended, error };
struct PlaybackStatus {
    Playback state{};
    HRESULT error{S_OK};
    const wchar_t* operation{};
    unsigned sample_rate{};
    std::uint64_t submitted{}, duration_frames{}, missing_frames{};
    std::uint64_t decoded{}, rendered_estimate{};
    unsigned channels{}, bits{};
    float volume{1};
};
// This target has no renderer/window dependency. A subsequent host process can
// own Audio and expose its controls/status without moving any PCM through IPC.
class Audio {
    struct Session;
    std::unique_ptr<Session> session_;
    float volume_{1};
public:
    Audio();
    ~Audio();
    void open(std::filesystem::path local);
    void stop() noexcept;
    void toggle_pause() noexcept;
    void set_volume(float value) noexcept;
    [[nodiscard]] PlaybackStatus status() const noexcept;
};
}
