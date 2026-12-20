#pragma once
#include <cstdint>
#include <optional>

namespace lf {
struct PrefetchKey {
    std::uint64_t queue_version, active_identity;
    unsigned next_slot;
    friend bool operator==(const PrefetchKey&,const PrefetchKey&)=default;
};
inline bool near_boundary(unsigned rate,std::uint64_t duration,std::uint64_t position) {
    return rate && duration && position<=duration && duration-position<=std::uint64_t(rate)*10;
}
class PrefetchPolicy {
    std::optional<PrefetchKey> attempt_;
public:
    bool schedule(PrefetchKey key,unsigned rate,std::uint64_t duration,std::uint64_t position) {
        if (!key.active_identity || !key.next_slot || !near_boundary(rate,duration,position) ||
            attempt_==key) return false;
        attempt_=key;
        return true;
    }
    bool take(PrefetchKey key) {
        bool matches=attempt_==key;
        attempt_.reset();
        return matches;
    }
    void invalidate() { attempt_.reset(); }
};
}
