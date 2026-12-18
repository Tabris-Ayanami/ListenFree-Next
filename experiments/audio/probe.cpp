#include "pcm_ring.hpp"

#include <cassert>
#include <iostream>
#include <thread>
#include <vector>

using Ring = lf::PcmRing<2, 256>;
using Frame = Ring::Frame;

static Frame reference(std::uint32_t index) {
    return {static_cast<std::int16_t>(static_cast<std::int32_t>((index * 197u + 7u) % 65521u) - 32760),
            static_cast<std::int16_t>(static_cast<std::int32_t>((index * 97u + 503u) % 65513u) - 32756)};
}

static void gapless(std::size_t rate) {
    Ring queue;
    const std::size_t cut = rate / 7 + 13, total = rate / 2 + 71;
    std::vector<Frame> track1, track2;
    for (std::size_t i = 0; i < total; ++i)
        (i < cut ? track1 : track2).push_back(reference(i));
    std::span<const Frame> inputs[]{track1, track2};
    std::size_t source = 0, fed = 0, read = 0, calls = 0;
    bool callback_crossed_split = false;
    while (read < total) {
        while (source < 2) {
            const auto pushed = queue.push(inputs[source].subspan(fed));
            fed += pushed;
            if (fed != inputs[source].size())
                break;
            ++source;
            fed = 0;
        }
        std::array<Frame, 173> buf{};
        const auto n = std::min({buf.size(), std::size_t{43} + (calls++ * 137) % 131, total - read});
        assert(queue.render(std::span(buf).first(n)) == 0);
        for (std::size_t i = 0; i < n; ++i) assert(buf[i] == reference(read + i));
        callback_crossed_split |= read < cut && read + n > cut;
        read += n;
    }
    assert(callback_crossed_split);
    std::cout << "gapless rate=" << rate << " verified_frames=" << total
              << " missing=0 first_track_frames=" << cut << '\n';
}

static void underrun() {
    lf::PcmRing<2, 4> queue;
    const std::array<Frame, 5> in{{{1, 2}, {3, 4}, {5, 6}, {7, 8}, {9, 10}}};
    assert(queue.push(in) == 4);
    assert(queue.push(std::span(in).last(1)) == 0);
    std::array<Frame, 2> prefix{};
    assert(queue.render(prefix) == 0);
    assert(prefix[0] == in[0] && prefix[1] == in[1]);
    assert(queue.push(std::span(in).last(1)) == 1);
    std::array<Frame, 5> out{};
    assert(queue.render(out) == 2);
    assert(out[0] == in[2] && out[1] == in[3] && out[2] == in[4]);
    assert(out[3] == Frame{} && out[4] == Frame{});
    assert(queue.render(out) == out.size());
    assert(std::all_of(out.begin(), out.end(), [](Frame a) { return a == Frame{}; }));
    std::cout << "overflow/backpressure, wrap, underrun=2 and empty silence verified\n";
}

static void threaded() {
    Ring queue;
    constexpr std::size_t total = 250000;
    std::thread producer([&] {
        std::size_t sent = 0;
        while (sent < total) {
            std::array<Frame, 113> buf{};
            const auto n = std::min(buf.size(), total - sent);
            for (std::size_t i = 0; i < n; ++i) buf[i] = reference(sent + i);
            const auto pushed = queue.push(std::span(buf).first(n));
            sent += pushed;
            if (!pushed) std::this_thread::yield();
        }
    });
    std::size_t received = 0;
    while (received < total) {
        std::array<Frame, 89> buf{};
        const auto request = std::min(buf.size(), total - received);
        const auto read = request - queue.render(std::span(buf).first(request));
        for (std::size_t i = 0; i < read; ++i) assert(buf[i] == reference(received + i));
        received += read;
        if (!read) std::this_thread::yield();
    }
    producer.join();
    std::cout << "two-thread sample order verified_frames=" << total << '\n';
}

int main() {
    static_assert(sizeof(Frame) == 4);
    for (const std::size_t rate : {44100, 48000, 96000}) gapless(rate);
    underrun();
    threaded();
}
