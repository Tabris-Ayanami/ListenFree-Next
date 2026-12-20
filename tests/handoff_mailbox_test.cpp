#include "handoff_mailbox.hpp"
#include <atomic>
#include <latch>
#include <thread>

int main() {
    int b=2,c=3;
    lf::HandoffMailbox<int> mailbox;
    mailbox.offer(&b);
    mailbox.withdraw();
    if (mailbox.try_claim().candidate()) return 1;
    if (mailbox.take(&b)) return 1;

    mailbox.offer(&b);
    std::atomic<bool> failed{};
    std::latch owns(1),proceed(1);
    std::jthread worker([&] {
        auto claim=mailbox.try_claim();
        if (claim.candidate()!=&b) { failed=true; owns.count_down(); return; }
        owns.count_down();
        proceed.wait();
        claim.commit();
    });
    owns.wait();
    // A contested render-side probe immediately declines; no deadlock.
    const bool busy=mailbox.try_claim().candidate()==nullptr;
    proceed.count_down();
    worker.join();
    if (!busy || failed) return 2;

    mailbox.withdraw(); // Cannot undo a committed splice.
    if (mailbox.take(&c) || !mailbox.take(&b) || mailbox.take(&b)) return 3;
    mailbox.offer(&c);
    { auto claim=mailbox.try_claim(); if (claim.candidate()!=&c) return 4; claim.commit(); }
    if (!mailbox.take(&c)) return 5;
    return 0;
}
