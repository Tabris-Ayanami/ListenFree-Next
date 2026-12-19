#pragma once
#include <array>
#include <charconv>
#include <istream>
#include <cstdint>
#include <string_view>

namespace lf::core {
inline constexpr std::size_t max_line=16384;
enum class Read { line, closed, bad_stream };
class LineReader {
    std::array<char,max_line+2> buffer_{};
public:
    Read next(std::istream& stream,std::string_view& line) {
        line={};
        if (!stream.getline(buffer_.data(),static_cast<std::streamsize>(buffer_.size())))
            return stream.eof() ? Read::closed : Read::bad_stream;
        // getline may succeed with bytes and EOF but no delimiter.
        if (stream.eof()) return Read::closed;
        line={buffer_.data(),static_cast<std::size_t>(stream.gcount()-1)};
        return Read::line;
    }
};
enum class Op { status, open, pause, resume, stop, seek, volume, quit };
enum class Error { none, malformed, bad_version, unknown_op, bad_argument, stale_id };
struct Request {
    std::uint64_t id{};
    Op op{};
    std::string_view path;
    unsigned value{};
    Error error{Error::malformed};
};

constexpr std::string_view name(Error error) {
    using enum Error;
    switch (error) {
        case none: return "ok";
        case bad_version: return "bad_version";
        case unknown_op: return "unknown_op";
        case bad_argument: return "bad_argument";
        case stale_id: return "stale_id";
        default: return "malformed";
    }
}

template<class U> bool number(std::string_view in,U& value) {
    if (in.empty()) return false;
    auto result=std::from_chars(in.data(),in.data()+in.size(),value);
    return result.ec==std::errc{} && result.ptr==in.data()+in.size();
}

inline Request parse(std::string_view line) {
    Request r;
    if (!line.empty() && line.back()=='\r') line.remove_suffix(1);
    if (line.empty() || line.size()>max_line) return r;
    for (unsigned char c:line)
        if ((c<32 && c!='\t') || c==127) return r;
    const auto v=line.find('\t');
    if (v==line.npos) return r;
    if (line.substr(0,v)!="LF1") { r.error=Error::bad_version; return r; }
    line.remove_prefix(v+1);
    const auto id=line.find('\t');
    if (id==line.npos || !number(line.substr(0,id),r.id) || !r.id) { r.id=0; return r; }
    line.remove_prefix(id+1);
    const auto sep=line.find('\t');
    const auto command=line.substr(0,sep);
    const auto arg=sep==line.npos ? std::string_view{} : line.substr(sep+1);
    if (arg.find('\t')!=arg.npos) return r;
    r.error=Error::bad_argument;
    if (command=="open") {
        r.op=Op::open;
        if (arg.empty()) return r;
        r.path=arg;
    } else if (command=="seek" || command=="volume") {
        r.op=command=="seek" ? Op::seek : Op::volume;
        if (!number(arg,r.value) || r.value>10000) return r;
    } else {
        if      (command=="status") r.op=Op::status;
        else if (command=="pause")  r.op=Op::pause;
        else if (command=="resume") r.op=Op::resume;
        else if (command=="stop")   r.op=Op::stop;
        else if (command=="quit")   r.op=Op::quit;
        else { r.error=Error::unknown_op; return r; }
        if (sep!=line.npos) return r;
    }
    r.error=Error::none;
    return r;
}

class Gate {
    std::uint64_t last_{};
public:
    Request accept(std::string_view line) {
        auto r=parse(line);
        if (r.error==Error::none) {
            if (r.id<=last_) r.error=Error::stale_id;
            else last_=r.id;
        }
        return r;
    }
};
}
