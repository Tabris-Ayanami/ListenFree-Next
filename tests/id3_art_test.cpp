#include "id3_art.hpp"
#include <iostream>
#include <sstream>
using namespace std::string_literals;
static std::string frame(std::string name,std::string data) {
    name.append(3,'\0');
    name.push_back(static_cast<char>(data.size()));
    name.append(2,'\0');
    return name+data;
}
static std::string wrap(std::string data,char version=3) {
    auto n=data.size();
    std::string h="ID3\3\0\0\0\0\0\0"s;
    h[3]=version;
    for(int i=9;i>=6;--i) { h[i]=static_cast<char>(n&127); n>>=7; }
    return h+data;
}
static lf::id3::Tag parse(const std::string& s) {
    std::istringstream f(s);
    return lf::id3::read(f);
}
int main() {
    const auto sample=wrap(frame("TIT2","\3\xe6\xad\x8c\xf0\x9f\x8e\xb5"s)+
      frame("TPE1","\1\xff\xfe\x2d\x4e\0\0"s)+frame("TALB","\0caf\xe9"s)+
      frame("APIC","\0image/jpeg\0\4old\0\xff\xd8\xff" "a"s)+
      frame("APIC","\0image/png\0\3\0\x89PNG\r\n\x1a\n" "b"s));
    const auto t=parse(sample);
    if (t.title!=u"\u6b4c\U0001f3b5"||t.artist!=u"\u4e2d"||t.album!=u"caf\u00e9"||
       t.cover.size()!=9||t.cover.back()!='b') return 1;
    if (!parse(sample.substr(0,sample.size()-1)).cover.empty()) return 2;
    if (!parse(wrap(frame("APIC","\0-->\0\3\0https://example.invalid"s))).cover.empty()) return 3;
    if (parse(wrap(frame("TIT2","\3v4"s),4)).title!=u"v4") return 4;
    auto invalid=sample; invalid[6]=static_cast<char>(255);
    if (!parse(invalid).title.empty()) return 5;
    if (!parse(wrap("TIT2\x7f\xff\xff\xff\0\0"s)).title.empty()) return 6;
    std::cout<<"ID3 metadata and attached picture tests passed\n";
}
