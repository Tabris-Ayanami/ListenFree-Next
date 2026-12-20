#pragma once
#include <mutex>

namespace lf {
// The controller owns all tracks. A renderer only borrows the offer
// while holding a claim, and never waits for the controller.
template<class Track>
class HandoffMailbox {
    std::mutex gate_;
    Track* offer_{};
    Track* accepted_{};
public:
    class Claim {
        HandoffMailbox& box_;
        std::unique_lock<std::mutex> lock_;
        friend HandoffMailbox;
        explicit Claim(HandoffMailbox& box):box_(box),lock_(box.gate_,std::try_to_lock) {}
    public:
        Track* candidate() const noexcept { return lock_?box_.offer_:nullptr; }
        void commit() noexcept {
            if (!lock_) return;
            box_.accepted_=box_.offer_;
            box_.offer_=nullptr;
        }
    };
    [[nodiscard]] Claim try_claim() { return Claim(*this); }
    // Only the controller calls these. No decoder joins under the gate.
    void offer(Track* next) {
        std::lock_guard lock(gate_);
        if (!accepted_) offer_=next;
    }
    void withdraw() {
        std::lock_guard lock(gate_);
        offer_=nullptr;
    }
    [[nodiscard]] bool take(Track* expected) {
        std::lock_guard lock(gate_);
        if (!expected || accepted_!=expected) return false;
        accepted_=nullptr;
        return true;
    }
};
}
