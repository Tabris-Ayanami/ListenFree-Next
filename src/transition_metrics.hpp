#pragma once
#include <cstdint>
#include <optional>

namespace lf {
enum class PcmKind { unknown, pcm, extensible_pcm };
struct PcmFormat {
    PcmKind kind{};
    unsigned rate{},channels{},container_bits{},valid_bits{},frame_bytes{};
    std::uint32_t speaker_mask{};
    [[nodiscard]] bool valid() const noexcept {
        return kind!=PcmKind::unknown && rate && rate<=768000 && channels && channels<=16 &&
            (container_bits==8 || container_bits==16 || container_bits==24 || container_bits==32) &&
            valid_bits && valid_bits<=container_bits && frame_bytes==channels*(container_bits/8) &&
            (kind!=PcmKind::pcm || (container_bits==valid_bits && !speaker_mask));
    }
    friend bool operator==(const PcmFormat&,const PcmFormat&)=default;
};
inline bool same_pcm_layout(const PcmFormat& a,const PcmFormat& b) noexcept {
    return a.valid() && b.valid() && a==b;
}
inline std::optional<double> elapsed_ms(std::uint64_t a,std::uint64_t b,std::uint64_t frequency) {
    if (!a || !b || !frequency || b<a) return std::nullopt;
    return (static_cast<double>(b-a)/static_cast<double>(frequency))*1000;
}
}
