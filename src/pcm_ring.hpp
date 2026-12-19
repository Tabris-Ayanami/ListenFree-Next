#pragma once
#include <algorithm>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <span>
#include <stdexcept>
#include <vector>

namespace lf {
// Production adaptation of the validated phase-1 SPSC algorithm. Each cursor
// counts whole PCM frames. Format and capacity do not change during playback.
class PcmRing {
    static_assert(std::atomic<std::uint64_t>::is_always_lock_free);
    std::size_t frame_, cap_;
    std::vector<std::byte> pcm_;
    alignas(64) std::atomic<std::uint64_t> write_{0};
    alignas(64) std::atomic<std::uint64_t> read_{0};

    static std::size_t storage(std::size_t frame, std::size_t cap) {
        if (!frame || frame > 64 || !cap || cap > (1u<<20) || (cap & (cap-1)))
            throw std::invalid_argument("PCM ring capacity or format");
        return frame*cap;
    }
public:
    PcmRing(std::size_t frame_bytes, std::size_t frames)
        : frame_(frame_bytes), cap_(frames), pcm_(storage(frame_bytes,frames)) {}
    // Consumer / startup (before a consumer exists) only.
    [[nodiscard]] std::size_t available() const noexcept {
        auto r=read_.load(std::memory_order_relaxed);
        return static_cast<std::size_t>(write_.load(std::memory_order_acquire)-r);
    }
    [[nodiscard]] std::size_t push(std::span<const std::byte> data) noexcept {
        auto w=write_.load(std::memory_order_relaxed);
        auto r=read_.load(std::memory_order_acquire);
        auto n=std::min(data.size()/frame_,cap_-static_cast<std::size_t>(w-r));
        if (!n) return 0;
        auto pos=static_cast<std::size_t>(w)&(cap_-1);
        auto first=std::min(n,cap_-pos);
        std::memcpy(pcm_.data()+pos*frame_,data.data(),first*frame_);
        if (n>first) std::memcpy(pcm_.data(),data.data()+first*frame_,(n-first)*frame_);
        write_.store(w+n,std::memory_order_release);
        return n;
    }
    [[nodiscard]] std::size_t pop(std::span<std::byte> out) noexcept {
        auto r=read_.load(std::memory_order_relaxed);
        auto w=write_.load(std::memory_order_acquire);
        auto n=std::min(out.size()/frame_,static_cast<std::size_t>(w-r));
        if (!n) return 0;
        auto pos=static_cast<std::size_t>(r)&(cap_-1);
        auto first=std::min(n,cap_-pos);
        std::memcpy(out.data(),pcm_.data()+pos*frame_,first*frame_);
        if (n>first) std::memcpy(out.data()+first*frame_,pcm_.data(),(n-first)*frame_);
        read_.store(r+n,std::memory_order_release);
        return n;
    }
};
}
