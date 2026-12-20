#pragma once
#include "id3_art.hpp"

namespace lf::flac {
using id3::Bytes;
using id3::Tag;

// RFC 9639 sections 8.6 and 8.8: comment lengths are little endian;
// picture fields and the outer FLAC block length are big endian.
struct Cursor {
    Bytes remaining;
    bool number(std::uint32_t& n,bool little=false) {
        if (remaining.size()<4) return false;
        n=0;
        for (unsigned i=0;i!=4;++i) n=(n<<8)|remaining[little?3-i:i];
        remaining=remaining.subspan(4);
        return true;
    }
    bool sized(Bytes& b,bool little=false) {
        std::uint32_t n{};
        if (!number(n,little)||n>remaining.size()) return false;
        b=remaining.first(n);
        remaining=remaining.subspan(n);
        return true;
    }
};
inline bool key(Bytes b,std::string_view k) {
    if(b.size()<k.size()+1||b[k.size()]!='=') return false;
    for(std::size_t i=0;i<k.size();++i) {
        const auto c=b[i];
        if ((c>='a'&&c<='z'?c-'a'+'A':c)!=k[i]) return false;
    }
    return true;
}
inline void comment(Bytes bytes,Tag& target) {
    Cursor c{bytes};
    Bytes entry;
    std::uint32_t count=0;
    if(!c.sized(entry,true)||!c.number(count,true)||count>4096||count>c.remaining.size()/4) return;
    Tag tmp;
    for(std::uint32_t i=0;i<count;++i) {
        if(!c.sized(entry,true)) return;
        if(tmp.title.empty()&&key(entry,"TITLE")) tmp.title=id3::text_payload(entry.subspan(6),3);
        else if(tmp.artist.empty()&&key(entry,"ARTIST")) tmp.artist=id3::text_payload(entry.subspan(7),3);
        else if(tmp.album.empty()&&key(entry,"ALBUM")) tmp.album=id3::text_payload(entry.subspan(6),3);
    }
    target.title=std::move(tmp.title);
    target.artist=std::move(tmp.artist);
    target.album=std::move(tmp.album);
}
inline Bytes picture(Bytes block,bool& front) {
    Cursor c{block};
    std::uint32_t type{},ignored{};
    Bytes mime,description,data;
    if(!c.number(type)||!c.sized(mime)||!c.sized(description)) return {};
    for(unsigned i=0;i!=4;++i) if(!c.number(ignored)) return {};
    if(!c.sized(data)||!c.remaining.empty()||data.size()>id3::max_image) return {};
    const bool jpeg=mime.size()==10&&id3::matches(mime,"image/jpeg") &&
        data.size()>=3&&data[0]==255&&data[1]==216&&data[2]==255;
    const bool png=mime.size()==9&&id3::matches(mime,"image/png") &&
        data.size()>=8&&data[0]==137&&id3::matches(data.subspan(1),"PNG\r\n\x1a\n");
    if(!jpeg&&!png) return {}; // linked/out-of-scope pictures are never fetched
    front=type==3;
    return data;
}
// Input positioned after fLaC; only the metadata chain is scanned.
inline Tag read(std::istream& f) {
    constexpr std::size_t total_max=32*1024*1024,comment_max=1024*1024;
    Tag t;
    bool front_chosen=false,comments=false;
    std::size_t total=0;
    for(unsigned i=0;i!=256;++i) {
        std::array<std::uint8_t,4> h{};
        if(!f.read(reinterpret_cast<char*>(h.data()),4)) return {};
        const auto type=h[0]&127;
        const auto len=std::size_t(h[1])*65536u+std::size_t(h[2])*256u+h[3];
        if(type==127||(i==0?(type!=0||len!=34):type==0)||len>total_max-total-4) return {};
        total+=len+4;
        const bool read_comment=type==4&&!comments&&len<=comment_max;
        const bool read_picture=type==6&&!front_chosen&&len<=id3::max_tag;
        if(read_comment||read_picture) {
            std::vector<std::uint8_t> payload(len);
            if(len&&!f.read(reinterpret_cast<char*>(payload.data()),static_cast<std::streamsize>(len))) return {};
            if(read_comment) { comment(payload,t); comments=true; }
            if(read_picture) {
                bool front=false;
                auto image=picture(payload,front);
                if(!image.empty()&&(t.cover.empty()||front)) {
                    t.cover.assign(image.begin(),image.end());
                    front_chosen=front;
                }
            }
        } else if(f.ignore(static_cast<std::streamsize>(len)).gcount()!=static_cast<std::streamsize>(len)) return {};
        if(h[0]&128) return t;
        if(total>total_max-4) return {};
    }
    return {};
}
inline Tag read_local(std::istream& f) {
    std::array<std::uint8_t,4> magic{};
    if(!f.read(reinterpret_cast<char*>(magic.data()),4)) return {};
    if(id3::matches(magic,"fLaC")) return read(f);
    if(!id3::matches(magic,"ID3")) return {};
    if(!f.seekg(0)) return {};
    return id3::read(f);
}
}
