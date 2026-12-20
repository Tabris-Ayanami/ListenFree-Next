#include "prefetch_policy.hpp"
int main() {
    lf::PrefetchPolicy plan;
    const lf::PrefetchKey first{2,8,2}, replacement{3,9,2}, other_slot{3,9,3};
    if (plan.schedule(first,48000,960000,479999) ||
        plan.schedule(first,48000,0,0) ||
        plan.schedule(first,0,960000,480000) ||
        !plan.schedule(first,48000,960000,480000) ||
        plan.schedule(first,48000,960000,480001)) return 1;
    if (plan.take(replacement) || plan.take(first)) return 2;
    if (!plan.schedule(replacement,48000,960000,480000) || plan.take(other_slot)) return 3;
    if (!plan.schedule(first,48000,960000,480000)) return 4;
    plan.invalidate();
    if (plan.take(first) || !plan.schedule(first,48000,960000,480000) ||
        !plan.take(first) || plan.take(first)) return 5;
}
