#pragma once
#include <algorithm>
#include <cstddef>
#include <cstdint>

namespace lf {
constexpr std::uint64_t timebase=10'000'000;
constexpr std::uint64_t time_frames(std::uint64_t ticks,unsigned rate) noexcept {
    return (ticks/timebase)*rate+(ticks%timebase)*rate/timebase;
}
// Return the count of complete frames strictly before the target. The
// subtraction uses unsigned arithmetic to handle negative preroll timestamps.
constexpr std::size_t trim_to_time(std::int64_t timestamp,std::int64_t target,
                                  unsigned rate,std::size_t frames) noexcept {
    if (!rate || timestamp>=target || !frames) return 0;
    auto delta=static_cast<std::uint64_t>(target)-static_cast<std::uint64_t>(timestamp);
    auto seconds=delta/timebase;
    if (seconds>frames/rate) return frames;
    auto whole=seconds*rate;
    auto tail=((delta%timebase)*rate+timebase-1)/timebase;
    return whole>=frames || tail>=frames-whole ? frames : static_cast<std::size_t>(whole+tail);
}
}
