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
}
