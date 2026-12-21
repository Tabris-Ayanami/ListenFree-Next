#include "progress_damage.hpp"
#include <limits>

int main() {
    using namespace lf;
    const auto a=progress_damage(1600,1,1563,1576);
    if (!a||a.top!=1561||a.bottom!=1578) return 1;
    const auto b=progress_damage(100,1.25f,22,35);
    if (!b||b.top!=25||b.bottom!=46) return 2;
    const auto c=progress_damage(100,1.5f,64,68);
    if (!c||c.top!=94||c.bottom!=100) return 3;
    if (progress_damage(100,0,22,35)||progress_damage(100,1,44,44)||
        progress_damage(100,1,105,120)||progress_damage(100,1,-20,-9)||
        progress_damage(100,1,0,std::numeric_limits<float>::quiet_NaN())) return 4;
}
