#pragma once
#include "win.hpp"
#include "transition_metrics.hpp"
#include <algorithm>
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
    std::uint64_t timeline_origin{};
    bool seekable{};
    PcmFormat pcm{};
    std::uint64_t first_submit_qpc{}, drain_qpc{}, endpoint_start_qpc{};
    bool reused_endpoint{};
    [[nodiscard]] std::uint64_t position() const noexcept {
        auto p=timeline_origin+rendered_estimate;
        return duration_frames ? std::min(p,duration_frames) : p;
    }
};
// This target has no renderer/window dependency. A subsequent host process can
// own Audio and expose its controls/status without moving any PCM through IPC.
class Audio {
    struct Session;
    struct Output;
    Event completion_=event(); // outlives both decoder sessions
    std::unique_ptr<Session> session_, staged_, chained_;
    std::unique_ptr<Output> output_; // joins before the borrowed session dies
    void bind(std::unique_ptr<Session> track);
    PlaybackStatus snapshot(const Session* track) const noexcept;
    float volume_{1};
    bool collect_timing_{};
public:
    explicit Audio(bool collect_timing=false);
    ~Audio();
    void open(std::filesystem::path local);
    // Opt-in two-file output diagnostic; the normal queue never calls this.
    void open_pair(const std::filesystem::path& first,const std::filesystem::path& next);
    [[nodiscard]] PlaybackStatus continuation_status() const noexcept;
    void stop() noexcept;
    void prepare(const std::filesystem::path& local,bool offer_for_reuse=false);
    void withdraw_handoff();
    bool take_handoff();
    bool recover_endpoint();
    void discard_prepared() noexcept;
    [[nodiscard]] bool prepared(const std::filesystem::path& local) const noexcept;
    bool activate_prepared(const std::filesystem::path& local);
    bool seek(double fraction);
    void toggle_pause() noexcept;
    void set_paused(bool pause) noexcept;
    [[nodiscard]] bool pause_requested() const noexcept;
    void set_volume(float value) noexcept;
    [[nodiscard]] PlaybackStatus status() const noexcept;
    // Borrowed auto-reset notification. Always re-read status; signals may coalesce.
    [[nodiscard]] HANDLE completion_event() const noexcept { return completion_.get(); }
};
}
