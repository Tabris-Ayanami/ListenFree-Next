#include "pcm_seam.hpp"
#include <array>

int main() {
    using namespace lf;
    constexpr std::size_t frame=4;
    constexpr std::size_t a_frames=5,b_frames=11;
    std::array<std::byte,(a_frames+b_frames)*frame> uncut{};
    for (std::size_t i=0;i<uncut.size();++i) uncut[i]=std::byte(i+1);
    const auto input=std::span<const std::byte>(uncut);
    PcmRing a(frame,16),b(frame,16);
    if (a.push(input.first(a_frames*frame))!=a_frames ||
        b.push(input.subspan(a_frames*frame))!=b_frames) return 1;

    std::array<std::byte,uncut.size()> output{};
    auto out=std::span<std::byte>(output);
    // First packet has only A. Second packet straddles EOF with 2 A + 4 B.
    if (a.pop(out.first(3*frame))!=3) return 2;
    auto plan=plan_seam(6,a.available(),b.available());
    if (plan.first!=2 || plan.next!=4) return 3;
    auto got=copy_seam(out.subspan(3*frame,6*frame),frame,a,b,plan);
    if (got.first!=2 || got.next!=4 || a.available()) return 4;
    if (b.pop(out.subspan(9*frame))!=7 || b.available() || output!=uncut) return 5;
    if (plan_seam(4,6,11).next || plan_seam(8,2,0).next ||
        plan_seam(7,0,5).next!=5 || plan_seam(0,0,5).next) return 6;
    return 0;
}
