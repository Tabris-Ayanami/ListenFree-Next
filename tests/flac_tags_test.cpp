#include "flac_tags.hpp"
#include <fstream>
#include <iostream>
#include <sstream>
#include <string>
using namespace std::string_literals;
static std::string u32(std::uint32_t n,bool le=false) {
    std::string b(4,0);
    for (unsigned i=0;i!=4;++i) b[le?i:3-i]=static_cast<char>(n>>(i*8));
    return b;
}
static std::string field(const std::string& s,bool le=false) {
    return u32(static_cast<std::uint32_t>(s.size()),le)+s;
}
static std::string block(unsigned type,const std::string& s) {
    auto b=field(s);
    b[0]=static_cast<char>(type);
    return b;
}
static std::string image(unsigned kind,const std::string& mime,const std::string& data) {
    return u32(kind)+field(mime)+field("")+u32(32)+u32(32)+u32(24)+u32(0)+field(data);
}
static lf::id3::Tag read(const std::string& data) {
    std::istringstream f(data);
    return lf::flac::read_local(f);
}
int main(int argc,char** argv) {
    const auto stream="fLaC"+block(0,std::string(34,0));
    const auto comments=field("Vendor",true)+u32(4,true)+field("title=\xe6\xad\x8c",true)+
        field("ArTiSt=Performer",true)+field("ALBUM=Collection",true)+field("TITLE=Ignored",true);
    const auto front="\x89PNG\r\n\x1a\nA"s;
    const auto tagged=stream+block(4,comments)+block(6,image(4,"image/jpeg","\xff\xd8\xff"s))+
        block(6,image(3,"-->","https://example.invalid"))+block(0x86,image(3,"image/png",front));
    const auto t=read(tagged);
    if(t.title!=u"\u6b4c"||t.artist!=u"Performer"||t.album!=u"Collection"||
        t.cover.size()!=front.size()||t.cover.back()!='A') return 1;
    if(!read(tagged.substr(0,tagged.size()-1)).title.empty()) return 2;
    if(!read("fLaC"+block(0x84,comments)).title.empty()) return 3;
    if(!read(stream+block(0x84,field("",true)+u32(0xffffffff,true))).title.empty()) return 4;
    if(!read(stream+block(0x86,image(3,"image/png","not a png"))).cover.empty()) return 5;
    if(!read(stream+block(4,comments)+block(0x81,std::string(6,0)).substr(0,8)).title.empty()) return 6;
    if(!read("unknown").title.empty()) return 7;
    if(argc==2) {
        std::ifstream f(argv[1],std::ios::binary);
        const auto x=lf::flac::read_local(f);
        if(x.title!=u"\u5408\u6210\u6d4b\u8bd5"||x.artist!=u"ListenFree test fixture"||
           x.album!=u"Synthetic album"||x.cover.size()<8||x.cover[0]!=137) return 8;
    }
    std::cout<<"FLAC tags and embedded artwork verified\n";
}
