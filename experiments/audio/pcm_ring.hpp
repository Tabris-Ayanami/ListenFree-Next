#pragma once

#include <algorithm>
#include <array>
#include <atomic>
#include <cstdint>
#include <span>

namespace lf {

// One producer and one consumer. Capacity and indices are in complete PCM frames.
// The device-side consumer fills exactly the requested span. No allocation or lock
// occurs in either operation. No reset, destruction or reconfiguration while in use.
template <std::size_t Channels, std::size_t Capacity>
class PcmRing {
    static_assert(Channels > 0 && Capacity > 0 && (Capacity & (Capacity - 1)) == 0);
    static_assert(Capacity <= UINT64_MAX / 2);
    static_assert(std::atomic<std::uint64_t>::is_always_lock_free);

public:
    using Frame = std::array<std::int16_t, Channels>;

    [[nodiscard]] std::size_t push(std::span<const Frame> input) noexcept {
        auto w = write_.load(std::memory_order_relaxed);
        auto r = read_.load(std::memory_order_acquire);
        auto count = std::min(input.size(), Capacity - static_cast<std::size_t>(w - r));
        for (std::size_t i = 0; i < count; ++i)
            frames_[index(w + i)] = input[i];
        write_.store(w + count, std::memory_order_release);
        return count;
    }

    // Returns missing frames (inserted all-channel silence). Not an audio device count.
    [[nodiscard]] std::size_t render(std::span<Frame> output) noexcept {
        auto r = read_.load(std::memory_order_relaxed);
        auto w = write_.load(std::memory_order_acquire);
        auto count = std::min(output.size(), static_cast<std::size_t>(w - r));
        for (std::size_t i = 0; i < count; ++i)
            output[i] = frames_[index(r + i)];
        read_.store(r + count, std::memory_order_release);
        std::fill(output.begin() + count, output.end(), Frame{});
        return output.size() - count;
    }

private:
    static constexpr std::size_t index(std::uint64_t seq) noexcept {
        return static_cast<std::size_t>(seq & (Capacity - 1));
    }

    alignas(64) std::atomic<std::uint64_t> write_{0};
    alignas(64) std::atomic<std::uint64_t> read_{0};
    alignas(64) std::array<Frame, Capacity> frames_{};
};

}  // namespace lf
