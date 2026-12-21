#include "core_protocol.hpp"
#include <string>
#include <sstream>

int main() {
    using namespace lf::core;
    Gate g;
    auto r=g.accept("LF1\t1\topen\tC:\\Music\\test.wav\r");
    if (r.error!=Error::none || r.id!=1 || r.op!=Op::open || r.path!="C:\\Music\\test.wav") return 1;
    if (g.accept("LF1\t1\tstop").error!=Error::stale_id ||
        g.accept("LF1\t0\tquit").error!=Error::malformed ||
        g.accept("LF2\t2\tquit").error!=Error::bad_version ||
        g.accept("LF1\t2\tseek\t10001").error!=Error::bad_argument ||
        g.accept("LF1\t2\tseek\t-1").error!=Error::bad_argument ||
        g.accept("LF1\t2\tvolume\t40.2").error!=Error::bad_argument ||
        g.accept("LF1\t2\tstop\t").error!=Error::bad_argument ||
        g.accept("LF1\t2\tstop\t\tx").error!=Error::malformed ||
        g.accept("LF1\t2\tlaunch").error!=Error::unknown_op ||
        g.accept("LF1\t18446744073709551616\tquit").error!=Error::malformed ||
        g.accept(std::string_view("LF1\t2\tquit\0",11)).error!=Error::malformed ||
        g.accept(std::string(max_line+1,'X')).error!=Error::malformed) return 2;
    r=g.accept("LF1\t2\tseek\t10000");
    if (r.error!=Error::none || r.op!=Op::seek || r.value!=10000 ||
        g.accept("LF1\t1\tstatus").error!=Error::stale_id ||
        g.accept("LF1\t3\tquit").error!=Error::none) return 3;
    LineReader reader;
    std::string_view line;
    std::istringstream input("LF1\t4\tstatus\r\nLF1\t5\tquit");
    if (reader.next(input,line)!=Read::line || g.accept(line).error!=Error::none ||
        reader.next(input,line)!=Read::closed || !line.empty()) return 4;
    std::istringstream oversize(std::string(max_line+2,'X')+"\n");
    if (reader.next(oversize,line)!=Read::bad_stream) return 5;
    std::istringstream empty("\n");
    if (reader.next(empty,line)!=Read::line || !line.empty()) return 6;
    Reply reply;
    constexpr std::string_view sample="LF1\t7\tok\tplaying\t3\t48000\t480\t120000\t0\t2000\t1\t0\t80004005\r";
    if (!response(sample,7,reply) || reply.position!=480 || reply.gain!=2000 ||
        reply.hr!=0x80004005 || reply.state!="playing" || response(sample,8,reply) ||
        response("LF2\t7\tok\tplaying\t3\t48000\t480\t120000\t0\t2000\t1\t0\t0",7,reply) ||
        response("LF1\t7\tok\tplaying\t3\t48000\t480\t120000\t0\t2000\t1\t2\t0",7,reply) ||
        response("LF1\t7\tok\tplaying\t3\t48000\t480\t120000\t0\t2000\t1\t0\t0\tx",7,reply))
        return 7;
    if (parse("LF1\t8\tqueue\t0|C:/A.wav|C:/B.wav").op!=Op::queue ||
        parse("LF1\t9\tshuffle\t2").error!=Error::bad_argument ||
        !response("LF1\t9\tok\tplaying\t4\t48000\t0\t120000\t0\t2000\t1\t0\t0\t12\t2\t4\tB",9,reply) ||
        reply.track!=12 || reply.slot!=2 || reply.queue_version!=4 || reply.title!="B") return 8;
    std::vector<std::string_view> names;
    std::uint64_t version;
    unsigned slot;
    if (!queue_names("LFQ1\t4\t17\t2\tA\tB",4,17,names) || names.size()!=2 || names[1]!="B" ||
        queue_names("LFQ1\t4\t16\t1\told",4,17,names) ||
        queue_names("LFQ1\t4\t17\t1\tA\t",4,17,names) ||
        queue_names("LFQ1\t4\t17\t2\tA",4,17,names) ||
        !queue_names("LFQ1\t5\t18\t0",5,18,names) || !names.empty() ||
        !selection("17|1",version,slot) || version!=17 || slot!=1 || selection("17|256",version,slot)) return 9;
    auto request=parse("LF1\t10\ttrack_file\t42");
    if(request.op!=Op::track_file||request.error!=Error::none||request.identity!=42||
       parse("LF1\t10\ttrack_file\t0").error!=Error::bad_argument||
       parse("LF1\t10\ttrack_file\t18446744073709551616").error!=Error::bad_argument||
       parse("LF1\t10\ttrack_file\t42\tC:/wrong.wav").error!=Error::malformed) return 10;
    std::uint64_t track=0;
    std::string_view path;
    if(!track_file("LFP1\t8\t42\tC:\\Music\\x.wav",8,track,path)||track!=42||
       path!="C:\\Music\\x.wav"||
       !track_file("LFP1\t8\t43\t",8,track,path)||track!=43||!path.empty()||
       track_file("LFP1\t7\t42\tC:/x",8,track,path)||
       track_file("LFP1\t8\t0\tC:/x",8,track,path)||
       track_file("LFP1\t8\t42\t\\\\server\\x",8,track,path)||
       track_file("LFP1\t8\t42\tC:/x:alternate",8,track,path)||
       track_file("LFP1\t8\t42\tC:/x\tfake",8,track,path)||
       track_file("LFP1\t8\t42\tC:/"+std::string(max_line,'X'),8,track,path)) return 11;
}
