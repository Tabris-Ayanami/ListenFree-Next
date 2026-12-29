//! 导航历史与视图切换消息（Phase B4d 自 bin library.rs 迁入）。
//!
//! `NavigationHistory` 是导航的回退/前进栈（最多 100 条，含重聚焦替换语义）；
//! `ViewSwitchMessage` 同时是切屏命令与历史条目，酷狗变体由 feature 门控。

use gpui::EventEmitter;
use std::collections::HashMap;

/// 导航历史 + 一个指出「当前是哪条」的光标。
#[derive(Debug)]
pub struct NavigationHistory {
    startup_view: ViewSwitchMessage,
    history: Vec<ViewSwitchMessage>,
    cursor: usize,
    filters: HashMap<ViewSwitchMessage, String>,
    filter_suggestions: HashMap<ViewSwitchMessage, Vec<String>>,
    filter_route_titles: HashMap<ViewSwitchMessage,String>,
}

impl NavigationHistory {
    pub fn new(startup_view: ViewSwitchMessage) -> Self {
        Self {
            startup_view,
            history: vec![startup_view],
            cursor: 0,
            filters: HashMap::new(),
            filter_suggestions: HashMap::new(),
            filter_route_titles: HashMap::new(),
        }
    }

    pub fn current(&self) -> ViewSwitchMessage {
        self.history[self.cursor]
    }

    // Original AppShell keeps filterText by route kind "detail/album",
    // but result suggestions/title are bound to the actual current album.
    fn filter_key(route:ViewSwitchMessage)->ViewSwitchMessage{
        match route{
            ViewSwitchMessage::Release(..)=>ViewSwitchMessage::Release(0,None),
            ViewSwitchMessage::Artist(..)=>ViewSwitchMessage::Artist(0),
            ViewSwitchMessage::Playlist(..)=>ViewSwitchMessage::Playlist(0),
            #[cfg(feature="online_sources")]
            ViewSwitchMessage::OnlineCollection(_,OnlineCollectionKind::Album)=>ViewSwitchMessage::Release(0,None),
            #[cfg(feature="online_sources")]
            ViewSwitchMessage::OnlineCollection(_,OnlineCollectionKind::Playlist)=>ViewSwitchMessage::Playlist(0),
            _=>route,
        }
    }
    fn filter_result_key(route:ViewSwitchMessage)->ViewSwitchMessage{
        match route{ViewSwitchMessage::Release(id,_)=>ViewSwitchMessage::Release(id,None),_=>route}
    }

    fn identity_bound_filter(route:ViewSwitchMessage)->bool{
        match route{
            ViewSwitchMessage::Release(..)|ViewSwitchMessage::Artist(..)|ViewSwitchMessage::Playlist(..)=>true,
            #[cfg(feature="online_sources")]
            ViewSwitchMessage::OnlineCollection(..)=>true,
            _=>false,
        }
    }

    /// Route-scoped local filter, independent from the global search palette.
    pub fn route_filter(&self, route: ViewSwitchMessage) -> &str {
        self.filters.get(&Self::filter_key(route)).map(String::as_str).unwrap_or("")
    }
    pub fn set_route_filter(&mut self, route: ViewSwitchMessage, text: &str) -> bool {
        let value = text.trim();
        if self.route_filter(route) == value {return false;}
        let key=Self::filter_key(route);
        self.filter_suggestions.retain(|scope,_|Self::filter_key(*scope)!=key);
        if value.is_empty(){self.filters.remove(&key);}else{self.filters.insert(key,value.to_owned());}
        true
    }
    /// Only a result associated with the exact current scoped query may
    /// publish suggestions; late library tasks cannot repopulate an old draft.
    pub fn set_route_suggestions(&mut self,route:ViewSwitchMessage,query:&str,rows:Vec<String>)->bool {
        if self.route_filter(route)!=query || query.is_empty(){return false;}
        if Self::identity_bound_filter(route)&&Self::filter_result_key(self.current())!=Self::filter_result_key(route){return false;}
        if self.route_suggestions(route)==rows.as_slice(){return false;}
        self.filter_suggestions.insert(Self::filter_result_key(route),rows.into_iter().take(8).collect());
        true
    }
    pub fn route_suggestions(&self,route:ViewSwitchMessage)->&[String]{
        self.filter_suggestions.get(&Self::filter_result_key(route)).map(Vec::as_slice).unwrap_or(&[])
    }
    pub fn route_title(&self,route:ViewSwitchMessage)->Option<&str>{
        self.filter_route_titles.get(&Self::filter_result_key(route)).map(String::as_str)
    }
    pub fn set_route_title(&mut self,route:ViewSwitchMessage,title:String)->bool {
        if Self::filter_result_key(self.current())!=Self::filter_result_key(route){return false;}
        if self.route_title(route)==Some(title.as_str()){return false;}
        let key=Self::filter_result_key(route);
        self.filter_route_titles.insert(key,title);
        true
    }
    fn prune_filter_results(&mut self) {
        let keys:std::collections::HashSet<_>=self.history.iter().map(|r|Self::filter_result_key(*r)).collect();
        self.filter_route_titles.retain(|k,_|keys.contains(k));
        self.filter_suggestions.retain(|k,_|!Self::identity_bound_filter(*k)||keys.contains(k));
    }

    pub fn can_go_back(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.cursor < self.history.len() - 1
    }

    /// 返回光标紧邻的前一条历史条目（如果存在）。
    pub fn previous(&self) -> Option<ViewSwitchMessage> {
        if self.cursor > 0 {
            Some(self.history[self.cursor - 1])
        } else {
            None
        }
    }

    pub fn go_back(&mut self) -> Option<ViewSwitchMessage> {
        if self.can_go_back() {
            self.cursor -= 1;
            Some(self.current())
        } else {
            None
        }
    }

    pub fn go_forward(&mut self) -> Option<ViewSwitchMessage> {
        if self.can_go_forward() {
            self.cursor += 1;
            Some(self.current())
        } else {
            None
        }
    }

    /// 导航到一个新视图。光标之后的所有历史条目都被丢弃，然后把新视图追加进去、
    /// 光标前进到它。历史最多保留 100 条。
    ///
    /// 导航到光标已经所在的那个页面是空操作。追加重复条目会让「后退」按钮
    /// 看起来像坏了：它仍然可点（光标不在起点），但按下去只是走到一个一模一样的
    /// 页面、什么都不会变。点侧栏里你当前就在的那一项是很平常的事，所以在这里
    /// 处理，而不是指望每个调用点先自己检查。
    ///
    /// 返回历史是否真的移动了。
    pub fn navigate(&mut self, message: ViewSwitchMessage) -> bool {
        if self.current() == message {
            return false;
        }

        // 在用户已经所在的页面内部重新聚焦——同一张专辑、另一首曲目——是替换
        // 当前条目而不是追加。追加会让后退又落到那张完全相同的专辑上，
        // 看起来就是个死按钮。
        if is_refocus_of(self.current(), message) {
            self.history[self.cursor] = message;
            return true;
        }

        // 丢掉全部前进历史。
        self.history.truncate(self.cursor + 1);

        // 通过逐出最旧的条目，把历史总量封顶在 100 条。
        if self.history.len() >= 100 {
            let remove_idx = self.eviction_index();
            self.history.remove(remove_idx);

            if remove_idx <= self.cursor {
                self.cursor = self.cursor.saturating_sub(1);
            }
        }

        self.history.push(message);
        self.cursor = self.history.len() - 1;
        self.prune_filter_results();
        true
    }

    fn eviction_index(&self) -> usize {
        let oldest_idx = 0;
        let most_recent_key_idx = self
            .history
            .iter()
            .rposition(ViewSwitchMessage::is_key_page);

        if most_recent_key_idx == Some(oldest_idx) && self.history.len() > 1 {
            1
        } else {
            oldest_idx
        }
    }

    /// 找到（光标之前）匹配谓词的最新一条历史条目。
    pub fn last_matching(
        &self,
        pred: impl Fn(&ViewSwitchMessage) -> bool,
    ) -> Option<ViewSwitchMessage> {
        self.history[..self.cursor]
            .iter()
            .rev()
            .find(|m| pred(m))
            .copied()
    }

    /// 移除不满足 `f` 的历史条目，同时调整光标：它若还活着就继续指向同一条，
    /// 否则退到最近的前一条幸存者。历史保证永不为空（回退到启动视图）。
    ///
    /// 用于移除已经失效的条目。
    pub fn retain<F>(&mut self, f: F)
    where
        F: Fn(&ViewSwitchMessage) -> bool,
    {
        // 数一下光标及其之前有多少条目会被移除。
        let removed_before_or_at_cursor = self.history[..=self.cursor]
            .iter()
            .filter(|v| !f(v))
            .count();

        self.history.retain(f);

        if self.history.is_empty() {
            self.history.push(self.startup_view);
            self.cursor = 0;
        } else {
            self.cursor = self
                .cursor
                .saturating_sub(removed_before_or_at_cursor)
                .min(self.history.len() - 1);
        }
        self.prune_filter_results();
    }
}

/// `next` 是否与 `current` 是同一个页面、只是打开了不同的目标：目前只指
/// 「同一张专辑的另一首曲目」。这种移动是页面内部重新聚焦，不是浏览历史上的一步。
fn is_refocus_of(current: ViewSwitchMessage, next: ViewSwitchMessage) -> bool {
    matches!(
        (current, next),
        (ViewSwitchMessage::Release(a, _), ViewSwitchMessage::Release(b, _)) if a == b
    )
}

impl Default for NavigationHistory {
    fn default() -> Self {
        Self::new(ViewSwitchMessage::Albums)
    }
}

impl EventEmitter<ViewSwitchMessage> for NavigationHistory {}

#[cfg(feature="online_sources")]
#[derive(Clone,Copy,Debug,Eq,PartialEq,Hash)]
pub enum OnlineCollectionKind { Album, Playlist }

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ViewSwitchMessage {
    Albums,
    Tracks,
    Artists,
    Files,
    MyLists,
    #[cfg(feature = "online_sources")]
    OnlineDiscover,
    #[cfg(feature = "online_sources")]
    Radio,
    #[cfg(feature = "online_sources")]
    OnlinePlaylists,
    #[cfg(feature = "online_sources")]
    OnlineSearch,
    #[cfg(feature = "online_sources")]
    OnlineCollection(u64,OnlineCollectionKind),
    /// 专辑 id、曲目 id
    Release(i64, Option<i64>),
    Artist(i64),
    Playlist(i64),
    /// 酷狗云歌单页（仅 kugou feature）
    #[cfg(feature = "kugou")]
    KugouPlaylists,
    /// 酷狗发现页：榜单 + 每日推荐（仅 kugou feature）
    #[cfg(feature = "kugou")]
    KugouRanks,
    Back,
    Forward,
    Refresh,
}

/// Keep the last selectable row above the expanded 80-DIP floating
/// player (14-DIP edge margin, four-DIP interaction gap). This is scrolling
/// content extent, never a reserved viewport strip. Collapsing the player
/// therefore does not reflow the list or move the current scroll anchor.
pub const FLOATING_ISLAND_SCROLL_CLEARANCE: f32 = 98.0;

impl ViewSwitchMessage {
    /// AppShell.qml contentLoader fills the full height under the floating
    /// player. Enable that composition only for pages with real scroll-tail
    /// clearance. The modal album detail and legacy file route retain their
    /// independent dock until their compact geometry can also expose every
    /// control. Mosaic is separately composed by its existing canvas host.
    pub fn draws_under_playback_island(&self) -> bool {
        match self {
            Self::Tracks | Self::Albums | Self::Artists | Self::MyLists |
            Self::Playlist(_) | Self::Artist(_) | Self::Release(_, _) => true,
            #[cfg(feature="online_sources")]
            Self::OnlineDiscover | Self::OnlineSearch | Self::OnlinePlaylists |
            Self::Radio | Self::OnlineCollection(..) => true,
            _ => false,
        }
    }
    pub fn is_detail_page(&self) -> bool {
        match self {
            ViewSwitchMessage::Release(_, _) | ViewSwitchMessage::Artist(_) => true,
            #[cfg(feature = "online_sources")]
            ViewSwitchMessage::OnlineCollection(..) => true,
            _ => false,
        }
    }

    pub fn is_key_page(&self) -> bool {
        !self.is_detail_page()
            && !matches!(
                self,
                ViewSwitchMessage::Back | ViewSwitchMessage::Forward | ViewSwitchMessage::Refresh
            )
    }
}

#[cfg(test)]
mod tests {
    // 刻意不写 `use super::*`：把本模块的 GPUI glob 再导入一次会让 `#[test]`
    // 的展开超过默认递归上限。
    use super::{NavigationHistory, ViewSwitchMessage};

    #[test]
    fn full_height_island_routes_are_explicit() {
        use ViewSwitchMessage::*;
        for route in [Tracks, Albums, Artists, MyLists, Playlist(7), Artist(3), Release(2, None)] {
            assert!(route.draws_under_playback_island(), "{route:?}");
        }
        for route in [Files, Back, Forward, Refresh] {
            assert!(!route.draws_under_playback_island(), "{route:?}");
        }
        #[cfg(feature="online_sources")]
        for route in [OnlineDiscover, OnlineSearch, OnlinePlaylists, Radio,
            OnlineCollection(9,super::OnlineCollectionKind::Playlist),
            OnlineCollection(8,super::OnlineCollectionKind::Album)] {
            assert!(route.draws_under_playback_island(), "{route:?}");
        }
    }

    fn history() -> NavigationHistory {
        NavigationHistory::new(ViewSwitchMessage::Albums)
    }

    /// 报告出来的症状，最小化版本：点你当前已经在的那个侧栏项，然后按后退。
    /// 那个重复条目过去会吞掉这一步，让按钮仍可点却只是走到一个一模一样的页面。
    #[test]
    fn re_navigating_to_the_current_page_does_not_grow_history() {
        let mut h = history();
        assert!(!h.navigate(ViewSwitchMessage::Albums));
        assert_eq!(h.history.len(), 1);
        assert!(!h.can_go_back(), "back must stay disabled after a no-op");
    }

    #[test]
    fn clicking_the_current_sidebar_item_keeps_back_meaningful() {
        let mut h = history();
        h.navigate(ViewSwitchMessage::Artists);
        // 用户已经在 Artists 上时再点一次 "Artists"。
        assert!(!h.navigate(ViewSwitchMessage::Artists));

        assert_eq!(h.go_back(), Some(ViewSwitchMessage::Albums));
        assert!(!h.can_go_back());
    }

    #[test]
    fn my_lists_has_distinct_history_and_route_filter() {
        let mut h = history();
        h.navigate(ViewSwitchMessage::MyLists);
        assert!(h.set_route_filter(ViewSwitchMessage::MyLists, "  Alpha  "));
        assert!(!h.set_route_filter(ViewSwitchMessage::MyLists, "Alpha"));
        h.navigate(ViewSwitchMessage::Playlist(9));
        assert_eq!(h.route_filter(ViewSwitchMessage::Playlist(9)), "");
        assert_eq!(h.go_back(), Some(ViewSwitchMessage::MyLists));
        assert_eq!(h.route_filter(h.current()), "Alpha");
        assert!(h.set_route_filter(h.current(), "  "));
        assert_eq!(h.route_filter(h.current()), "");
    }

    #[test]
    fn route_filter_suggestions_are_scoped_and_ignore_stale_results() {
        let mut h=history();
        let albums=ViewSwitchMessage::Albums;
        let tracks=ViewSwitchMessage::Tracks;
        assert!(h.set_route_filter(albums," Été "));
        assert!(h.set_route_suggestions(albums,"Été",vec!["Été Album".into()]));
        assert_eq!(h.route_suggestions(albums), &["Été Album"]);
        h.navigate(tracks);
        assert!(h.set_route_filter(tracks,"song"));
        assert!(h.set_route_suggestions(tracks,"song",vec!["Song".into()]));
        assert!(h.set_route_filter(tracks,"new"));
        assert!(!h.set_route_suggestions(tracks,"song",vec!["Stale Song".into()]));
        assert!(h.route_suggestions(tracks).is_empty());
        assert_eq!(h.go_back(),Some(albums));
        assert_eq!(h.route_filter(albums),"Été");
        assert_eq!(h.route_suggestions(albums),&["Été Album"]);
        assert!(h.set_route_filter(albums,""));
        assert!(h.route_suggestions(albums).is_empty());
    }

    #[test]
    fn navigation_records_one_entry_per_distinct_page() {
        let mut h = history();
        assert!(h.navigate(ViewSwitchMessage::Artists));
        assert!(h.navigate(ViewSwitchMessage::Tracks));
        assert_eq!(h.history.len(), 3);
        assert!(h.can_go_back());

        assert_eq!(h.go_back(), Some(ViewSwitchMessage::Artists));
        assert_eq!(h.go_back(), Some(ViewSwitchMessage::Albums));
        assert!(!h.can_go_back());
        assert_eq!(h.go_back(), None);
    }

    /// 另一张专辑是真实的一步；同一张专辑的另一首曲目是重新聚焦、替换该条目；
    /// 完全相同的消息则是普通空操作。
    #[test]
    fn detail_pages_compare_by_their_payload() {
        let mut h = history();
        assert!(h.navigate(ViewSwitchMessage::Release(1, None)));
        assert!(h.navigate(ViewSwitchMessage::Release(1, Some(7))));
        assert_eq!(h.history.len(), 2, "same album re-focus replaces the entry");
        assert!(!h.navigate(ViewSwitchMessage::Release(1, Some(7))));

        assert!(h.navigate(ViewSwitchMessage::Release(2, None)));
        assert_eq!(h.history.len(), 3);
    }

    /// 「后退没反应」的第二种报告形态：跳到你正在看的那张专辑里的一首曲目
    /// （比如从搜索里）过去会追加一步，于是后退又落到同一张专辑。
    #[test]
    fn refocusing_within_an_album_leaves_back_a_real_step() {
        let mut h = history();
        h.navigate(ViewSwitchMessage::Release(1, None));
        h.navigate(ViewSwitchMessage::Release(1, Some(7)));

        assert_eq!(h.go_back(), Some(ViewSwitchMessage::Albums));
        assert!(!h.can_go_back());
    }

    #[test]
    fn navigating_away_drops_the_forward_branch() {
        let mut h = history();
        h.navigate(ViewSwitchMessage::Artists);
        h.navigate(ViewSwitchMessage::Tracks);
        h.go_back();
        assert!(h.can_go_forward());
        assert_eq!(h.go_forward(), Some(ViewSwitchMessage::Tracks));

        h.go_back();
        h.navigate(ViewSwitchMessage::Files);
        assert!(
            !h.can_go_forward(),
            "the Tracks branch must be gone after a new navigation"
        );
    }

    /// 删除歌单时使用：它的条目离开历史，光标落在最近的前一条幸存者上。
    #[test]
    fn retain_keeps_the_cursor_on_a_surviving_entry() {
        let mut h = history();
        h.navigate(ViewSwitchMessage::Playlist(1));
        h.navigate(ViewSwitchMessage::Playlist(2));

        h.retain(|v| *v != ViewSwitchMessage::Playlist(2));
        assert_eq!(h.current(), ViewSwitchMessage::Playlist(1));

        // 全部移除时回退到启动视图。
        h.retain(|v| *v != ViewSwitchMessage::Playlist(1));
        assert_eq!(h.current(), ViewSwitchMessage::Albums);
        assert_eq!(h.history.len(), 1);
        assert!(!h.can_go_back());
    }

    /// 上限绝不可能逐出用户当前站立的那一条。
    #[test]
    fn history_cap_keeps_the_current_entry() {
        let mut h = history();
        for id in 0..150i64 {
            h.navigate(ViewSwitchMessage::Playlist(id));
        }
        assert!(h.can_go_back(), "the current entry must survive eviction");
        assert_eq!(h.current(), ViewSwitchMessage::Playlist(149));

        let mut seen = Vec::new();
        while let Some(msg) = h.go_back() {
            seen.push(msg);
        }
        assert!(seen.contains(&ViewSwitchMessage::Playlist(148)));
        assert!(
            !seen.contains(&ViewSwitchMessage::Playlist(0)),
            "the oldest entries are the ones evicted: {} entries kept",
            seen.len()
        );
    }
    #[test]
    fn album_detail_filter_shared_by_route_but_titles_and_suggestions_are_identity_bound(){
        let mut h=NavigationHistory::new(ViewSwitchMessage::Albums);
        let a=ViewSwitchMessage::Release(8,None);
        let b=ViewSwitchMessage::Release(9,None);
        assert!(h.navigate(a));
        assert!(h.set_route_filter(a," Title Artist "));
        assert!(h.set_route_title(a,"Album A".into()));
        assert!(h.set_route_suggestions(a,"Title Artist",vec!["Song A".into()]));
        assert!(h.navigate(ViewSwitchMessage::Release(8,Some(40))));
        assert_eq!(h.route_filter(h.current()),"Title Artist");
        assert_eq!(h.route_title(h.current()),Some("Album A"));
        assert_eq!(h.route_suggestions(h.current()),&["Song A".to_owned()]);
        assert!(h.navigate(b));
        assert_eq!(h.route_filter(b),"Title Artist");
        assert!(h.route_suggestions(b).is_empty());
        assert!(!h.set_route_suggestions(a,"Title Artist",vec!["late".into()]));
        assert!(h.set_route_filter(b," other "));
        assert!(h.route_suggestions(a).is_empty());
        assert_eq!(h.go_back(),Some(ViewSwitchMessage::Release(8,Some(40))));
        assert_eq!(h.route_filter(a),"other");
    }

    #[test]
    fn playlist_detail_query_shared_but_suggestions_and_title_are_entry_bound(){
        let mut h=NavigationHistory::new(ViewSwitchMessage::MyLists);
        let a=ViewSwitchMessage::Playlist(1);let b=ViewSwitchMessage::Playlist(2);
        h.navigate(a);assert!(h.set_route_filter(a," Song "));
        assert!(h.set_route_title(a,"One".into()));
        assert!(h.set_route_suggestions(a,"Song",vec!["Song A".into()]));
        h.navigate(b);assert_eq!(h.route_filter(b),"Song");
        assert!(h.route_suggestions(b).is_empty());
        assert!(!h.set_route_suggestions(a,"Song",vec!["Stale".into()]));
        assert!(!h.set_route_title(a,"wrong".into()));
        assert!(h.set_route_filter(b,"new"));
        assert!(h.route_suggestions(a).is_empty());
        assert_eq!(h.go_back(),Some(a));assert_eq!(h.route_filter(a),"new");
        assert_eq!(h.route_title(a),Some("One"));
    }
    #[cfg(feature="online_sources")]
    #[test]
    fn online_collection_filter_uses_the_original_album_or_playlist_scope(){
        use super::OnlineCollectionKind::*;
        let mut h=NavigationHistory::new(ViewSwitchMessage::MyLists);
        let local=ViewSwitchMessage::Playlist(5);let remote=ViewSwitchMessage::OnlineCollection(5,Playlist);
        let album=ViewSwitchMessage::OnlineCollection(6,Album);
        h.navigate(local);h.set_route_filter(local,"local");
        h.navigate(remote);assert_eq!(h.route_filter(remote),"local");
        assert!(h.set_route_suggestions(remote,"local",vec!["Remote".into()]));
        h.navigate(album);assert_eq!(h.route_filter(album),"");
        h.set_route_filter(album,"album");
        assert_eq!(h.route_filter(ViewSwitchMessage::Release(7,None)),"album");
        assert_eq!(h.route_filter(local),"local");
        assert!(!h.set_route_suggestions(remote,"local",vec!["Late".into()]));
        assert!(h.set_route_title(album,"Album title".into()));
        h.navigate(local);h.set_route_filter(local,"new");
        assert!(h.route_suggestions(remote).is_empty());
    }
}
