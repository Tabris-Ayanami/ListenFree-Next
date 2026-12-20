#include "play_queue.hpp"
int main() {
    lf::PlayQueue q;
    if (!q.replace({"A.wav","B.wav","C.wav"},0) || q.slot()!=1 || !q.identity()) return 1;
    auto id=q.identity();
    auto version=q.version();
    if (q.replace({"bad"},2) || q.identity()!=id || *q.current()!="A.wav") return 2;
    if (!q.advance(1,false) || q.identity()<=id || *q.current()!="B.wav" || q.slot()!=2) return 3;
    if (!q.advance(1,false) || q.advance(1,false) || *q.current()!="C.wav") return 4;
    if (!q.advance(1,true) || *q.current()!="A.wav" ||
        !q.advance(-1,true) || *q.current()!="C.wav") return 5;
    if (!q.select(1) || *q.current()!="B.wav") return 6;
    // Stop discards the successor, rather than just suspending advancement.
    if (!q.matches(version,1)) return 8;
    q.clear();
    if (q.matches(version,1) || q.version()==version) return 9;
    if (q.advance(1,false) || q.advance(1,true) || q.current() || q.identity() || q.slot()) return 7;
}
