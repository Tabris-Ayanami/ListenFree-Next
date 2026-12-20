#pragma once
#include <cstdint>
#include <filesystem>
#include <vector>

namespace lf {
class PlayQueue {
    std::vector<std::filesystem::path> items_;
    std::size_t index_{};
    std::uint64_t serial_{}, version_{};
public:
    bool replace(std::vector<std::filesystem::path> items,std::size_t index) {
        if (index>=items.size()) return false;
        items_=std::move(items); index_=index; ++serial_; ++version_;
        return true;
    }
    void clear() { if (!items_.empty()) ++version_; items_.clear(); index_=0; }
    [[nodiscard]] std::uint64_t version() const { return version_; }
    [[nodiscard]] const auto& entries() const { return items_; }
    [[nodiscard]] std::size_t size() const { return items_.size(); }
    [[nodiscard]] unsigned slot() const { return items_.empty()?0:static_cast<unsigned>(index_+1); }
    [[nodiscard]] std::uint64_t identity() const { return items_.empty()?0:serial_; }
    [[nodiscard]] const std::filesystem::path* current() const {
        return items_.empty()?nullptr:&items_[index_];
    }
    bool advance(int direction,bool wrap) {
        if (items_.empty()) return false;
        if (direction>0 && index_+1<items_.size()) ++index_;
        else if (direction<0 && index_) --index_;
        else if (wrap) index_=direction>0?0:items_.size()-1;
        else return false;
        ++serial_;
        return true;
    }
    [[nodiscard]] bool matches(std::uint64_t version,std::size_t index) const {
        return version==version_ && index<items_.size();
    }
    bool select(std::size_t index) {
        if (index>=items_.size()) return false;
        index_=index; ++serial_;
        return true;
    }
};
}
