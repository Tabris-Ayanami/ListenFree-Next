#include "pcm_ring.hpp"
#include <bit>
#include <charconv>
#include <fstream>
#include <iostream>
#include <optional>
#include <stdexcept>
#include <string_view>

using Ring = lf::PcmRing<1, 256>;
using Frame = Ring::Frame;
using Limit = std::optional<std::uint64_t>;

static Limit parse(std::string_view s) {
    if (s == "-") return {};
    std::uint64_t n{};
    const auto [end, ec] = std::from_chars(s.data(), s.data()+s.size(), n);
    if (ec != std::errc{} || end != s.data()+s.size())
        throw std::runtime_error("invalid exact sample count");
    return n;
}

class Collect {
    Ring ring;
    std::size_t queued = 0;
public:
    std::uint64_t started_calls = 0, crossed = 0, missing = 0, short_writes = 0;
    std::uint64_t output = 0;
    std::optional<std::uint64_t> boundary;

    void drain(std::size_t n) {
        std::array<Frame, 89> buf;
        // Offline driver: issue a callback only when its samples are known ready.
        const auto absent = ring.render(std::span(buf).first(n));
        missing += absent;
        if (absent) throw std::runtime_error("unexpected ring underrun");
        if (boundary && output < *boundary && *boundary < output+n) ++crossed;
        for (std::size_t i=0; i<n; ++i) {
            const auto bits = std::bit_cast<std::uint16_t>(buf[i][0]);
            const unsigned char bytes[2] = {static_cast<unsigned char>(bits), static_cast<unsigned char>(bits >> 8)};
            std::cout.write(reinterpret_cast<const char*>(bytes), 2);
        }
        if (!std::cout) throw std::runtime_error("output failed");
        ++started_calls;
        output += n;
        queued -= n;
    }

    void push(std::span<const Frame> input) {
        while (!input.empty()) {
            const auto n = ring.push(input);
            if (n < input.size()) ++short_writes;
            queued += n;
            input = input.subspan(n);
            while (queued >= 89) drain(89);
        }
    }
    void finish() { if (queued) drain(queued); }
};

static std::pair<std::uint64_t,std::uint64_t> track(Collect& sink, const char* path, Limit exact) {
    std::ifstream in(path, std::ios::binary);
    if (!in) throw std::runtime_error("cannot open PCM file");
    std::uint64_t kept=0, discarded=0;
    std::array<unsigned char, 1022> raw;
    std::array<Frame, 511> frames;
    while (in.read(reinterpret_cast<char*>(raw.data()), raw.size()) || in.gcount()) {
        const auto bytes=static_cast<std::size_t>(in.gcount());
        if (bytes%2) throw std::runtime_error("incomplete PCM frame");
        const auto available=bytes/2;
        // The decoder owns leading trims. Never trim an unknown track, and
        // never pad a short track to meet its metadata.
        const auto valid=exact ? static_cast<std::size_t>(std::min<std::uint64_t>(available,*exact-kept)) : available;
        for (std::size_t i=0; i<valid; ++i) {
            const auto bits = static_cast<std::uint16_t>(raw[2*i] | (raw[2*i+1]<<8));
            frames[i][0]=std::bit_cast<std::int16_t>(bits);
        }
        sink.push(std::span(frames).first(valid));
        kept+=valid;
        discarded+=available-valid;
    }
    if (in.bad() || !in.eof()) throw std::runtime_error("PCM read failure");
    if (exact && kept!=*exact) throw std::runtime_error("PCM shorter than verified duration");
    return {kept,discarded};
}

int main(int argc, char** argv) {
    if (argc!=5) { std::cerr<<"usage: splice_probe first.raw count|- second.raw count|-\n"; return 2; }
    try {
        const auto first_limit=parse(argv[2]), second_limit=parse(argv[4]);
        Collect sink;
        const auto first=track(sink,argv[1],first_limit);
        sink.boundary=first.first;
        const auto second=track(sink,argv[3],second_limit);
        sink.finish();
        std::cout.flush();
        if (!std::cout) throw std::runtime_error("output failed");
        std::cerr<<"{\"output_frames\":"<<sink.output<<",\"tail_discarded\":["<<first.second<<","<<second.second
                 <<"],\"callbacks\":"<<sink.started_calls<<",\"crossing_callbacks\":"<<sink.crossed
                 <<",\"short_writes\":"<<sink.short_writes<<",\"underrun_frames\":"<<sink.missing<<"}\n";
    } catch (const std::exception& e) { std::cerr<<e.what()<<'\n';return 2; }
}
