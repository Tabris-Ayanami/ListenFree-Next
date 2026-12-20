#pragma once
#include <algorithm>
#include <array>
#include <cstdint>
#include <istream>
#include <span>
#include <string>
#include <string_view>
#include <vector>

namespace lf::id3 {
using Bytes=std::span<const std::uint8_t>;
inline constexpr std::size_t max_tag=8*1024*1024,max_image=6*1024*1024;
struct Tag {
    std::u16string title, artist, album;
    std::vector<std::uint8_t> cover;
};
inline bool syncsafe(Bytes b,std::size_t& n) {
    n=0;
    for (auto c:b) {
        if (c&128) return false;
        n=(n<<7)|c;
    }
    return true;
}
inline std::u16string text_payload(Bytes b,unsigned encoding) {
    if (b.empty() || b.size()>8191) return {};
    std::u16string s;
    auto append=[&](std::uint32_t c) {
        if (c<32 || (c>=127 && c<=159)) c=32;
        if (c>=0x10000) {
            c-=0x10000;
            s.push_back(static_cast<char16_t>(0xd800+(c>>10)));
            s.push_back(static_cast<char16_t>(0xdc00+(c&1023)));
        } else s.push_back(static_cast<char16_t>(c));
    };
    if (encoding==0) {
        for(auto c:b) { if (!c || s.size()>=1024) break; append(c); }
    } else if (encoding==1 || encoding==2) {
        bool little=false;
        if (encoding==1) {
            if (b.size()<2) return {};
            if (b[0]==255&&b[1]==254) little=true;
            else if (b[0]!=254||b[1]!=255) return {};
            b=b.subspan(2);
        }
        auto unit=[&](std::size_t i) { return static_cast<unsigned>(little ? b[i]|b[i+1]<<8 : b[i]<<8|b[i+1]); };
        for (std::size_t i=0;i+1<b.size()&&s.size()<1024;i+=2) {
            auto c=unit(i);
            if (!c) break;
            if (c>=0xd800 && c<=0xdbff && i+3<b.size() && unit(i+2)>=0xdc00 && unit(i+2)<=0xdfff) {
                append(0x10000+((c-0xd800)<<10)+(unit(i+2)-0xdc00));
                i+=2;
            } else append(c>=0xd800 && c<=0xdfff ? 0xfffd : c);
        }
    } else if (encoding==3) {
        for (std::size_t i=0;i<b.size()&&s.size()<1024;) {
            auto c=static_cast<unsigned>(b[i++]);
            if (!c) break;
            if (c<128) { append(c); continue; }
            unsigned count=0, min=0;
            if (c>=0xc2 && c<=0xdf) { count=1; min=0x80; c&=31; }
            else if (c>=0xe0 && c<=0xef) { count=2; min=0x800; c&=15; }
            else if (c>=0xf0 && c<=0xf4) { count=3; min=0x10000; c&=7; }
            else { append(0xfffd); continue; }
            while (count && i<b.size() && (b[i]&0xc0)==0x80) {
                c=(c<<6)|(b[i++]&63); --count;
            }
            append(count||c<min||c>0x10ffff||(c>=0xd800&&c<=0xdfff)?0xfffd:c);
        }
    }
    return s;
}
inline std::u16string text(Bytes b) {
    return b.empty()?std::u16string{}:text_payload(b.subspan(1),b.front());
}
inline bool matches(Bytes b,std::string_view s) {
    return b.size()>=s.size()&&std::equal(s.begin(),s.end(),b.begin());
}
inline Bytes image(Bytes b,bool& front) {
    if (b.size()<6||b[0]>3) return {};
    const bool wide=b[0]==1||b[0]==2;
    const auto m=b.subspan(1);
    const auto end=std::find(m.begin(),m.begin()+std::min<std::size_t>(64,m.size()),0);
    auto n=static_cast<std::size_t>(end-m.begin());
    if (n+2>=m.size()||m[n]!=0) return {};
    const bool jpeg=n==10&&matches(m,"image/jpeg");
    const bool png=n==9&&matches(m,"image/png");
    if (!jpeg&&!png) return {}; // no URL or external image
    front=m[n+1]==3;
    b=m.subspan(n+2);
    const std::size_t stride=wide?2:1;
    for (std::size_t i=0;i+stride<=b.size();i+=stride) {
        if (b[i] || (wide&&b[i+1])) continue;
        auto data=b.subspan(i+stride);
        if (data.size()>max_image) return {};
        if (jpeg && data.size()>=3 && data[0]==255&&data[1]==216&&data[2]==255) return data;
        if (png && data.size()>=8 && data[0]==137&&matches(data.subspan(1),"PNG\r\n\x1a\n")) return data;
        return {};
    }
    return {};
}
// Standard uncompressed, non-unsynchronized ID3v2.3 / v2.4. Do not guess offsets
// for unsupported headers or for a truncated frame.
inline Tag read(std::istream& f) {
    Tag t;
    std::array<std::uint8_t,10> hdr{};
    if (!f.read(reinterpret_cast<char*>(hdr.data()),10)||!matches(hdr,"ID3")||
        (hdr[3]!=3&&hdr[3]!=4)||hdr[5]!=0) return t;
    std::size_t n=0;
    if (!syncsafe(Bytes(hdr).subspan(6),n)||n>max_tag) return t;
    std::vector<std::uint8_t> payload(n);
    if (n && !f.read(reinterpret_cast<char*>(payload.data()),static_cast<std::streamsize>(n))) return t;
    Bytes frames(payload), best;
    bool front_chosen=false;
    while (frames.size()>=10 && frames[0]) {
        std::size_t len=0;
        if (hdr[3]==4) { if (!syncsafe(frames.subspan(4,4),len)) break; }
        else for(auto v:frames.subspan(4,4)) len=(len<<8)|v;
        if (len>frames.size()-10) break;
        if (frames[9]==0) {
            auto b=frames.subspan(10,len);
            if (matches(frames,"TIT2")&&t.title.empty()) t.title=text(b);
            else if (matches(frames,"TPE1")&&t.artist.empty()) t.artist=text(b);
            else if (matches(frames,"TALB")&&t.album.empty()) t.album=text(b);
            else if (matches(frames,"APIC")&&!front_chosen) {
                bool front=false;
                auto im=image(b,front);
                if(!im.empty()&&(best.empty()||front)) { best=im; front_chosen=front; }
            }
        }
        frames=frames.subspan(10+len);
    }
    if (!best.empty()) t.cover.assign(best.begin(),best.end());
    return t;
}
}
