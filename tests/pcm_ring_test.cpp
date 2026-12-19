#include "pcm_ring.hpp"
#include <array>
#include <atomic>
#include <chrono>
#include <cstdint>
#include <cstring>
#include <iostream>
#include <thread>

int main() {
    for (auto frame : {2u,6u,8u}) {
        lf::PcmRing ring(frame,8);
        std::array<std::byte,80> input{}, out{};
        for (unsigned i=0;i<input.size();++i) input[i]=static_cast<std::byte>(i);
        if (ring.push({input.data(),frame*8+1})!=8 ||
            ring.push({input.data(),frame})!=0 ||
            ring.pop({out.data(),frame*5+1})!=5 ||
            std::memcmp(input.data(),out.data(),frame*5) ||
            ring.push({input.data(),frame*5})!=5 ||
            ring.pop({out.data(),frame*8})!=8 ||
            std::memcmp(input.data()+frame*5,out.data(),frame*3) ||
            std::memcmp(input.data(),out.data()+frame*3,frame*5) ||
            ring.pop(out)!=0) return 1;
    }
    constexpr std::uint64_t count=250000;
    lf::PcmRing ring(8,128);
    std::atomic<bool> stop{};
    const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(5);
    std::jthread writer([&] {
        for (std::uint64_t i=1;i<=count && !stop.load();) {
            auto data=std::as_bytes(std::span(&i,1));
            if (ring.push(data)) ++i; else std::this_thread::yield();
        }
    });
    unsigned err=0;
    std::array<std::uint64_t,33> buffer{};
    for (std::uint64_t expected=1; expected<=count;) {
        if (std::chrono::steady_clock::now()>deadline) {err=2;break;}
        auto n=ring.pop(std::as_writable_bytes(std::span(buffer)));
        if (!n) {std::this_thread::yield();continue;}
        for (std::size_t i=0;i<n;++i) if (buffer[i]!=expected++) err=3;
        if (err) break;
    }
    stop.store(true);
    writer.join();
    if (err) return static_cast<int>(err);
    std::cout<<"PCM ring: 2/6/8-byte frames wrap/full/short read; 250000 threaded frames in order\n";
}
