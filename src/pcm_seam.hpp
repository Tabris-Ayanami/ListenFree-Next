#pragma once
#include "pcm_ring.hpp"

namespace lf {
struct SeamPacket { std::size_t first{}, next{}; };

// Call only with a frozen EOF tail, a ready matching next ring, and one
// consumer for both. Never reserve more than the currently available PCM.
inline SeamPacket plan_seam(std::size_t room,std::size_t tail,std::size_t head) noexcept {
    const auto first=std::min(room,tail);
    return {first,std::min(room-first,head)};
}
inline SeamPacket copy_seam(std::span<std::byte> out,std::size_t frame,PcmRing& first,
                            PcmRing& next,SeamPacket plan) noexcept {
    const auto a=first.pop(out.first(plan.first*frame));
    if (a!=plan.first) return {a,0};
    return {a,next.pop(out.subspan(a*frame,plan.next*frame))};
}
}
