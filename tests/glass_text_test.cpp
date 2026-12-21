#include "ui/theme/glass_text.hpp"
#include <array>
#include <cmath>

int main() {
    using namespace lf::ui;
    const auto p=theme_tokens(ThemeMode::dark);
    const auto limit=dark_text_background_limit(p);
    if (!(limit>0&&limit<1)||p.fonts.island_title.size_dip!=14.f||
        p.fonts.secondary.size_dip!=12.f||p.fonts.caption.size_dip!=11.f) return 1;
    if (contrast_ratio(p.progress_track,p.progress_fill)<3.f) return 2;
    for (unsigned r=0;r<=255;r+=17)
      for (unsigned g=0;g<=255;g+=17)
        for (unsigned b=0;b<=255;b+=17) {
            const Srgb src{static_cast<std::uint8_t>(r),static_cast<std::uint8_t>(g),
                           static_cast<std::uint8_t>(b)};
            const auto in=relative_luminance(src);
            const auto scale=in>limit?limit/in:1.f;
            auto out=[&](unsigned c) {
                const auto l=srgb_channel_to_linear(static_cast<float>(c)/255.f);
                return static_cast<std::uint8_t>(std::round(linear_channel_to_srgb(l*scale)*255.f));
            };
            const Srgb dst{out(r),out(g),out(b)};
            for (auto ink : {p.primary_text,p.secondary_text})
                if (contrast_ratio(ink,dst)<kMinActiveTextContrast) return 3;
        }
}
