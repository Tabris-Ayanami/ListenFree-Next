#pragma once
#include <array>
#include <charconv>
#include <istream>
#include <vector>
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
enum class Op { status, track_file, open, queue, queue_view, select, next, previous, restart, shuffle, pause, resume, stop, seek, volume, quit };
enum class Error { none, malformed, bad_version, unknown_op, bad_argument, stale_id };
struct Request {
    std::uint64_t id{};
    Op op{};
    std::string_view path;
    unsigned value{};
    std::uint64_t identity{};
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
    if (command=="open" || command=="queue" || command=="select") {
        r.op=command=="open"?Op::open:command=="queue"?Op::queue:Op::select;
        if (arg.empty()) return r;
        r.path=arg;
    } else if (command=="track_file") {
        r.op=Op::track_file;
        if (!number(arg,r.identity) || !r.identity) return r;
    } else if (command=="seek" || command=="volume" || command=="shuffle") {
        r.op=command=="seek" ? Op::seek : command=="volume" ? Op::volume : Op::shuffle;
        if (!number(arg,r.value) || r.value>(r.op==Op::shuffle?1u:10000u)) return r;
    } else {
        if      (command=="status") r.op=Op::status;
        else if (command=="queue_view") r.op=Op::queue_view;
        else if (command=="next") r.op=Op::next;
        else if (command=="previous") r.op=Op::previous;
        else if (command=="restart") r.op=Op::restart;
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

namespace lf::core {
struct Reply {
    std::uint64_t revision{}, position{}, duration{}, missing{};
    unsigned rate{}, gain{}, seekable{}, paused{};
    std::uint32_t hr{};
    std::string_view result,state,title;
    std::uint64_t track{}, queue_version{};
    unsigned slot{};
};
inline bool response(std::string_view line,std::uint64_t expected,Reply& out) {
    if (!line.empty() && line.back()=='\r') line.remove_suffix(1);
    std::array<std::string_view,13> fields;
    std::string_view extra;
    for (std::size_t i=0;i<fields.size();++i) {
        auto sep=line.find('\t');
        if (sep==line.npos && i+1!=fields.size()) return false;
        fields[i]=line.substr(0,sep);
        if (sep!=line.npos) line.remove_prefix(sep+1);
        if (i+1==fields.size() && sep!=line.npos) { if (line.empty()) return false; extra=line; }
    }
    std::uint64_t id=0;
    Reply r;
    if (fields[0]!="LF1" || !number(fields[1],id) || id!=expected || fields[2].empty() ||
        !number(fields[4],r.revision) || !number(fields[5],r.rate) || r.rate>768000 ||
        !number(fields[6],r.position) || !number(fields[7],r.duration) ||
        !number(fields[8],r.missing) || !number(fields[9],r.gain) || r.gain>10000 ||
        !number(fields[10],r.seekable) || r.seekable>1 ||
        !number(fields[11],r.paused) || r.paused>1 || fields[12].empty()) return false;
    auto h=fields[12];
    auto p=std::from_chars(h.data(),h.data()+h.size(),r.hr,16);
    if (p.ec!=std::errc{} || p.ptr!=h.data()+h.size()) return false;
    r.result=fields[2]; r.state=fields[3];
    if (r.state!="idle" && r.state!="opening" && r.state!="playing" &&
        r.state!="paused" && r.state!="ended" && r.state!="error") return false;
    if (!extra.empty()) {
        auto a=extra.find('\t'), b=a==extra.npos?extra.npos:extra.find('\t',a+1);
        if (b==extra.npos || !number(extra.substr(0,a),r.track) ||
            !number(extra.substr(a+1,b-a-1),r.slot)) return false;
        auto c=extra.find('\t',b+1);
        if (c==extra.npos || !number(extra.substr(b+1,c-b-1),r.queue_version)) return false;
        r.title=extra.substr(c+1);
        if (r.title.find('\t')!=r.title.npos || r.title.size()>1024) return false;
    }
    out=r;
    return true;
}
inline bool selection(std::string_view text,std::uint64_t& version,unsigned& index) {
    auto split=text.find('|');
    return split!=text.npos && number(text.substr(0,split),version) &&
           number(text.substr(split+1),index) && index<256;
}

// A reply for the current local path, independently versioned so existing LF1
// status fields and old clients stay compatible.
inline bool track_file(std::string_view line,std::uint64_t expected,std::uint64_t& identity,
                       std::string_view& path) {
    identity=0; path={};
    if (line.size()>=max_line || !line.starts_with("LFP1\t")) return false;
    line.remove_prefix(5);
    const auto a=line.find('\t');
    const auto b=a==line.npos?line.npos:line.find('\t',a+1);
    std::uint64_t id{}, track{};
    if (b==line.npos||!number(line.substr(0,a),id)||id!=expected||
        !number(line.substr(a+1,b-a-1),track)) return false;
    line.remove_prefix(b+1);
    if (!line.empty()) {
        if (!track||line.size()<4||
            !((line[0]>='A'&&line[0]<='Z')||(line[0]>='a'&&line[0]<='z'))||
            line[1]!=':'||(line[2]!='\\'&&line[2]!='/')||line.find(':',2)!=line.npos) return false;
        for (unsigned char c:line) if (c<32||c==127) return false;
    }
    identity=track; path=line;
    return true;
}
inline bool queue_names(std::string_view line,std::uint64_t expected,std::uint64_t version,
                        std::vector<std::string_view>& names) {
    if (line.empty() || line.size()>max_line || line.back()=='\t') return false;
    auto field=[&] {
        auto pos=line.find('\t');
        auto value=line.substr(0,pos);
        if (pos==line.npos) line={};
        else line.remove_prefix(pos+1);
        return value;
    };
    std::uint64_t id=0, v=0;
    unsigned count=0;
    if (field()!="LFQ1" || !number(field(),id) || id!=expected ||
        !number(field(),v) || v!=version || !number(field(),count) || count>256) return false;
    std::vector<std::string_view> parsed;
    for (unsigned i=0;i<count;++i) {
        auto t=field();
        if (t.empty() || t.size()>1024) return false;
        for (unsigned char c:t) if (c<32 || c==127) return false;
        parsed.push_back(t);
    }
    if (!line.empty()) return false;
    names=std::move(parsed);
    return true;
}
}
