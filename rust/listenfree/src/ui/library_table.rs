use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

use chrono::{DateTime, NaiveDate, Utc};
use cntp_i18n::{Date, I18N_MANAGER, StringModifier, tr};
use futures::future::BoxFuture;
use gpui::{AnyElement, App, SharedString, Window};
use indexmap::IndexMap;
use rustc_hash::{FxBuildHasher, FxHashMap};
use std::rc::Rc;

use crate::ui::storage::TableSettings;
use crate::ui::{
    availability::is_online_path,
    components::{
        drag_drop::{AlbumDragData, TrackDragData},
        managed_image::ManagedImageKey,
        table::table_data::{
            Column, ContextMenuBuilder, FixedGridLayout, GridContext, SongActionLabels,
            SongNavAction, SongRowDisplay, SongRowLayoutMetrics, TableData, TableDragData,
            TableSort,
        },
    },
    library::album_view::listenfree_album_tile::{
        AlbumTileActions, AlbumTileItem, listenfree_album_tile,
    },
    library::artist_view::listenfree_grid_geometry as artwork_layout,
    library::context_menus::{
        AlbumContextMenuContext, TrackContextMenuContext, album_menu_for_table_shared,
        play_album_next, play_track_next, track_menu_for_table_shared,
    },
    library_access::LibraryAccess,
    models::{CurrentTrack, Models, cached_album},
    util::format_duration,
};

#[path = "library/listenfree_song_layout.rs"]
pub(crate) mod listenfree_song_layout;
use meliora_core::sync::{RecoveredMutex, RecoveredRwLock};
use meliora_library::db::{self, AlbumSortMethod, ArtistSortMethod, TrackSortMethod};
use meliora_library::types::{
    Album, ArtistWithCounts, DATE_PRECISION_FULL_DATE, DATE_PRECISION_YEAR,
    DATE_PRECISION_YEAR_MONTH, DBString, Track,
};

/// 把旧版以本地化显示名为键的表格设置迁移到稳定键（`get_table_key` /
/// `Column::ident`）。显示名随界面语言漂移，用它做键曾让切换语言后三张表的
/// 列宽/列序静默重置。列内键按「稳定键直认，否则当前 locale 显示名反查」
/// 解析，解析不了的条目丢弃；表键对不上任何已知表的条目原样保留。跨语言
/// 保存的遗留条目（存时 locale ≠ 载时 locale）解析后按「稳定键条目优先」
/// 落地——遗留条目只在表键未被稳定键条目占据时写入；否则两条各写一次的
/// 胜者由 HashMap 迭代序随机决定（约 50% 概率陈旧快照覆盖用户当前设置）。
pub fn migrate_legacy_table_settings(settings: &mut HashMap<String, TableSettings>) {
    for (key, mut entry) in std::mem::take(settings) {
        let table_key = migrate_legacy_table_entry::<Album, AlbumColumn>(&key, &mut entry)
            .or_else(|| migrate_legacy_table_entry::<Track, TrackColumn>(&key, &mut entry))
            .or_else(|| {
                migrate_legacy_table_entry::<ArtistWithCounts, ArtistColumn>(&key, &mut entry)
            });

        match table_key {
            Some(table_key) => {
                // 遗留条目（key ≠ 稳定键）不覆盖已落地的稳定键条目。此前版本
                // 的遗留条目不清出也不会被覆盖剔除——persist_settings 只
                // insert 不 remove，"随保存时的整表写回自然清出"与实现不符。
                if key == table_key || !settings.contains_key(table_key) {
                    settings.insert(table_key.to_owned(), entry);
                }
            }
            None => {
                settings.insert(key, entry);
            }
        }
    }
}

/// 单表迁移：表键（稳定键或当前 locale 显示名）对上号才处理，已是稳定键的
/// 条目经 ident 直认后原样重建（幂等）。
fn migrate_legacy_table_entry<T, C>(key: &str, entry: &mut TableSettings) -> Option<&'static str>
where
    T: TableData<C>,
    C: Column,
{
    let table_key = T::get_table_key();
    if key != table_key && &*T::get_table_name() != key {
        return None;
    }

    let resolve = |name: &str| -> Option<String> {
        C::from_ident(name)
            .map(|column| column.ident().to_owned())
            .or_else(|| {
                T::default_columns()
                    .keys()
                    .copied()
                    .find(|column| column.get_column_name() == name)
                    .map(|column| column.ident().to_owned())
            })
    };

    let column_widths = entry
        .column_widths
        .iter()
        .filter_map(|(name, width)| resolve(name).map(|ident| (ident, *width)))
        .collect::<HashMap<String, f32>>();
    let column_order = entry
        .column_order
        .iter()
        .filter_map(|name| resolve(name))
        .collect::<Vec<String>>();

    *entry = TableSettings {
        column_widths,
        column_order,
        ..std::mem::take(entry)
    };

    Some(table_key)
}

fn parse_album_release_date(release_date: &DBString) -> Option<DateTime<Utc>> {
    let date = NaiveDate::parse_from_str(release_date.0.as_ref(), "%Y-%m-%d").ok()?;
    Some(DateTime::from_naive_utc_and_offset(
        date.and_hms_opt(0, 0, 0)?,
        Utc,
    ))
}

fn album_release_date_format(precision: i32) -> Option<(&'static str, &'static str)> {
    match precision {
        DATE_PRECISION_YEAR => Some(("Y", "medium")),
        DATE_PRECISION_YEAR_MONTH => Some(("YM", "medium")),
        DATE_PRECISION_FULL_DATE => Some(("YMD", "medium")),
        _ => None,
    }
}

fn format_album_release_date_with(
    release_date: Option<&DBString>,
    format: &'static str,
    length: &'static str,
) -> Option<SharedString> {
    let release_date = parse_album_release_date(release_date?)?;
    let format_var = (None, format);
    let length_var = (Some("length"), length);
    let variables = [&format_var, &length_var];
    let locale = &I18N_MANAGER.read_recovered().locale;
    Some(Date.transform(locale, &release_date, &variables).into())
}

fn format_album_release_date(
    release_date: Option<&DBString>,
    date_precision: Option<i32>,
) -> Option<SharedString> {
    let (format, length) = album_release_date_format(date_precision?)?;
    format_album_release_date_with(release_date, format, length)
}

/// 单行预取缓存的容量上界（简单 FIFO，不引 LRU 依赖）：两个完整的 ±256 行预取
/// 窗口再留些余量。
const ROW_CACHE_CAPACITY: usize = 1024;

/// 所有表格类型共用的行预取缓存：超出 keep-around 区带之后，每个新构建的行都靠
/// `TableData::get_row` 自我解析，而那是每行一次 UI 线程 `RUNTIME.block_on` 打库
/// （`cx.get_track_by_id` 一类）。表格组件在窗口移动时于异步运行时上批量预取
/// 可见窗口 ± 256 行进该类型的缓存；`get_row` 先读缓存，只有未命中才回落到阻塞路径。
///
/// `generation` 用来让已在途的预取任务失效：`clear_row_cache` 在每次表格重载
/// （排序变更、扫描完成）时都会跑并递增它，因此重载之前启动的任务永远无法把扫描前的
/// 旧行写回。
struct RowCache<Id, Row> {
    generation: u64,
    order: VecDeque<Id>,
    rows: FxHashMap<Id, Arc<Row>>,
}

impl<Id: Eq + std::hash::Hash, Row> RowCache<Id, Row> {
    fn empty() -> Self {
        Self {
            generation: 0,
            order: VecDeque::new(),
            rows: FxHashMap::default(),
        }
    }
}

/// 命中缓存的行查询；`Mutex` 临界区极短，符合教条 §18。
fn cached_row<Id: Eq + std::hash::Hash, Row>(
    cache: &Mutex<RowCache<Id, Row>>,
    id: Id,
) -> Option<Arc<Row>> {
    cache.lock_recovered().rows.get(&id).cloned()
}

/// FIFO 有界插入；缓存若在预取途中被清空（代际过期）返回 false，
/// 据此告诉预取任务提前停止。
fn insert_cached_row<Id: Eq + std::hash::Hash + Clone, Row>(
    cache: &Mutex<RowCache<Id, Row>>,
    id: Id,
    row: Arc<Row>,
    generation: u64,
) -> bool {
    let mut cache = cache.lock_recovered();
    if cache.generation != generation {
        return false;
    }

    if cache.rows.contains_key(&id) {
        return true;
    }

    if cache.order.len() >= ROW_CACHE_CAPACITY
        && let Some(oldest) = cache.order.pop_front()
    {
        cache.rows.remove(&oldest);
    }
    cache.order.push_back(id.clone());
    cache.rows.insert(id, row);
    true
}

/// 清空行缓存内容并让已在途的预取任务失效。
fn clear_row_cache<Id, Row>(cache: &Mutex<RowCache<Id, Row>>) {
    let mut cache = cache.lock_recovered();
    cache.rows.clear();
    cache.order.clear();
    cache.generation = cache.generation.wrapping_add(1);
}

/// 代际快照，在预取循环开始前读一次，好让每次插入能察觉途中的清空。
fn row_cache_generation<Id, Row>(cache: &Mutex<RowCache<Id, Row>>) -> u64 {
    cache.lock_recovered().generation
}

fn track_row_cache() -> &'static Mutex<RowCache<i64, Track>> {
    static CACHE: OnceLock<Mutex<RowCache<i64, Track>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(RowCache::empty()))
}

fn album_row_cache() -> &'static Mutex<RowCache<i64, Album>> {
    static CACHE: OnceLock<Mutex<RowCache<i64, Album>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(RowCache::empty()))
}

fn artist_row_cache() -> &'static Mutex<RowCache<i64, ArtistWithCounts>> {
    static CACHE: OnceLock<Mutex<RowCache<i64, ArtistWithCounts>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(RowCache::empty()))
}

/// 行预取分块的绑定变量数上限：留在 SQLite 变量上限（旧版构建 999）之下，
/// 同 db.rs 的 `PLAYLIST_IN_CHUNK` 先例。
const ROW_PREFETCH_IN_CHUNK: usize = 900;

/// 分块预取的行契约：SELECT 前缀与主键读取由各类型自带，与 queries/ 下
/// 对应单行查询互引防漂移。
trait PrefetchRow: for<'r> sqlx::FromRow<'r, sqlx::sqlite::SqliteRow> {
    /// `SELECT … FROM <table>`（不含 WHERE），列集逐列对齐 queries/ 下对应
    /// 单行查询的 SELECT，单侧改动即漂移。
    const CHUNK_SQL_PREFIX: &'static str;
    /// WHERE 子句里的 id 列（带表别名时含限定）。
    const ID_COLUMN: &'static str;
    /// 分块查询失败日志用的表标签。
    const LOG_LABEL: &'static str;

    /// IN 查询的返回顺序与请求顺序无关，主键必须取自行本身。
    fn row_id(&self) -> i64;
}

impl PrefetchRow for Album {
    // 列集逐列对齐 queries/library/find_album_metadata_by_id.sql 的 SELECT
    const CHUNK_SQL_PREFIX: &'static str = "SELECT id, title, title_sortable, \
        NULLIF(artist_display_override, '') AS artist_display_override, release_date, \
        date_precision, created_at, label, catalog_number, isrc, vinyl_numbering FROM album";
    const ID_COLUMN: &'static str = "id";
    const LOG_LABEL: &'static str = "album";

    fn row_id(&self) -> i64 {
        self.id
    }
}

impl PrefetchRow for Track {
    // 列集逐列对齐 queries/library/find_track_by_id.sql 的 SELECT
    const CHUNK_SQL_PREFIX: &'static str = "SELECT id, title, album_id, track_number, \
        disc_number, duration, location, artist_names, disc_subtitle FROM track";
    const ID_COLUMN: &'static str = "id";
    const LOG_LABEL: &'static str = "track";

    fn row_id(&self) -> i64 {
        self.id
    }
}

impl PrefetchRow for ArtistWithCounts {
    // 列集逐列对齐 queries/library/find_artist_with_counts_by_id.sql 的 SELECT
    const CHUNK_SQL_PREFIX: &'static str = "SELECT a.id, a.name, \
        (SELECT COUNT(*) FROM album_artist aa WHERE aa.artist_id = a.id) AS album_count, \
        (SELECT COUNT(*) FROM track t \
        JOIN album_artist aa ON t.album_id = aa.album_id \
        WHERE aa.artist_id = a.id) \
        + (SELECT COUNT(*) FROM track_artist ta WHERE ta.artist_id = a.id) AS track_count \
        FROM artist a";
    const ID_COLUMN: &'static str = "a.id";
    const LOG_LABEL: &'static str = "artist";

    fn row_id(&self) -> i64 {
        self.id
    }
}

/// 三类表格共用的行预取主体：剔除缓存已持有的 id（重叠窗口保持廉价）后，
/// 剩余 id 按 ≤`ROW_PREFETCH_IN_CHUNK` 个绑定变量分块，每块一条
/// `… WHERE id IN (…)` 整行取回——替代逐行串行 await（pool 仅 3 连接，
/// 快速滚动时排空慢，未命中行还会退化成 UI 线程逐行 `block_on`）。
/// 代际不符（预取途中 `clear_row_cache`）即中止，过期行绝不回写。
// `Send + Unpin`：fetch_all 对查询输出类型的固有要求，BoxFuture<'static, ()>
// 调用点的 future Send 也依赖它（三个行类型均为纯数据结构，自动满足）。
async fn prefetch_rows_chunked<Row: PrefetchRow + Send + Unpin>(
    cache: &'static Mutex<RowCache<i64, Row>>,
    pool: sqlx::SqlitePool,
    ids: Vec<i64>,
) {
    let mut pending = ids;
    // 一次临界区同时完成"过滤已缓存 id + 快照代际"：逐 id 调 cached_row 是
    // O(n) 次锁获取（快速滚动时 n 达数百）。std Mutex 不可重入，guard 内
    // 不能调用 cached_row / row_cache_generation，判定就地内联。
    let generation = {
        let cache = cache.lock_recovered();
        pending.retain(|id| !cache.rows.contains_key(id));
        cache.generation
    };

    for chunk in pending.chunks(ROW_PREFETCH_IN_CHUNK) {
        // 每块之间校验代际：缓存已被清空（重载）则不再发过期查询
        if row_cache_generation(cache) != generation {
            return;
        }

        // 内联动态 SQL 先例：db.rs playlist_contains_all_tracks
        let sql = format!(
            "{} WHERE {} IN ({})",
            Row::CHUNK_SQL_PREFIX,
            Row::ID_COLUMN,
            db::in_placeholders(chunk.len())
        );
        let mut query = sqlx::query_as::<_, Row>(sqlx::AssertSqlSafe(sql));
        for &id in chunk {
            query = query.bind(id);
        }

        match query.fetch_all(&pool).await {
            Ok(rows) => {
                for row in rows {
                    if !insert_cached_row(cache, row.row_id(), Arc::new(row), generation) {
                        // 查询期间缓存被清空（重载）：停止回写过期行
                        return;
                    }
                }
            }
            Err(err) => {
                tracing::debug!(
                    table = Row::LOG_LABEL,
                    count = chunk.len(),
                    error = %err,
                    "row prefetch chunk failed"
                );
            }
        }
    }
}

/// 三个行缓存实现共用的 `prefetch_rows` 尾巴：空 id 集合直接不 spawn（返回
/// `None`），否则把分块预取装箱成 `'static` future。id 映射仍留在各站点，
/// 因为三种 Identifier 的换算方式不同。
/// `Sync`：装箱成 `BoxFuture`（Send 约束）时，捕获的 `&'static Mutex<RowCache<…>>`
/// 必须可跨线程共享。具体行类型在三个站点上都满足，泛型化后必须显式写出。
fn prefetch_ids<Row: PrefetchRow + Send + Sync + Unpin>(
    cache: &'static Mutex<RowCache<i64, Row>>,
    pool: sqlx::SqlitePool,
    ids: Vec<i64>,
) -> Option<BoxFuture<'static, ()>> {
    if ids.is_empty() {
        return None;
    }

    Some(Box::pin(prefetch_rows_chunked(cache, pool, ids)))
}

/// 按显示顺序给出的各列默认宽度（逻辑像素），供下面的 `default_columns`
/// 实现共用。
fn default_column_widths<C>(
    widths: impl IntoIterator<Item = (C, f32)>,
) -> IndexMap<C, f32, FxBuildHasher>
where
    C: std::hash::Hash + Eq,
{
    let mut columns: IndexMap<C, f32, FxBuildHasher> = IndexMap::with_hasher(FxBuildHasher);
    columns.extend(widths);
    columns
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum AlbumColumn {
    Title,
    Artist,
    Date,
    Label,
    CatalogNumber,
}

impl Column for AlbumColumn {
    fn get_column_name(&self) -> SharedString {
        match self {
            AlbumColumn::Title => tr!("COLUMN_TITLE", "Title").into(),
            AlbumColumn::Artist => tr!("COLUMN_ARTIST", "Artist").into(),
            AlbumColumn::Date => tr!("COLUMN_DATE", "Date").into(),
            AlbumColumn::Label => tr!("COLUMN_LABEL", "Label").into(),
            AlbumColumn::CatalogNumber => tr!("COLUMN_CATALOG_NUMBER", "Catalog Number").into(),
        }
    }

    fn ident(&self) -> &'static str {
        match self {
            AlbumColumn::Title => "title",
            AlbumColumn::Artist => "artist",
            AlbumColumn::Date => "date",
            AlbumColumn::Label => "label",
            AlbumColumn::CatalogNumber => "catalog_number",
        }
    }

    fn from_ident(ident: &str) -> Option<Self> {
        Some(match ident {
            "title" => AlbumColumn::Title,
            "artist" => AlbumColumn::Artist,
            "date" => AlbumColumn::Date,
            "label" => AlbumColumn::Label,
            "catalog_number" => AlbumColumn::CatalogNumber,
            _ => return None,
        })
    }

    fn is_hideable(&self) -> bool {
        !matches!(self, AlbumColumn::Title)
    }

    fn all_columns() -> &'static [Self] {
        &[
            AlbumColumn::Title,
            AlbumColumn::Artist,
            AlbumColumn::Date,
            AlbumColumn::Label,
            AlbumColumn::CatalogNumber,
        ]
    }
}

impl TableData<AlbumColumn> for Album {
    type Identifier = (u32, String);
    type ContextMenuContext = AlbumContextMenuContext;

    fn get_table_name() -> SharedString {
        tr!("TABLE_ALBUMS", "Albums").into()
    }

    fn get_table_key() -> &'static str {
        "albums"
    }
    fn route_filter_scope()->Option<meliora_ui_core::navigation::ViewSwitchMessage>{Some(meliora_ui_core::navigation::ViewSwitchMessage::Albums)}
    fn route_filter_id(id:&Self::Identifier)->Option<i64>{Some(i64::from(id.0))}
    fn load_route_filter_index(pool:sqlx::SqlitePool)->Option<BoxFuture<'static,anyhow::Result<meliora_ui_core::route_filter::RouteFilterIndex>>>{
        Some(Box::pin(async move{
            use meliora_ui_core::route_filter::{FilterText,RouteFilterIndex};
            let rows=db::list_route_filter_albums(&pool).await?;
            Ok(tokio::task::spawn_blocking(move||RouteFilterIndex::new(rows.into_iter().map(|(id,title)|(id,FilterText::new(title,[]))))).await?)
        }))
    }


    fn get_rows(
        pool: sqlx::SqlitePool,
        sort: Option<TableSort<AlbumColumn>>,
    ) -> BoxFuture<'static, anyhow::Result<Vec<Self::Identifier>>> {
        let sort_method = match sort {
            Some(TableSort { column, ascending }) => match (column, ascending) {
                (AlbumColumn::Title, true) => AlbumSortMethod::TitleAsc,
                (AlbumColumn::Title, false) => AlbumSortMethod::TitleDesc,
                (AlbumColumn::Artist, true) => AlbumSortMethod::ArtistAsc,
                (AlbumColumn::Artist, false) => AlbumSortMethod::ArtistDesc,
                (AlbumColumn::Date, true) => AlbumSortMethod::ReleaseAsc,
                (AlbumColumn::Date, false) => AlbumSortMethod::ReleaseDesc,
                (AlbumColumn::Label, true) => AlbumSortMethod::LabelAsc,
                (AlbumColumn::Label, false) => AlbumSortMethod::LabelDesc,
                (AlbumColumn::CatalogNumber, true) => AlbumSortMethod::CatalogAsc,
                (AlbumColumn::CatalogNumber, false) => AlbumSortMethod::CatalogDesc,
            },
            None => AlbumSortMethod::ArtistAsc,
        };

        Box::pin(async move { Ok(db::list_albums(&pool, sort_method).await?) })
    }

    fn get_row(cx: &mut gpui::App, id: Self::Identifier) -> anyhow::Result<Option<Arc<Self>>> {
        // 先查预取缓存：命中就绕开下面那次 UI 线程 `block_on`
        // （滚出 keep-around 区带后，每个新建行都要付一次）
        if let Some(album) = cached_row(album_row_cache(), id.0 as i64) {
            return Ok(Some(album));
        }

        Ok(cx.get_album_by_id(id.0 as i64).ok())
    }

    fn prefetch_rows(
        pool: sqlx::SqlitePool,
        ids: &[Self::Identifier],
    ) -> Option<BoxFuture<'static, ()>> {
        prefetch_ids(
            album_row_cache(),
            pool,
            ids.iter().map(|id| id.0 as i64).collect(),
        )
    }

    fn clear_row_cache() {
        clear_row_cache(album_row_cache());
    }

    fn get_column(&self, _cx: &mut App, column: AlbumColumn) -> Option<SharedString> {
        match column {
            AlbumColumn::Title => Some(self.title.0.clone()),
            AlbumColumn::Artist => self.artist_display_override.as_ref().map(|v| v.0.clone()),
            AlbumColumn::Date => {
                format_album_release_date(self.release_date.as_ref(), self.date_precision)
            }
            AlbumColumn::Label => self.label.as_ref().map(|v| v.0.clone()),
            AlbumColumn::CatalogNumber => self.catalog_number.as_ref().map(|v| v.0.clone()),
        }
    }

    fn get_image_path(&self) -> Option<SharedString> {
        Some(format!("!db://album/{}/thumb", self.id).into())
    }

    fn get_full_image_key(&self) -> Option<ManagedImageKey> {
        Some(ManagedImageKey::Album(self.id))
    }

    fn has_images() -> bool {
        true
    }

    fn column_monospace(_column: AlbumColumn) -> bool {
        false
    }

    fn get_element_id(&self) -> impl Into<gpui::ElementId> {
        ("album", self.id as u32)
    }

    fn get_table_id(&self) -> Self::Identifier {
        (self.id as u32, self.title.0.clone().into())
    }

    fn default_columns() -> IndexMap<AlbumColumn, f32, FxBuildHasher> {
        default_column_widths([
            (AlbumColumn::Title, 300.0),
            (AlbumColumn::Artist, 200.0),
            (AlbumColumn::Date, 125.0),
            (AlbumColumn::Label, 150.0),
            // 这个宽度看着奇怪，是因为图片列占 47.0
            (AlbumColumn::CatalogNumber, 178.0),
        ])
    }

    fn get_drag_data(&self) -> Option<TableDragData> {
        Some(TableDragData::Album(AlbumDragData::new(
            self.id,
            self.title.0.clone(),
        )))
    }

    fn get_context_menu(
        &self,
        _window: &mut gpui::Window,
        _cx: &mut App,
        context: &Self::ContextMenuContext,
        _grid_context: GridContext,
        _is_available: bool,
    ) -> Option<ContextMenuBuilder> {
        Some(album_menu_for_table_shared(Arc::new(self.clone()), context))
    }

    fn get_context_menu_shared(
        row: &Arc<Self>,
        _window: &mut gpui::Window,
        _cx: &mut App,
        context: &Self::ContextMenuContext,
        _grid_context: GridContext,
        _is_available: bool,
    ) -> Option<ContextMenuBuilder> {
        // 行以引用计数的形式进入 builder；深度克隆只在菜单真正打开时才发生
        Some(album_menu_for_table_shared(row.clone(), context))
    }

    fn handle_middle_mouse(
        &self,
        _window: &mut gpui::Window,
        cx: &mut App,
        _grid_context: GridContext,
    ) {
        play_album_next(cx, self);
    }

    fn supports_grid_view() -> bool {
        true
    }

    fn fixed_grid_layout() -> Option<FixedGridLayout> {
        Some(FixedGridLayout {
            min_cell_width: artwork_layout::CELL_MIN_WIDTH,
            cell_height: artwork_layout::CELL_HEIGHT,
            horizontal_margin: artwork_layout::GRID_X,
            bottom_margin: artwork_layout::GRID_BOTTOM_MARGIN,
        })
    }

    fn render_fixed_grid_item(
        row: &Arc<Self>,
        on_select: Option<crate::ui::components::table::OnSelectHandler<Self, AlbumColumn>>,
        context_menu: Option<ContextMenuBuilder>,
        drag_data: Option<TableDragData>,
        is_available: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let on_activate = if is_available {
            on_select.map(|select| {
                let id = row.get_table_id();
                Rc::new(move |cx: &mut App, _album_id: i64| select(cx, &id))
                    as crate::ui::library::album_view::listenfree_album_tile::AlbumActivateHandler
            })
        } else {
            None
        };
        let album = row.clone();
        let on_middle_click = Rc::new(move |_: &mut Window, cx: &mut App, _: i64| {
            play_album_next(cx, &album);
        });
        let theme = meliora_ui_core::canvas_background::theme(cx).clone();
        Some(listenfree_album_tile(
            AlbumTileItem {
                album_id: row.id,
                title: Some(row.title.0.clone()),
                artist: row.artist_display_override.as_ref().map(|v| v.0.clone()),
                request_artwork: true,
            },
            AlbumTileActions {
                on_activate,
                on_middle_click: Some(on_middle_click),
                context_menu,
                drag_data,
                unavailable: !is_available,
            },
            &theme,
            window,
            cx,
        ))
    }

    fn get_grid_content(&self, _cx: &mut App) -> Option<(SharedString, Option<SharedString>)> {
        let title = self.title.0.clone();
        let artist = self.artist_display_override.as_ref().map(|v| v.0.clone());
        Some((title, artist))
    }

    fn get_grid_content_for(
        &self,
        _cx: &mut App,
        context: GridContext,
    ) -> Option<(SharedString, Option<SharedString>)> {
        let title = self.title.0.clone();

        let artist_part: Option<String> = match context {
            GridContext::Table => self
                .artist_display_override
                .as_ref()
                .map(|v| v.0.to_string()),
            GridContext::Standalone => None,
        };

        let secondary = match artist_part {
            Some(artist) => {
                format_album_release_date_with(self.release_date.as_ref(), "Y", "medium")
                    .map(|year| format!("{artist} • {year}").into())
                    .or(Some(SharedString::from(artist)))
            }
            None => format_album_release_date(self.release_date.as_ref(), self.date_precision),
        };

        Some((title, secondary))
    }

    fn is_available(&self, cx: &mut App) -> bool {
        // 缓存的可用性快照（启动与扫描完成时各自重载一次）：先前每行一次
        // `block_on` 查询加每曲目一次 stat，会让每次滚动的行构建都卡住
        cx.global::<Models>()
            .available_albums
            .read(cx)
            .as_ref()
            .is_some_and(|set| set.contains(&self.id))
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum TrackColumn {
    TrackNumber,
    Title,
    Album,
    Artist,
    Length,
}

impl Column for TrackColumn {
    fn get_column_name(&self) -> SharedString {
        match self {
            TrackColumn::TrackNumber => tr!("TRACK_NUMBER", "#").into(),
            TrackColumn::Title => tr!("COLUMN_TITLE").into(),
            TrackColumn::Album => tr!("COLUMN_ALBUM", "Album").into(),
            TrackColumn::Artist => tr!("COLUMN_ARTIST").into(),
            TrackColumn::Length => tr!("COLUMN_LENGTH", "Length").into(),
        }
    }

    fn ident(&self) -> &'static str {
        match self {
            TrackColumn::TrackNumber => "track_number",
            TrackColumn::Title => "title",
            TrackColumn::Album => "album",
            TrackColumn::Artist => "artist",
            TrackColumn::Length => "length",
        }
    }

    fn from_ident(ident: &str) -> Option<Self> {
        Some(match ident {
            "track_number" => TrackColumn::TrackNumber,
            "title" => TrackColumn::Title,
            "album" => TrackColumn::Album,
            "artist" => TrackColumn::Artist,
            "length" => TrackColumn::Length,
            _ => return None,
        })
    }

    fn is_hideable(&self) -> bool {
        !matches!(self, TrackColumn::Title)
    }

    fn all_columns() -> &'static [Self] {
        &[
            TrackColumn::TrackNumber,
            TrackColumn::Title,
            TrackColumn::Album,
            TrackColumn::Artist,
            TrackColumn::Length,
        ]
    }
}

impl TableData<TrackColumn> for Track {
    type Identifier = (i64, Option<i64>, String);
    type ContextMenuContext = TrackContextMenuContext;

    fn get_table_name() -> SharedString {
        tr!("TABLE_TRACKS", "Tracks").into()
    }

    fn get_table_key() -> &'static str {
        "tracks"
    }
    fn route_filter_scope()->Option<meliora_ui_core::navigation::ViewSwitchMessage>{Some(meliora_ui_core::navigation::ViewSwitchMessage::Tracks)}
    fn route_filter_id(id:&Self::Identifier)->Option<i64>{Some(id.0)}
    fn load_route_filter_index(pool:sqlx::SqlitePool)->Option<BoxFuture<'static,anyhow::Result<meliora_ui_core::route_filter::RouteFilterIndex>>>{
        Some(Box::pin(async move{
            use meliora_ui_core::route_filter::{FilterText,RouteFilterIndex};
            let rows=db::list_route_filter_tracks(&pool).await?;
            Ok(tokio::task::spawn_blocking(move||RouteFilterIndex::new(rows.into_iter().map(|(id,title,artist,album)|(id,FilterText::new(title,[artist,album.unwrap_or_default()]))))).await?)
        }))
    }


    fn get_rows(
        pool: sqlx::SqlitePool,
        sort: Option<TableSort<TrackColumn>>,
    ) -> BoxFuture<'static, anyhow::Result<Vec<Self::Identifier>>> {
        let sort_method = match sort {
            Some(TableSort { column, ascending }) => match (column, ascending) {
                (TrackColumn::Title, true) => TrackSortMethod::TitleAsc,
                (TrackColumn::Title, false) => TrackSortMethod::TitleDesc,
                (TrackColumn::Artist, true) => TrackSortMethod::ArtistAsc,
                (TrackColumn::Artist, false) => TrackSortMethod::ArtistDesc,
                (TrackColumn::Album, true) => TrackSortMethod::AlbumAsc,
                (TrackColumn::Album, false) => TrackSortMethod::AlbumDesc,
                (TrackColumn::Length, true) => TrackSortMethod::DurationAsc,
                (TrackColumn::Length, false) => TrackSortMethod::DurationDesc,
                (TrackColumn::TrackNumber, true) => TrackSortMethod::TrackNumberAsc,
                (TrackColumn::TrackNumber, false) => TrackSortMethod::TrackNumberDesc,
            },
            None => TrackSortMethod::ArtistAsc,
        };

        Box::pin(async move { Ok(db::list_tracks(&pool, sort_method).await?) })
    }

    fn get_row(cx: &mut gpui::App, id: Self::Identifier) -> anyhow::Result<Option<Arc<Self>>> {
        // 先查预取缓存：命中就绕开下面那次 UI 线程 `block_on`
        // （滚出 keep-around 区带后，每个新建行都要付一次）
        if let Some(track) = cached_row(track_row_cache(), id.0) {
            return Ok(Some(track));
        }

        Ok(cx.get_track_by_id(id.0).ok())
    }

    fn get_column(&self, cx: &mut App, column: TrackColumn) -> Option<SharedString> {
        match column {
            TrackColumn::TrackNumber => {
                // 缓存的专辑元数据：重建一行过去会为每个渲染列发一次 `get_album_by_id` block_on
                let vinyl_numbering = self
                    .album_id
                    .and_then(|id| cached_album(cx, id))
                    .map(|album| album.vinyl_numbering)
                    .unwrap_or(false);

                match (self.disc_number, self.track_number) {
                    (Some(disc), Some(track)) => {
                        if vinyl_numbering && (1..=26).contains(&disc) {
                            let side = (b'A' + (disc - 1) as u8) as char;
                            Some(format!("{}{}", side, track).into())
                        } else {
                            Some(format!("{}-{}", disc, track).into())
                        }
                    }
                    (None, Some(track)) => Some(track.to_string().into()),
                    _ => None,
                }
            }
            TrackColumn::Title => Some(self.title.0.clone()),
            TrackColumn::Album => {
                if let Some(album_id) = self.album_id {
                    cached_album(cx, album_id).map(|v| v.title.0.clone())
                } else {
                    None
                }
            }
            TrackColumn::Artist => {
                if let Some(artist) = &self.artist_names {
                    Some(artist.0.clone())
                } else if let Some(album_id) = self.album_id {
                    cached_album(cx, album_id).and_then(|album| {
                        album.artist_display_override.as_ref().map(|v| v.0.clone())
                    })
                } else {
                    None
                }
            }
            TrackColumn::Length => Some(format_duration(self.duration, true).into()),
        }
    }

    fn get_image_path(&self) -> Option<SharedString> {
        // 每首曲目都有自己的封面关联（与专辑相同时即共享同一张）
        Some(format!("!db://track/{}/thumb", self.id).into())
    }

    fn get_full_image_key(&self) -> Option<ManagedImageKey> {
        Some(ManagedImageKey::Track(self.id))
    }

    fn has_images() -> bool {
        true
    }

    fn column_monospace(_column: TrackColumn) -> bool {
        false
    }

    fn get_element_id(&self) -> impl Into<gpui::ElementId> {
        ("track", self.id as u32)
    }

    fn get_table_id(&self) -> Self::Identifier {
        (
            self.id,
            self.album_id,
            self.location.to_string_lossy().to_string(),
        )
    }

    fn default_columns() -> IndexMap<TrackColumn, f32, FxBuildHasher> {
        default_column_widths([
            (TrackColumn::TrackNumber, 75.0),
            (TrackColumn::Title, 350.0),
            (TrackColumn::Album, 250.0),
            (TrackColumn::Artist, 225.0),
            (
                TrackColumn::Length,
                listenfree_song_layout::NORMAL_DURATION_COLUMN_WIDTH,
            ),
        ])
    }

    fn get_drag_data(&self) -> Option<TableDragData> {
        Some(TableDragData::Track(TrackDragData::from_track(
            self.id,
            self.album_id,
            self.location.clone(),
            self.title.0.clone(),
        )))
    }

    fn is_available(&self, cx: &mut App) -> bool {
        // HTTP(S) 流没有磁盘文件，而可用性快照只认本地路径：在线曲目必须直接
        // 短路为可用，与 is_track_path_available 的做法完全一致
        if is_online_path(&self.location) {
            return true;
        }

        // 缓存的可用性快照（启动与扫描完成时重载，与专辑/歌手集合同一趟）：先前
        // 每行一次 `path.exists()` stat 会让每次滚动的行构建都卡住。不过在首次
        // 重载落地之前，仍要回落到加快照之前的确切行为——`None` 绝不能被读成
        // 「不可用」，因为在那个启动窗口里构建的行只捕获一次判定，此后一直是
        // 置灰且点不动，直到整表重载。
        match cx.global::<Models>().available_tracks.read(cx).as_ref() {
            Some(set) => set.contains(&self.id),
            None => self.location.exists(),
        }
    }

    fn get_context_menu(
        &self,
        _window: &mut gpui::Window,
        _cx: &mut App,
        context: &Self::ContextMenuContext,
        _grid_context: GridContext,
        is_available: bool,
    ) -> Option<ContextMenuBuilder> {
        // `is_available` 在行构建时解析一次并被 builder 捕获：菜单树本身只在打开
        // 时才构建，因此每次重绘都重新 stat 文件既没必要也是错的。
        Some(track_menu_for_table_shared(
            Arc::new(self.clone()),
            is_available,
            context,
        ))
    }

    fn get_context_menu_shared(
        row: &Arc<Self>,
        _window: &mut gpui::Window,
        _cx: &mut App,
        context: &Self::ContextMenuContext,
        _grid_context: GridContext,
        is_available: bool,
    ) -> Option<ContextMenuBuilder> {
        // 行以引用计数的形式进入 builder；深度克隆只在菜单真正打开时才发生
        Some(track_menu_for_table_shared(
            row.clone(),
            is_available,
            context,
        ))
    }

    fn get_multi_context_menu(
        selected_ids: &[Self::Identifier],
        _window: &mut gpui::Window,
        cx: &mut App,
        _context: &Self::ContextMenuContext,
        _grid_context: GridContext,
    ) -> Option<ContextMenuBuilder> {
        let data =
            crate::ui::library::context_menus::batch::BatchContextMenuData::from_local_table_ids(
                selected_ids,
                cx,
            );
        Some(Rc::new(move |_, _| {
            gpui::IntoElement::into_any_element(
                crate::ui::library::context_menus::batch::BatchContextMenu::new(data.clone()),
            )
        }))
    }

    fn prefetch_rows(
        pool: sqlx::SqlitePool,
        ids: &[Self::Identifier],
    ) -> Option<BoxFuture<'static, ()>> {
        prefetch_ids(track_row_cache(), pool, ids.iter().map(|id| id.0).collect())
    }

    fn clear_row_cache() {
        clear_row_cache(track_row_cache());
    }

    fn handle_middle_mouse(
        &self,
        _window: &mut gpui::Window,
        cx: &mut App,
        _grid_context: GridContext,
    ) {
        play_track_next(cx, self);
    }

    fn default_visible_columns() -> Option<&'static [TrackColumn]> {
        Some(&[TrackColumn::Title, TrackColumn::Album, TrackColumn::Length])
    }

    fn song_row_layout(compact: bool) -> Option<SongRowLayoutMetrics> {
        let m = listenfree_song_layout::compute_song_metrics(compact);
        Some(SongRowLayoutMetrics {
            compact: m.compact,
            header_height: m.header_height,
            row_height: m.row_height,
            row_radius: m.row_radius,
            number_width: m.number_width,
            cover_gap_left: m.cover_gap_left,
            cover_size: m.cover_size,
            cover_radius: m.cover_radius,
            title_gap_left: m.title_gap_left,
            action_width: m.action_width,
            time_width: m.time_width,
            time_pad_left: m.time_pad_left,
            right_pad: m.right_pad,
            album_min_width: m.album_min_width,
            title_font_size: m.title_font_size,
            subtitle_font_size: m.subtitle_font_size,
            album_font_size: m.album_font_size,
            time_font_size: m.time_font_size,
            number_font_size: m.number_font_size,
        })
    }

    fn is_song_layout_compact(table_width: f32) -> bool {
        listenfree_song_layout::is_compact_width(table_width)
    }

    fn song_action_labels() -> Option<SongActionLabels> {
        Some(SongActionLabels {
            play_now: tr!("PLAY_NOW", "Play now").into(),
            download_local_disabled: tr!(
                "LOCAL_DOWNLOAD_UNAVAILABLE",
                "Local tracks do not need downloading"
            )
            .into(),
            like: tr!("LIKE").into(),
            unlike: tr!("UNLIKE").into(),
            play_next: tr!("PLAY_NEXT").into(),
        })
    }

    fn song_empty_label() -> Option<SharedString> {
        Some(tr!("EMPTY_TRACKS_TITLE", "No songs in library").into())
    }

    fn column_header_label(column: TrackColumn, _compact: bool) -> Option<SharedString> {
        match column {
            TrackColumn::Title => Some(tr!("SONG_COL_TITLE_ARTIST", "Song / Artist").into()),
            _ => None,
        }
    }

    fn is_song_primary_column(column: TrackColumn) -> bool {
        matches!(column, TrackColumn::Title)
    }

    fn is_song_album_column(column: TrackColumn) -> bool {
        matches!(column, TrackColumn::Album)
    }

    fn is_song_duration_column(column: TrackColumn) -> bool {
        matches!(column, TrackColumn::Length)
    }

    fn song_duration_column_width(saved_width: f32, layout: &SongRowLayoutMetrics) -> f32 {
        listenfree_song_layout::duration_column_width(
            saved_width,
            layout.time_width,
            layout.time_pad_left,
            layout.right_pad,
        )
    }

    fn selection_key(id: &Self::Identifier) -> Option<i64> {
        Some(id.0)
    }

    fn resolve_song_nav_action(
        key: &str,
        has_shortcut_modifier: bool,
        current: Option<usize>,
        len: usize,
        viewport_height: f32,
        row_height: f32,
    ) -> Option<SongNavAction> {
        listenfree_song_layout::resolve_song_nav_action(
            key,
            has_shortcut_modifier,
            current,
            len,
            viewport_height,
            row_height,
        )
        .map(|action| match action {
            listenfree_song_layout::SongNavAction::MoveTo(idx) => SongNavAction::MoveTo(idx),
            listenfree_song_layout::SongNavAction::ActivateSelected => {
                SongNavAction::ActivateSelected
            }
        })
    }

    fn should_play_song_on_click(click_count: usize, is_available: bool) -> bool {
        listenfree_song_layout::should_play_on_click(click_count, is_available)
    }

    fn song_row_display(&self, cx: &mut App) -> Option<SongRowDisplay> {
        let cached_album_entry = self.album_id.and_then(|id| cached_album(cx, id));
        let title: SharedString = if self.title.0.trim().is_empty() {
            tr!("UNKNOWN_TRACK").into()
        } else {
            self.title.0.clone()
        };
        let artist: SharedString = self
            .artist_names
            .as_ref()
            .filter(|v| !v.0.trim().is_empty())
            .map(|v| v.0.clone())
            .or_else(|| {
                cached_album_entry.as_ref().and_then(|album| {
                    album
                        .artist_display_override
                        .as_ref()
                        .filter(|v| !v.0.trim().is_empty())
                        .map(|v| v.0.clone())
                })
            })
            .unwrap_or_else(|| tr!("UNKNOWN_ARTIST").into());
        let album_raw = cached_album_entry
            .as_ref()
            .map(|album| album.title.0.clone());
        let album_compact_source = album_raw
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("");
        let subtitle_normal = listenfree_song_layout::format_song_subtitle(
            artist.as_ref(),
            album_compact_source,
            false,
        )
        .into();
        let subtitle_compact = listenfree_song_layout::format_song_subtitle(
            artist.as_ref(),
            album_compact_source,
            true,
        )
        .into();
        let album: SharedString = album_raw
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| tr!("UNKNOWN_ALBUM", "Unknown Album").into());
        let duration: SharedString = format_duration(self.duration, false).into();
        let is_local = !is_online_path(&self.location);

        Some(SongRowDisplay {
            title,
            subtitle_normal,
            subtitle_compact,
            album,
            duration,
            is_local,
            can_download: false,
            track_id: Some(self.id),
            selection_key: Some(self.id),
        })
    }

    fn song_matches_current_track(&self, current: &CurrentTrack) -> bool {
        *current == self.location
    }

    fn song_play_next(&self, cx: &mut App) {
        play_track_next(cx, self);
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum ArtistColumn {
    Name,
    Albums,
    Tracks,
}

impl Column for ArtistColumn {
    fn get_column_name(&self) -> SharedString {
        match self {
            ArtistColumn::Name => tr!("COLUMN_NAME", "Name").into(),
            ArtistColumn::Albums => tr!("COLUMN_ALBUMS", "# of Albums").into(),
            ArtistColumn::Tracks => tr!("COLUMN_TRACKS", "# of Tracks").into(),
        }
    }

    fn ident(&self) -> &'static str {
        match self {
            ArtistColumn::Name => "name",
            ArtistColumn::Albums => "albums",
            ArtistColumn::Tracks => "tracks",
        }
    }

    fn from_ident(ident: &str) -> Option<Self> {
        Some(match ident {
            "name" => ArtistColumn::Name,
            "albums" => ArtistColumn::Albums,
            "tracks" => ArtistColumn::Tracks,
            _ => return None,
        })
    }

    fn is_hideable(&self) -> bool {
        !matches!(self, ArtistColumn::Name)
    }

    fn all_columns() -> &'static [Self] {
        &[
            ArtistColumn::Name,
            ArtistColumn::Albums,
            ArtistColumn::Tracks,
        ]
    }
}

impl TableData<ArtistColumn> for ArtistWithCounts {
    type Identifier = i64;
    type ContextMenuContext = ();

    fn get_table_name() -> SharedString {
        tr!("TABLE_ARTISTS", "Artists").into()
    }

    fn get_table_key() -> &'static str {
        "artists"
    }

    fn get_rows(
        pool: sqlx::SqlitePool,
        sort: Option<TableSort<ArtistColumn>>,
    ) -> BoxFuture<'static, anyhow::Result<Vec<Self::Identifier>>> {
        let sort_method = match sort {
            Some(TableSort { column, ascending }) => match (column, ascending) {
                (ArtistColumn::Name, true) => ArtistSortMethod::NameAsc,
                (ArtistColumn::Name, false) => ArtistSortMethod::NameDesc,
                (ArtistColumn::Albums, true) => ArtistSortMethod::AlbumsAsc,
                (ArtistColumn::Albums, false) => ArtistSortMethod::AlbumsDesc,
                (ArtistColumn::Tracks, true) => ArtistSortMethod::TracksAsc,
                (ArtistColumn::Tracks, false) => ArtistSortMethod::TracksDesc,
            },
            None => ArtistSortMethod::NameAsc,
        };

        Box::pin(async move { Ok(db::list_artists(&pool, sort_method).await?) })
    }

    fn get_row(cx: &mut gpui::App, id: Self::Identifier) -> anyhow::Result<Option<Arc<Self>>> {
        // 先查预取缓存：命中就绕开下面那次 UI 线程 `block_on`
        // （滚出 keep-around 区带后，每个新建行都要付一次）
        if let Some(artist) = cached_row(artist_row_cache(), id) {
            return Ok(Some(artist));
        }

        Ok(cx.get_artist_with_counts(id).ok())
    }

    fn prefetch_rows(
        pool: sqlx::SqlitePool,
        ids: &[Self::Identifier],
    ) -> Option<BoxFuture<'static, ()>> {
        prefetch_ids(artist_row_cache(), pool, ids.to_vec())
    }

    fn clear_row_cache() {
        clear_row_cache(artist_row_cache());
    }

    fn get_column(&self, _cx: &mut App, column: ArtistColumn) -> Option<SharedString> {
        match column {
            ArtistColumn::Name => self.name.as_ref().map(|v| v.0.clone()),
            ArtistColumn::Albums => Some(self.album_count.to_string().into()),
            ArtistColumn::Tracks => Some(self.track_count.to_string().into()),
        }
    }

    fn get_image_path(&self) -> Option<SharedString> {
        None
    }

    fn get_full_image_key(&self) -> Option<ManagedImageKey> {
        None
    }

    fn has_images() -> bool {
        false
    }

    fn column_monospace(_column: ArtistColumn) -> bool {
        false
    }

    fn get_element_id(&self) -> impl Into<gpui::ElementId> {
        ("artist", self.id as u32)
    }

    fn get_table_id(&self) -> Self::Identifier {
        self.id
    }

    fn is_available(&self, cx: &mut App) -> bool {
        // 缓存的可用性快照（启动与扫描完成时各自重载一次）：先前每行一次
        // `list_all_tracks_by_artist` 查询加每曲目一次 stat，会让每次滚动的行构建都卡住
        cx.global::<Models>()
            .available_artists
            .read(cx)
            .as_ref()
            .is_some_and(|set| set.contains(&self.id))
    }

    fn default_columns() -> IndexMap<ArtistColumn, f32, FxBuildHasher> {
        default_column_widths([
            (ArtistColumn::Name, 400.0),
            (ArtistColumn::Albums, 150.0),
            (ArtistColumn::Tracks, 150.0),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::{album_release_date_format, parse_album_release_date};

    #[test]
    fn original_route_filter_uses_real_sorted_catalog_metadata_and_stable_ids(){
        use super::{Album,AlbumColumn,Track,TrackColumn};
        use crate::ui::components::table::table_data::{TableData,TableSort};
        meliora_core::RUNTIME.block_on(async{
            let (_dir,pool)=meliora_library::testing::create_test_pool("catalog-route-filter").await;
            meliora_library::testing::seed_library(&pool,3,4,3).await;
            sqlx::query("UPDATE album SET title='ÉTÉ Album' WHERE id=1").execute(&pool).await.unwrap();
            sqlx::query("UPDATE track SET title='Étoile',title_sortable='Étoile',artist_names='ÉDITION' WHERE id=0").execute(&pool).await.unwrap();
            sqlx::query("INSERT INTO track(id,title,title_sortable,artist_names,duration,location) VALUES(100,'Single 独立','Single 独立','ÉDITION',20,'synthetic-single.flac')").execute(&pool).await.unwrap();
            let tracks=<Track as TableData<TrackColumn>>::get_rows(pool.clone(),Some(TableSort{column:TrackColumn::Title,ascending:false})).await.unwrap();
            let index=<Track as TableData<TrackColumn>>::load_route_filter_index(pool.clone()).unwrap().await.unwrap();
            let select=|query|index.select(&tracks,|row|Some(row.0),query);
            let expected:Vec<_>=tracks.iter().filter(|r|r.1==Some(1)).cloned().collect();
            let (by_album,suggestions)=select(" été ALBUM ");
            assert_eq!(by_album,expected);
            assert_eq!(by_album.len(),4);
            assert!(suggestions.is_empty(),"album match must not create a song-title suggestion");
            let (edition,suggestions)=select("édition");
            assert_eq!(edition,tracks.iter().filter(|r|r.0==0||r.0==100).cloned().collect::<Vec<_>>());
            assert!(suggestions.is_empty());
            assert_eq!(select("éTOILE").1,vec!["Étoile".to_owned()]);
            assert_eq!(select("独立").0[0].0,100);
            assert_eq!(select("").0,tracks);
            let albums=<Album as TableData<AlbumColumn>>::get_rows(pool.clone(),None).await.unwrap();
            let albums_index=<Album as TableData<AlbumColumn>>::load_route_filter_index(pool).unwrap().await.unwrap();
            let (filtered,suggestions)=albums_index.select(&albums,|r|Some(i64::from(r.0)),"été");
            assert_eq!(filtered.len(),1);assert_eq!(filtered[0].0,1);assert_eq!(suggestions,vec!["ÉTÉ Album".to_owned()]);
            assert!(albums_index.select(&albums,|r|Some(i64::from(r.0)),"artist-").0.is_empty());
        });
    }

    #[test]
    fn only_album_table_opts_into_original_fixed_grid_geometry() {
        use super::{Album, AlbumColumn, Track, TrackColumn};
        use crate::ui::components::table::table_data::TableData;
        let grid = <Album as TableData<AlbumColumn>>::fixed_grid_layout().unwrap();
        assert_eq!((grid.min_cell_width, grid.cell_height), (157.0, 178.0));
        assert_eq!((grid.horizontal_margin, grid.bottom_margin), (24.0, 96.0));
        assert!(<Track as TableData<TrackColumn>>::fixed_grid_layout().is_none());
    }

    use chrono::{TimeZone, Utc};
    use meliora_library::types::{
        DATE_PRECISION_FULL_DATE, DATE_PRECISION_YEAR, DATE_PRECISION_YEAR_MONTH, DBString,
    };

    #[test]
    fn selects_release_date_formats_for_each_precision() {
        assert_eq!(
            album_release_date_format(DATE_PRECISION_YEAR),
            Some(("Y", "medium"))
        );
        assert_eq!(
            album_release_date_format(DATE_PRECISION_YEAR_MONTH),
            Some(("YM", "medium"))
        );
        assert_eq!(
            album_release_date_format(DATE_PRECISION_FULL_DATE),
            Some(("YMD", "medium"))
        );
    }

    #[test]
    fn parses_stored_release_dates_at_utc_midnight() {
        assert_eq!(
            parse_album_release_date(&DBString::from("1995-06-01")),
            Some(Utc.with_ymd_and_hms(1995, 6, 1, 0, 0, 0).single().unwrap())
        );
    }

    /// 表格图像键契约：TableItem 消费 `get_image_path`（22px 列表小行走 70px 缩略图
    /// URI），GridItem 消费 `get_full_image_key`（网格卡片用全尺寸封面键 + 256px
    /// 受界解码）。两条路径键不同、互不混用，破坏任何一边都会静默降级封面清晰度。
    #[test]
    fn album_image_contract_distinguishes_table_thumb_and_grid_full_key() {
        use crate::ui::components::managed_image::ManagedImageKey;
        use crate::ui::components::table::table_data::TableData;
        use meliora_library::types::Album;

        let album = Album {
            id: 42,
            title: DBString::from("测试专辑"),
            artist_display_override: None,
            release_date: None,
            date_precision: None,
            label: None,
            catalog_number: None,
            isrc: None,
            vinyl_numbering: false,
        };

        // TableItem 消费 get_image_path：22px 列表小行使用 70px 缩略图
        assert_eq!(
            album.get_image_path().map(|s| s.to_string()),
            Some("!db://album/42/thumb".to_string())
        );

        // GridItem 消费 get_full_image_key：网格卡片使用全尺寸封面键 + 256px 受界解码
        assert_eq!(album.get_full_image_key(), Some(ManagedImageKey::Album(42)));
    }
}

/// 表格读取路径的耗时探针——库加载、排序以及滚动时行预取的 §37 回归防护层。
/// 配套探针：`row_build_bench`（逐行查询）、`test_support::scale_probe`
/// （100k 次热读取，含搜索索引查询）、`session_storage` 的大会话 bench。
///
/// ```text
/// cargo test --release table::bench -- --ignored --nocapture
/// ```
#[cfg(test)]
mod bench {
    use super::{clear_row_cache, prefetch_rows_chunked, track_row_cache};
    use meliora_library::db::{self, TrackSortMethod};
    use meliora_library::testing::{create_test_pool, seed_library};

    const ALBUMS: usize = 200;
    const TRACKS_PER_ALBUM: usize = 50;
    const ARTISTS: usize = ALBUMS;

    /// 这个规模下整表加载要几十 ms，因此只跑寥寥几轮，而不用共享的 400 次
    /// 微查询助手。
    fn summarize_table(name: &str, runs: usize, mut f: impl FnMut()) {
        f(); // 预热：首轮会把页缓存填满
        let mut samples = Vec::with_capacity(runs);
        for _ in 0..runs {
            let start = std::time::Instant::now();
            f();
            samples.push(start.elapsed().as_secs_f64() * 1_000.0);
        }
        let min = samples.iter().copied().fold(f64::INFINITY, f64::min);
        let mean = samples.iter().sum::<f64>() / runs as f64;
        println!("{name:<28} min={min:>8.1}ms  mean={mean:>8.1}ms  ({runs} runs)");
    }

    #[test]
    #[ignore = "timing report, run with --ignored --nocapture"]
    fn report_table_read_costs() {
        // 启动期数据库那一半：建池 + 迁移（[startup] 日志里的
        // `database pool ready elapsed_ms` 在现场量的是同一件事）。
        let pool_start = std::time::Instant::now();
        let (_dir, pool) = meliora_core::RUNTIME.block_on(async {
            let (dir, pool) = create_test_pool("table-bench").await;
            seed_library(&pool, ALBUMS, TRACKS_PER_ALBUM, ARTISTS).await;
            (dir, pool)
        });
        println!(
            "create_test_pool (pool + migrate): {:?}",
            pool_start.elapsed()
        );
        let total_tracks = ALBUMS * TRACKS_PER_ALBUM;
        println!("library: {ALBUMS} albums, {total_tracks} tracks, {ARTISTS} artists");

        // ---- 库加载 + 排序：全部表格排序方式 ----
        // 默认排序（`None` → ArtistAsc）就是 find_tracks_artist_asc.sql 里记录的那笔
        // 已接受技术债——整表 JOIN + COALESCE 排序；这些数字是它的回归基线。
        let sorts: Vec<(&str, TrackSortMethod)> = vec![
            (
                "list_tracks ArtistAsc (default)",
                TrackSortMethod::ArtistAsc,
            ),
            ("list_tracks ArtistDesc", TrackSortMethod::ArtistDesc),
            ("list_tracks TitleAsc", TrackSortMethod::TitleAsc),
            ("list_tracks AlbumAsc", TrackSortMethod::AlbumAsc),
            ("list_tracks DurationAsc", TrackSortMethod::DurationAsc),
            (
                "list_tracks TrackNumberAsc",
                TrackSortMethod::TrackNumberAsc,
            ),
        ];
        for (label, sort) in sorts {
            summarize_table(label, 5, || {
                let _ = meliora_core::RUNTIME
                    .block_on(db::list_tracks(&pool, sort))
                    .unwrap();
            });
        }

        // ---- 滚动预取：对冷 id 的分块 IN 查询 ----
        // 预取会滤掉已在缓存里的 id，所以每次发射都拿一段全新的冷 id 并先清空缓存
        // （属准备工作，不计入耗时）；3 次中的最好值代表每块的成本。
        let all_ids: Vec<i64> = (0..total_tracks as i64).collect();
        for chunk_count in [1usize, 10] {
            let mut best_ms = f64::INFINITY;
            for shot in 0..3 {
                let slice: Vec<i64> = all_ids.iter().skip(shot * 900).take(900).copied().collect();
                if slice.len() < 900 {
                    break;
                }
                clear_row_cache(track_row_cache());
                let start = std::time::Instant::now();
                meliora_core::RUNTIME.block_on(prefetch_rows_chunked(
                    track_row_cache(),
                    pool.clone(),
                    slice,
                ));
                best_ms = best_ms.min(start.elapsed().as_secs_f64() * 1_000.0);
            }
            println!(
                "prefetch chunk x{chunk_count:<2} (900 ids each)   {:>8.1}ms per chunk  \
                 {:>7.1}µs/id  (best of 3)",
                best_ms,
                best_ms * 1_000.0 / 900.0,
            );
        }
        clear_row_cache(track_row_cache());
    }
}

/// settings 持久化层的旧键迁移测试（Phase B1 自 meliora-settings member
/// 迁入：被测迁移逻辑依赖 Album/AlbumColumn 与 TableData trait，这些类型
/// 住在本 crate，member 测试够不着）。
#[cfg(test)]
mod legacy_table_settings_migration_tests {
    use std::collections::HashMap;

    #[test]
    fn load_or_default_migrates_legacy_locale_dependent_table_settings() {
        use super::{Album, AlbumColumn};
        use crate::ui::components::table::table_data::{Column, TableData};

        let dir = meliora_test_support::TestDir::new("meliora-settings-mig-test");
        let path = dir.join("storage.json");
        let storage = crate::ui::storage::Storage::new(path);

        let legacy_key = <Album as TableData<AlbumColumn>>::get_table_name().to_string();
        let display_name = |column: &AlbumColumn| column.get_column_name().to_string();
        let stored = crate::ui::storage::StorageData {
            table_settings: HashMap::from([
                (
                    legacy_key.clone(),
                    crate::ui::storage::TableSettings {
                        column_widths: HashMap::from([
                            (display_name(&AlbumColumn::Title), 240.0),
                            (display_name(&AlbumColumn::Artist), 180.0),
                            // 解析不了的引用直接丢弃
                            ("not-a-column".to_string(), 55.0),
                        ]),
                        column_order: vec![
                            display_name(&AlbumColumn::Artist),
                            display_name(&AlbumColumn::Title),
                        ],
                        hidden_columns: Vec::new(),
                        view_mode: crate::ui::storage::TableViewModeSetting::List,
                        sort: None,
                    },
                ),
                // 表键对不上任何已知表的条目原样保留
                (
                    "made-up-table".to_string(),
                    crate::ui::storage::TableSettings::default(),
                ),
            ]),
            ..crate::ui::storage::StorageData::default()
        };

        storage.save(&stored);
        let loaded = storage.load_or_default();

        let migrated = loaded
            .table_settings
            .get("albums")
            .expect("旧键应迁移到稳定表键");
        assert_eq!(migrated.column_order, ["artist", "title"]);
        assert_eq!(migrated.column_widths.get("title"), Some(&240.0));
        assert_eq!(migrated.column_widths.get("artist"), Some(&180.0));
        assert!(!migrated.column_widths.contains_key("not-a-column"));
        assert!(!loaded.table_settings.contains_key(&legacy_key));
        assert!(loaded.table_settings.contains_key("made-up-table"));
    }
}
