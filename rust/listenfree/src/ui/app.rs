use std::{
    cell::OnceCell,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

use cntp_i18n::{I18N_MANAGER, Locale, tr};
use gpui::*;
use gpui_platform::current_platform;
use prelude::FluentBuilder;
use tracing::{debug, error, info};

use crate::ui::storage::{Storage, capture_storage_data};
use crate::{
    controllers::{init_pbc_task, register_pbc_event_handlers},
    power::PowerManager,
    ui::{
        assets::MelioraAssetSource,
        caching::MelioraImageCache,
        command_palette::{CommandPalette, CommandPaletteHolder},
        library::missing_folder_dialog::MissingFolderDialog,
        models::WindowInformation,
        settings::corrupt_settings_dialog::CorruptSettingsDialog,
        toasts::ToastLayer,
    },
};
use meliora_core::sync::{RecoveredMutex, RecoveredRwLock};
use meliora_core::{paths, toasts};
use meliora_library::{
    db::create_pool,
    scan::{ScanInterface, start_scanner},
};
use meliora_playback::{
    interface::PlaybackInterface, queue::QueueItemData,
    session_storage::PlaybackSessionStorageWorker, thread::PlaybackThread,
};
use meliora_settings::{Settings, SettingsGlobal, SettingsHealth, setup_settings_with_outcome};

use super::{
    about::about_dialog,
    artist_picker::ArtistPickerView,
    components::{
        modal::{self, ModalActive},
        window_chrome::window_chrome,
    },
    controls::Controls,
    global_actions::register_actions,
    header::Header,
    immersive::ImmersiveView,
    now_playing_morph::{Frame as MorphFrame, Motion as DetailMotion, QueueMotion},
    library::{
        Library,
        album_view::mosaic_host::{AlbumMosaicHost, MosaicHostGlobal},
        add_to_playlist::{AddToPlaylist, AddToPlaylistHost},
        sidebar::Sidebar,
    },
    models::{self, CurrentTrack, Models, PlaybackInfo, build_models},
    right_sidebar::RightSidebar,
    search::SearchView,
    settings::close_orphaned_settings_windows,
    theme::setup_theme_with_options,
};

/// Original search.focusOnLaunch is a one-shot on the first main-window
/// activation; a scheduled focus waits until real children have been laid out.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
enum InitialSearchFocus{
    #[default]
    Waiting,
    Scheduled,
    Done,
}
impl InitialSearchFocus{
    fn schedule(&mut self,active:bool,enabled:bool)->bool{
        if !active||*self!=Self::Waiting{return false;}
        *self=if enabled{Self::Scheduled}else{Self::Done};
        enabled
    }
    fn complete(&mut self,active:bool,blocked:bool)->bool{
        if *self!=Self::Scheduled{return false;}
        if !active{*self=Self::Waiting;return false;}
        *self=Self::Done;
        !blocked
    }
}

pub(crate) struct MainWindow {
    initial_search_focus:InitialSearchFocus,
    pub controls: Entity<Controls>,
    pub sidebar: Entity<Sidebar>,
    pub right_sidebar: RightSidebar,
    pub library: Entity<Library>,
    pub album_mosaic: Entity<AlbumMosaicHost>,
    pub header: Entity<Header>,
    #[cfg(feature = "online_sources")]
    downloads: Entity<super::downloads::DownloadHost>,
    pub search: Entity<SearchView>,
    pub artist_picker: Entity<ArtistPickerView>,
    pub show_queue: Entity<bool>,
    pub show_lyrics: Entity<bool>,
    pub show_about: Entity<bool>,
    pub immersive: Entity<bool>,
    pub settings_open: Entity<bool>,
    pub settings_page: Option<Entity<super::settings::SettingsPage>>,
    pub show_audio_effects: Entity<bool>,
    pub audio_effects_modal: Option<Entity<super::audio_effects_modal::AudioEffectsModal>>,
    pub immersive_view: Entity<ImmersiveView>,
    pub disc_queue: Entity<super::immersive::disc_queue::ImmersiveDiscQueue>,
    pub about_focus: FocusHandle,
    pub missing_folder_dialog: Entity<MissingFolderDialog>,
    pub corrupt_settings_dialog: Entity<CorruptSettingsDialog>,
    pub palette: Entity<CommandPalette>,
    pub add_to_playlist: Entity<AddToPlaylist>,
    pub image_cache: Entity<MelioraImageCache>,
    pub toast_layer: Entity<ToastLayer>,
    source_update_dialog: Entity<super::settings::source_update_dialog::SourceUpdateDialog>,
    pub track_editor: Option<Entity<super::library::track_editor::TrackEditorDialog>>,
    pub metadata_match: Option<Entity<super::library::metadata_match::ListenFreeMetadataMatchDialog>>,
    pub lyric_match: Option<Entity<super::lyrics::listenfree_match::ListenFreeLyricsMatchDialog>>,
    pub track_editor_generation: u64,
    pub lyric_direct_generation: u64,
    canvas_transition: meliora_ui_core::canvas_background::ColorTransition,
    pub(crate) artwork_background: Entity<super::global_background::GlobalBackground>,
    detail_motion: DetailMotion,
    detail_source: Option<super::controls::DetailAnchor>,
    detail_queue_motion: QueueMotion,
    main_queue_motion: QueueMotion,
    #[cfg(windows)]
    last_dwm_state: Option<(bool, bool)>,
}

fn route_draws_under_island(route: super::library::ViewSwitchMessage) -> bool {
    route.draws_under_playback_island()
}

fn morph_contact_shadow() -> Vec<BoxShadow> {
    // Matches `controls::optical_contact_shadow()` so the moving glass shell
    // preserves the floating island's border and contact shadow on Frame 0.
    vec![BoxShadow::new(px(0.0), px(6.0), hsla(0.0, 0.0, 0.0, 0.11))
        .blur_radius(px(12.0))
        .spread_radius(px(-3.0))]
}

impl MainWindow{
    pub(crate) fn open_settings_section(
        &mut self,
        section: super::settings::SettingsSectionKind,
        cx: &mut Context<Self>,
    ) {
        let page = self
            .settings_page
            .get_or_insert_with(|| super::settings::SettingsPage::new(section, cx))
            .clone();
        page.update(cx, |page, cx| page.switch_section(section, cx));
        cx.notify();
    }

    pub(crate) fn focus_route_search(&self,window:&mut Window,cx:&mut App){
        if !*self.immersive.read(cx) {
            if let Some(focus)=self.header.read(cx).route_search_focus(cx){
                focus.focus(window,cx);return;
            }
        }
        // Routes without a local header search retain the existing independent
        // cross-library Search action rather than focusing a hidden input.
        window.dispatch_action(Box::new(super::global_actions::Search),cx);
    }
    fn schedule_initial_search_focus(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.initial_search_focus!=InitialSearchFocus::Waiting||!window.is_window_active(){return;}
        let enabled=cx.global::<SettingsGlobal>().model.read(cx).interface.focus_search_on_launch;
        if !self.initial_search_focus.schedule(true,enabled){return;}
        cx.on_next_frame(window,|this,window,cx|{
            let blocked=cx.global::<ModalActive>().active_in(window.window_handle().window_id())||*this.immersive.read(cx);
            if this.initial_search_focus.complete(window.is_window_active(),blocked){
                this.focus_route_search(window,cx);
            }
        });
        window.request_animation_frame();
    }
}
impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = crate::tally_render(crate::RenderedView::MainWindow);
        #[cfg(windows)]
        {
            let dwm_state = (
                meliora_ui_core::canvas_background::is_dark_theme(cx),
                window.is_maximized() || window.is_fullscreen(),
            );
            if self.last_dwm_state != Some(dwm_state) {
                self.last_dwm_state = Some(dwm_state);
                sync_windows_window_corners(window, dwm_state.0);
            }
        }
        self.schedule_initial_search_focus(window,cx);
        // 启动可观测性：首帧落地的时刻直接读日志行的前缀（logging.rs 用的是
        // `fmt::time::uptime()`，即进程年龄），所以这里不需要自带耗时字段。
        // 代价 = 每次重绘一次 `Once` 的原子读。
        static FIRST_FRAME: std::sync::Once = std::sync::Once::new();
        FIRST_FRAME.call_once(|| tracing::info!("[startup] first frame"));
        // 先清掉本窗上一帧的模态标记；本帧若有 modal，子树 render 会重新标记。
        // 其它窗口的标记不受影响（设置窗的扫码框不该让主窗快捷键失效）。
        cx.global::<ModalActive>()
            .clear(window.window_handle().window_id());

        let show_about = *self.show_about.read(cx);
        let immersive = *self.immersive.read(cx);
        let settings_open = *self.settings_open.read(cx);
        let show_audio_effects = *self.show_audio_effects.read(cx);
        let theme_transition_overlay = render_theme_transition_overlay(window, cx);
        if settings_open {
            self.settings_page.get_or_insert_with(|| {
                super::settings::SettingsPage::new(super::settings::SettingsSectionKind::Interface, cx)
            });
        } else {
            self.settings_page = None;
        }
        if show_audio_effects {
            self.audio_effects_modal
                .get_or_insert_with(|| super::audio_effects_modal::AudioEffectsModal::new(cx));
        } else {
            self.audio_effects_modal = None;
        }
        let vp=window.viewport_size();
        let (vw,vh)=(vp.width.as_f32(),vp.height.as_f32());
        let reduced=super::util::reduced_motion_enabled(cx) || super::immersive::explicit_fullscreen() || window.is_fullscreen();
        let morph_now=std::time::Instant::now();
        let morph=self.detail_motion.update_with_style(morph_now,immersive,reduced,super::util::motion_style(cx));
        meliora_ui_core::canvas_background::set_detail_morph_active(morph.moving);
        let cover_target=self.immersive_view.read(cx).morph_cover_target(vw,vh);
        self.immersive_view.update(cx, |view,cx| view.set_morph_presentation(immersive||morph.moving,morph.moving&&cover_target.is_some(),cx));
        // Capture the old optical light before the moving shell takes
        // ownership and the source island resets its local animation.
        let morph_source=if morph.moving {
            window.request_animation_frame();
            let source=*self.detail_source.get_or_insert_with(|| self.controls.read(cx).detail_anchor(vw,vh,cx));
            Some(source.sample(morph_now,vw,vh))
        } else {
            if !immersive { self.detail_source=None; }
            None
        };
        self.controls.update(cx, |controls,cx| controls.set_detail_transition(morph.moving,cx));
        self.right_sidebar.set_detail_presentation(immersive&&!morph.moving,cx);
        if immersive && !morph.moving {
            self.main_queue_motion = QueueMotion::new();
            if self.immersive_view.read(cx).lyric_context_open(cx) {
                cx.global::<ModalActive>().mark(window.window_handle().window_id());
            }
            let detail_queue = cx.global::<Models>().detail_show_queue.clone();
            let detail_queue_open = *detail_queue.read(cx);
            let detail_overflow = self.immersive_view.read(cx).uses_overflow();
            let detail_original_stage = self.immersive_view.read(cx).is_original_stage();
            self.disc_queue
                .update(cx, |dq, cx| dq.sync_open(detail_queue_open && detail_original_stage, cx));
            let disc_queue_presented = self.disc_queue.read(cx).is_presented();
            let use_sheet_queue = !detail_original_stage && !disc_queue_presented;
            let (queue_phase,queue_moving)=self.detail_queue_motion.update_with_style(std::time::Instant::now(),detail_queue_open && use_sheet_queue,super::util::reduced_motion_enabled(cx),super::util::motion_style(cx));
            if queue_moving {window.request_animation_frame();}
            let queue_inset = 14.0f32;
            let queue_width = (vw - queue_inset * 2.0).clamp(280.0, 440.0);
            let queue_slide = queue_inset - (queue_width + queue_inset + 16.0) * (1.0 - queue_phase);
            let esc_queue = detail_queue.clone();
            let esc_effects = self.show_audio_effects.clone();
            // 沉浸模式取代整个库布局；toast 层保留，通知仍然可见。window_chrome
            // 跳过——全屏下系统装饰本来就没有。
            return div()
                .image_cache(self.image_cache.clone())
                .font_family(meliora_ui_core::ui_font::family(cx))
                .key_context("app")
                .capture_key_down(move |ev: &gpui::KeyDownEvent, _, cx| {
                    if ev.keystroke.key == "escape" {
                        if *esc_effects.read(cx) {
                            esc_effects.write(cx, false);
                            cx.stop_propagation();
                        } else if *esc_queue.read(cx) {
                            esc_queue.write(cx, false);
                            cx.stop_propagation();
                        }
                    }
                })
                .capture_key_up(super::settings::shortcut_host::release)
                .size_full()
                .relative()
                .overflow_hidden()
                .child(self.immersive_view.clone())
                .when(disc_queue_presented, |root| {
                    root.child(self.disc_queue.clone())
                })
                .when(use_sheet_queue && (queue_phase>0.001 || queue_moving),|root|root
                    .child(div().id("now-playing-queue-mask").absolute().inset_0().occlude()
                        .bg(rgba(0x00000054)).opacity(queue_phase)
                        .on_click(move |_,_,cx| detail_queue.write(cx,false)))
                    .child(
                        div()
                            .id("now-playing-queue-sheet")
                            .absolute()
                            .top(px(queue_inset))
                            .bottom(px(queue_inset))
                            .when(detail_overflow, |d| d.right(px(queue_slide)))
                            .when(!detail_overflow, |d| d.left(px(queue_slide)))
                            .w(px(queue_width))
                            .rounded(px(24.0))
                            .overflow_hidden()
                            .opacity(0.84 + 0.16 * queue_phase)
                            .occlude()
                            .backdrop_filter(meliora_ui_core::glass::Material::Sheet.filters())
                            .bg(meliora_ui_core::glass::Material::Sheet.tint(0x141b25ff))
                            .border_1()
                            .border_color(meliora_ui_core::glass::rim_border(true))
                            .shadow(vec![meliora_ui_core::glass::contact_shadow(true)])
                            .child(self.right_sidebar.detail_queue()),
                    ))
                .when_some(self.audio_effects_modal.clone(), |this, modal| this.child(modal))
                .child(self.add_to_playlist.clone())
                .when_some(self.track_editor.clone(), |this, editor| this.child(editor))
                .when_some(self.metadata_match.clone(), |this, dialog| this.child(dialog))
                .when_some(self.lyric_match.clone(), |this, dialog| this.child(dialog))
                .child(self.toast_layer.clone())
                .when(cfg!(feature="online_sources"),|d|{
                    #[cfg(feature="online_sources")]
                    {d.child(self.downloads.clone())}
                    #[cfg(not(feature="online_sources"))]
                    {d}
                })
                .child(self.source_update_dialog.clone())
                .when_some(theme_transition_overlay, |d, overlay| d.child(overlay));
        }
        self.disc_queue.update(cx, |dq, cx| dq.sync_open(false, cx));
        self.detail_queue_motion=QueueMotion::new();
        let show_queue = *self.show_queue.read(cx);
        let show_lyrics = *self.show_lyrics.read(cx);
        let (main_queue_phase, main_queue_moving) = self.main_queue_motion.update_with_style(
            std::time::Instant::now(),
            show_queue,
            super::util::reduced_motion_enabled(cx),
            super::util::motion_style(cx),
        );
        if main_queue_moving {
            window.request_animation_frame();
        }
        let main_queue_model = self.show_queue.clone();
        let main_queue_width = vw.min(super::queue::listenfree_queue_layout::PANEL_REGULAR_WIDTH);
        let dark_drawer = meliora_ui_core::canvas_background::is_dark_theme(cx);
        let main_queue_tint = if dark_drawer {
            rgba(0x14_1b_25_d8)
        } else {
            rgba(0xf8_fa_fc_dc)
        };
        let main_queue_border = meliora_ui_core::glass::rim_border(dark_drawer);
        let main_queue_morph_fade = if morph.moving {
            (1.0 - morph.surface * 3.5).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let mosaic = !settings_open && self.album_mosaic.read(cx).active();
        let artist_bg = !mosaic && super::library::artist_detail_view::artist_backdrop_active(cx);
        // AppShell.qml contentLoader takes the entire page height. Every
        // migrated route owns its tail clearance, so real scrolling content
        // is captured through the floating island's optical GPU pass without
        // obscuring the last playable item. Modal/legacy hosts retain a dock.
        let float_over_content = !mosaic && (settings_open || route_draws_under_island(
            cx.global::<Models>().switcher_model.read(cx).current(),
        ));
        let sidebar_w = *cx.global::<Models>().animated_sidebar_width.read(cx);
        let header_h = px(super::library::sidebar::listenfree_navigation::TOOLBAR_HEIGHT);
        let dock_height = morph_source
            .map(|source| px(source.dock_frame.h))
            .unwrap_or_else(|| self.controls.read(cx).current_dock_height(cx));
        let lyrics_dock_clearance = super::controls::expanded_dock_height();

        let (canvas_color, animating) = self.canvas_transition.sample(cx,std::time::Instant::now());
        if animating && !mosaic && !artist_bg { window.request_animation_frame(); }

        let esc_effects = self.show_audio_effects.clone();
        div()
            .image_cache(self.image_cache.clone())
            .font_family(meliora_ui_core::ui_font::family(cx))
            .key_context("app")
            .capture_key_down(move |ev: &gpui::KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape"
                    && !ev.keystroke.modifiers.modified()
                    && *esc_effects.read(cx)
                {
                    esc_effects.write(cx, false);
                    cx.stop_propagation();
                }
            })
            .capture_key_up(super::settings::shortcut_host::release)
            .size_full()
            .relative()
            .capture_action({
                let controls = self.controls.clone();
                let header=self.header.clone();
                let show_queue = self.show_queue.clone();
                let show_lyrics = self.show_lyrics.clone();
                let settings_open_model = self.settings_open.clone();
                let show_audio_effects_model = self.show_audio_effects.clone();
                move |_: &super::library::EscapeBack, window, cx| {
                    if *show_audio_effects_model.read(cx) {
                        show_audio_effects_model.write(cx, false);
                        cx.stop_propagation();
                        return;
                    }
                    #[cfg(feature="online_sources")]
                    if super::downloads::dismiss_top(cx) {cx.stop_propagation();return;}
                    if *show_queue.read(cx) {
                        show_queue.update(cx, |v, cx| {
                            *v = false;
                            cx.notify();
                        });
                        cx.stop_propagation();
                        return;
                    }
                    if *show_lyrics.read(cx) {
                        show_lyrics.update(cx, |v, cx| {
                            *v = false;
                            cx.notify();
                        });
                        cx.stop_propagation();
                        return;
                    }
                    if *settings_open_model.read(cx) {
                        settings_open_model.write(cx, false);
                        cx.stop_propagation();
                        return;
                    }
                    if header.read(cx).album_filter_is_focused(window,cx) || header.read(cx).online_filter_is_focused(window,cx) {
                        window.blur();cx.stop_propagation();return;
                    }
                    let window_id = window.window_handle().window_id();
                    let dismissed = controls.update(cx, |controls, cx| {
                        controls.dismiss_volume_capsule_for_window(window_id, cx)
                    });
                    if dismissed || crate::ui::library::album_view::mosaic_host::close_top(cx) {
                        cx.stop_propagation();
                    }
                }
            })
            .child(window_chrome(
                div()
                    .cursor(CursorStyle::Arrow)
                    .on_drop(|ev: &ExternalPaths, _, cx| {
                        let items = ev
                            .paths()
                            .iter()
                            .map(|path| QueueItemData::new(path.clone(), None, None))
                            .collect();

                        let playback_interface = cx.global::<PlaybackInterface>();
                        playback_interface.queue_list(items);
                    })
                    .overflow_hidden()
                    .size_full()
                    .when_some(canvas_color, |d, color| d.bg(color))
                    .text_color(meliora_ui_core::canvas_background::theme(cx).text)
                    .flex()
                    // 否则整个应用都得翻转过来，不然侧栏图标会压住菜单栏的菜单
                    .flex_col_reverse()
                    .max_w_full()
                    .max_h_full()
                    .relative()
                    .when(!mosaic && !artist_bg, |el| el.child(self.artwork_background.clone()))
                    .when(artist_bg, |el| {
                        el.child(super::library::artist_detail_view::render_artist_window_background(cx))
                    })
                    .when(mosaic, |el| el.child(div().absolute().inset_0().child(self.album_mosaic.clone())))
                    .when(!float_over_content, |root| root.child(
                        // ListenFree 浮岛 dock：跨越左侧栏与内容区，底部独立悬浮且不遮挡侧栏底部按钮。
                        // 不固定 68px 且不包 cached，以便展开(80+margin)/收起(62+margin)高度变化即时生效。
                        div()
                            .flex()
                            .w_full()
                            .flex_shrink_0()
                            .when(mosaic, |el|el.occlude())
                            .when(morph.moving, |el|el.h(dock_height))
                            .when(!morph.moving, |el|el.child(self.controls.clone())),
                    ))
                    .child(
                        // 侧边栏与主内容区共享浮岛上方全部高度
                        div()
                            .flex()
                            .flex_grow(1.0)
                            .min_h(px(0.0))
                            .w_full()
                            .child(
                                div()
                                    .h_full()
                                    .flex_shrink_0()
                                    .when(morph.moving, |d| d.w(sidebar_w))
                                    .child(if morph.moving {
                                        AnyView::from(self.sidebar.clone())
                                            .cached(
                                                StyleRefinement::default()
                                                    .w(sidebar_w)
                                                    .h_full()
                                                    .flex_shrink_0(),
                                            )
                                            .into_any_element()
                                    } else {
                                        self.sidebar.clone().into_any_element()
                                    }),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .min_h(px(0.0))
                                    .flex()
                                    .max_w_full()
                                    .max_h_full()
                                    .overflow_hidden()
                                    .when(mosaic, |el| el.child(div().flex_1().min_w(px(0.0)).h_full()))
                                    .when(!mosaic && settings_open, |el| {
                                        el.when_some(self.settings_page.clone(), |el, page| {
                                            el.child(
                                                div()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .h_full()
                                                    .overflow_hidden()
                                                    .child(page),
                                            )
                                        })
                                    })
                                    .when(!mosaic && !settings_open, |el| el.child(
                                        AnyView::from(self.library.clone()).cached(
                                            StyleRefinement::default()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .h_full()
                                                .max_w_full()
                                                .max_h_full(),
                                        ),
                                    ))
                                    .when(show_lyrics, |this| {
                                        this.child(
                                            div().h_full().flex_shrink_0()
                                                .when(float_over_content, |d| d.pb(lyrics_dock_clearance))
                                                .child(self.right_sidebar.render(cx, false, show_lyrics)),
                                        )
                                    }),
                            ),
                    )
                    .when(float_over_content && !morph.moving, |root| {
                        root.child(div().absolute().left_0().right_0().bottom_0()
                            .child(self.controls.clone()))
                    })
                    .child(if morph.moving {
                        AnyView::from(self.header.clone())
                            .cached(
                                StyleRefinement::default()
                                    .w_full()
                                    .h(header_h)
                                    .min_h(header_h)
                                    .max_h(header_h)
                                    .flex_shrink_0(),
                            )
                            .into_any_element()
                    } else {
                        self.header.clone().into_any_element()
                    })
                    .when(
                        (main_queue_phase > 0.001 || main_queue_moving)
                            && main_queue_morph_fade > 0.001,
                        |root| {
                            let close_queue = main_queue_model.clone();
                            root
                                .child(
                                    div()
                                        .id("main-queue-scrim")
                                        .absolute()
                                        .top(header_h)
                                        .left_0()
                                        .right_0()
                                        .bottom_0()
                                        .occlude()
                                        .bg(rgba(0x00000048))
                                        .opacity(main_queue_phase * main_queue_morph_fade)
                                        .on_click(move |_, _, cx| {
                                            close_queue.update(cx, |v, cx| {
                                                *v = false;
                                                cx.notify();
                                            });
                                        }),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .top(header_h)
                                        .bottom_0()
                                        .right(px(-main_queue_width * (1.0 - main_queue_phase)))
                                        .w(px(main_queue_width))
                                        .rounded_tl(px(20.0))
                                        .rounded_bl(px(20.0))
                                        .overflow_hidden()
                                        .border_1()
                                        .border_color(main_queue_border)
                                        .opacity(
                                            (0.82 + 0.18 * main_queue_phase)
                                                * main_queue_morph_fade,
                                        )
                                        .occlude()
                                        .backdrop_filter(super::controls::island_glass_filters())
                                        .bg(main_queue_tint)
                                        .child(self.right_sidebar.detail_queue()),
                                )
                        },
                    )
                    .child(self.search.clone())
                    .child(self.artist_picker.clone())
                    .child(self.palette.clone())
                    .child(self.add_to_playlist.clone())
                    .when(show_about, |this| {
                        this.child(about_dialog(self.about_focus.clone(), &|_, cx| {
                            let show_about = cx.global::<Models>().show_about.clone();
                            show_about.write(cx, false);
                        }))
                    })
                    // 两个对话框都保持挂载，由它们自己的 render 内部隐藏（空 div）。
                    // 在这里用 `scan_state` / `settings_health` 的读值来门控挂载，
                    // 会让根视图按扫描进度频率重渲染（扫描期间 250 ms 一次），
                    // 只为两个几乎永远为 false 的值——每 tick 整个窗口外壳都重建、
                    // 毫无收益。两种情况下实体都在树里，所以可见性与之前逐字节相同。
                    .child(self.missing_folder_dialog.clone())
                    .child(self.corrupt_settings_dialog.clone())
                    .when_some(self.audio_effects_modal.clone(), |this, modal| this.child(modal))
                    .when_some(self.track_editor.clone(), |this, editor| this.child(editor))
                    .when_some(self.metadata_match.clone(),|this,dialog|this.child(dialog))
                    .when_some(self.lyric_match.clone(),|this,dialog|this.child(dialog))
                    .when(!morph.moving,|d|d.child(self.toast_layer.clone())),
            ))
            .when_some(morph_source, |outer, source| {
                let surface=source.surface.mix(MorphFrame::new(0.0,0.0,vw,vh,0.0),morph.surface);
                let surface_alpha=1.0-((morph.surface-0.45)/0.45).clamp(0.0,1.0);
                let detail_alpha=((morph.surface-0.06)/0.48).clamp(0.0,1.0);
                let island_alpha=(1.0-morph.surface/0.26).clamp(0.0,1.0);
                let frame=|f:MorphFrame| div().absolute().left(px(f.x)).top(px(f.y)).w(px(f.w)).h(px(f.h)).rounded(px(f.radius));
                let glass_theme=meliora_ui_core::canvas_background::glass_theme(cx);
                let mut shell_tint=super::controls::island_tint(glass_theme);
                let base_alpha=shell_tint.alpha;
                let tint_ramp=(morph.surface/0.35).clamp(0.0,1.0);
                shell_tint.alpha = base_alpha + (0.94 - base_alpha) * tint_ramp;
                outer
                    // Avoid running a full-viewport multi-pass GPU backdrop blur on every
                    // morph frame (which causes severe frame drops when expanding to 100%);
                    // smoothly ramp the frosted card tint from the resting island alpha into
                    // the opaque ImmersiveView with zero Frame-0 flash and zero mid-morph dip.
                    .when(surface_alpha>0.001, |root|root.child(
                        frame(surface).opacity(surface_alpha)
                            .bg(shell_tint)
                            .border_1()
                            .border_color(glass_theme.elevated_border_color)
                            .shadow(morph_contact_shadow())))
                    .child(
                        frame(surface).overflow_hidden().opacity(detail_alpha)
                            .child(
                                div()
                                    .absolute()
                                    .left(px(-surface.x))
                                    .top(px(-surface.y))
                                    .w(px(vw))
                                    .h(px(vh))
                                    .child(
                                        AnyView::from(self.immersive_view.clone()).cached(
                                            StyleRefinement::default().w(px(vw)).h(px(vh)),
                                        ),
                                    ),
                            ),
                    )
                    // Float buttons sit above the glass surface at the exact measured
                    // dock coordinates; only the shared cover travels outside the mask.
                    .when(island_alpha>0.001, |root| {
                        let dock = source.dock_frame;
                        root.child(
                            div()
                                .absolute()
                                .left(px(dock.x))
                                .top(px(dock.y))
                                .w(px(dock.w))
                                .h(px(dock.h))
                                .opacity(island_alpha)
                                .child(self.controls.clone()),
                        )
                    })
                    .child(div().absolute().inset_0().occlude().on_any_mouse_down(|_,_,cx|cx.stop_propagation()))
                    .when_some(cover_target,|root,target| {
                        let cover=source.cover.cover_arc(target,morph.cover);
                        let lift=(morph.cover*std::f32::consts::PI).sin().clamp(0.0,1.0);
                        root.child(frame(cover).id("shared-cover-morph-hitbox").cursor_pointer().occlude()
                            .shadow(vec![
                                BoxShadow::new(
                                    px(0.0),
                                    px(4.0 + 12.0 * lift),
                                    hsla(0.0, 0.0, 0.0, 0.18 + 0.22 * lift),
                                )
                                .blur_radius(px(12.0 + 18.0 * lift))
                                .spread_radius(px(-2.0)),
                            ])
                            .on_click(move |_,_,cx| {
                                if morph.target_open {super::immersive::set_immersive(false,cx)} else {super::immersive::open_now_playing(cx)}
                            })
                            .child(self.controls.read(cx).morph_cover(cover,
                                if self.immersive_view.read(cx).uses_overflow(){morph.cover*morph.cover*(3.-2.*morph.cover)}else{0.},cx)))
                    })
                    .child(self.toast_layer.clone())
            })
            .when(cfg!(feature="online_sources"),|d|{
                #[cfg(feature="online_sources")]
                {d.child(self.downloads.clone())}
                #[cfg(not(feature="online_sources"))]
                {d}
            })
            .child(self.source_update_dialog.clone())
            .when_some(theme_transition_overlay, |d, overlay| d.child(overlay))
    }
}

fn render_theme_transition_overlay(window: &mut Window, cx: &App) -> Option<AnyElement> {
    let frame = meliora_ui_core::canvas_background::active_theme_transition(
        cx,
        std::time::Instant::now(),
    )?;
    if frame.running {
        window.request_animation_frame();
    }
    let vp = window.viewport_size();
    let vw = vp.width.as_f32().max(1.0);
    let vh = vp.height.as_f32().max(1.0);
    let ox = frame.origin.x.as_f32().clamp(0.0, vw);
    let oy = frame.origin.y.as_f32().clamp(0.0, vh);
    let max_r = [(0.0f32, 0.0f32), (vw, 0.0), (0.0, vh), (vw, vh)]
        .into_iter()
        .map(|(x, y)| (x - ox).hypot(y - oy))
        .fold(0.0f32, f32::max)
        .max(1.0);

    let radius = (max_r * frame.progress).max(1.0);
    let wave_env = (frame.raw_t * std::f32::consts::PI).sin().clamp(0.0, 1.0);
    let tail_fade = (1.0 - frame.progress).clamp(0.0, 1.0);

    Some(
        div()
            .id("theme-radial-sweep-overlay")
            .absolute()
            .inset_0()
            .overflow_hidden()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        // 1. Subtle full-window transitional wash so white <-> dark glides gently.
                        let wash_alpha = tail_fade * tail_fade * 0.24;
                        if wash_alpha > 0.002 {
                            let wash = if frame.from_dark {
                                Rgba::new(0.06, 0.09, 0.14, wash_alpha)
                            } else {
                                Rgba::new(0.96, 0.97, 0.99, wash_alpha)
                            };
                            window.paint_quad(quad(
                                bounds,
                                Corners::default(),
                                wash,
                                Edges::all(px(0.0)),
                                Rgba::new(0.0, 0.0, 0.0, 0.0),
                                BorderStyle::Solid,
                            ));
                        }

                        // 2. Expanding circular ripple wave anchored at the clicked toggle button.
                        let circle_bounds = Bounds::new(
                            point(
                                bounds.origin.x + px(ox - radius),
                                bounds.origin.y + px(oy - radius),
                            ),
                            size(px(radius * 2.0), px(radius * 2.0)),
                        );
                        let inner_tint = if frame.to_dark {
                            Rgba::new(0.05, 0.09, 0.16, 0.16 * tail_fade)
                        } else {
                            Rgba::new(0.98, 0.99, 1.0, 0.20 * tail_fade)
                        };
                        let ring_width = (42.0 * (1.0 - 0.40 * frame.raw_t)).max(6.0);
                        let ring_color = if frame.to_dark {
                            Rgba::new(0.56, 0.76, 1.0, 0.28 * wave_env)
                        } else {
                            Rgba::new(1.0, 0.96, 0.86, 0.36 * wave_env)
                        };
                        window.paint_quad(quad(
                            circle_bounds,
                            Corners::all(px(radius)),
                            inner_tint,
                            Edges::all(px(ring_width)),
                            ring_color,
                            BorderStyle::Solid,
                        ));

                        // 3. Crisp specular leading rim on the outer wavefront.
                        let rim_color = if frame.to_dark {
                            Rgba::new(0.84, 0.92, 1.0, 0.46 * wave_env)
                        } else {
                            Rgba::new(1.0, 1.0, 1.0, 0.62 * wave_env)
                        };
                        window.paint_quad(quad(
                            circle_bounds,
                            Corners::all(px(radius)),
                            Rgba::new(0.0, 0.0, 0.0, 0.0),
                            Edges::all(px(2.0)),
                            rim_color,
                            BorderStyle::Solid,
                        ));
                    },
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element(),
    )
}

pub fn find_fonts(cx: &mut App) -> gpui::Result<()> {
    let paths = cx.asset_source().list("!bundled:fonts")?;
    let mut fonts = vec![];
    for path in paths {
        if (path.ends_with(".ttf") || path.ends_with(".otf"))
            && let Some(v) = cx.asset_source().load(&path)?
        {
            fonts.push(v);
        }
    }

    let results = cx.text_system().add_fonts(fonts);
    debug!("loaded fonts: {:?}", cx.text_system().all_font_names());
    results
}

// Pool 本体下沉到 library 层（审计 A-3 第一批）：playback/stats/library 从
// 此不再为拿连接池而依赖 crate::ui；此处再导出维持既有 `ui::app::Pool` 引用。
pub use meliora_library::Pool;

pub(crate) fn find_main_window(cx: &App) -> Option<WindowHandle<MainWindow>> {
    cx.windows()
        .into_iter()
        .find_map(|window| window.downcast::<MainWindow>())
}

/// 主窗口宿主（toast 层实体）：托盘唤回时主窗口已销毁的极端路径经它重建。
/// 正常托盘流程只显隐不销毁，此全局只为兜底。
pub struct MainWindowHost(pub Entity<ToastLayer>);

impl gpui::Global for MainWindowHost {}

/// 托盘唤回入口：窗口在则激活，不在则经 [`MainWindowHost`] 重建。
#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn restore_main_window(cx: &mut App) {
    if let Some(window) = find_main_window(cx) {
        focus_main_window(window, cx);
        return;
    }
    let Some(layer) = cx.try_global::<MainWindowHost>().map(|host| host.0.clone()) else {
        return;
    };
    let _ = ensure_main_window(cx, layer);
}

/// 进入沉浸模式时主窗口是否处于最大化；决定退出全屏时的还原动作。纯 OS 窗口状态
/// 记忆——Models 里没有所属域可以容纳它。
static IMMERSIVE_WAS_MAXIMIZED: AtomicBool = AtomicBool::new(false);

/// 进入/离开主窗口的 OS 全屏（由 `ui::immersive::set_immersive` 调用，
/// 那边只持有应用上下文）。
///
/// Windows 拒绝给 zoomed 窗口套全屏矩形：剥掉标题栏样式会隐式把它还原，随后那次
/// 按显示器尺寸的 SetWindowPos 会被整个吞掉（实测：从最大化窗口进入全屏会退回
/// 最大化前的小矩形，任务栏仍然可见）。所以进入前先取消最大化、离开后再重新
/// 最大化。SW_RESTORE 是排队的 OS 消息，而 gpui 的样式切换跑在 executor 回调里
/// ——实测它落在 restore 之前，所以进入路径会等到 `is_maximized` 真的清掉之后再切。
pub(crate) fn set_main_window_fullscreen(fullscreen: bool, cx: &mut App) {
    let Some(window) = find_main_window(cx) else {
        error!(
            fullscreen,
            "immersive: main window not found for fullscreen toggle"
        );
        return;
    };
    if fullscreen {
        let update = window.update(cx, |_, window, _| {
            let maximized = window.is_maximized();
            info!(maximized, "immersive: entering OS fullscreen");
            if maximized {
                IMMERSIVE_WAS_MAXIMIZED.store(true, Ordering::Relaxed);
                window.zoom_window();
                enter_fullscreen_when_restored(window, 16);
            } else {
                window.toggle_fullscreen();
            }
        });
        if let Err(err) = update {
            error!(fullscreen, %err, "immersive: entering fullscreen update failed");
        }
    } else {
        let was_maximized = IMMERSIVE_WAS_MAXIMIZED.swap(false, Ordering::Relaxed);
        info!(was_maximized, "immersive: leaving OS fullscreen");
        let update = window.update(cx, |_, window, _| window.toggle_fullscreen());
        if let Err(err) = update {
            error!(fullscreen, %err, "immersive: leaving fullscreen update failed");
        }
        if was_maximized {
            cx.spawn(async move |cx| {
                // 与 gpui 内部 restore 派生任务同一个前台 executor FIFO：
                // 这段跑起来时，样式与边界都已经恢复。
                cx.update(|cx| {
                    let _ = window.update(cx, |_, window, _| {
                        if window.is_fullscreen() {
                            // restore 还没落地（罕见）：再推迟一帧。
                            window.on_next_frame(|window, _| {
                                if !window.is_fullscreen() {
                                    window.zoom_window();
                                }
                            });
                            window.request_animation_frame();
                        } else {
                            window.zoom_window();
                        }
                    });
                });
            })
            .detach();
        }
    }
}

/// 等排队的 SW_RESTORE 真的落地之后再切一次全屏，每帧重试一次（有上限：
/// 约 16 帧之后仍未还原说明深处出了问题，我们跳过这次切换，绝不去切一个
/// zoomed 窗口）。
fn enter_fullscreen_when_restored(window: &mut Window, remaining: u8) {
    if window.is_maximized() && remaining > 0 {
        window
            .on_next_frame(move |window, _| enter_fullscreen_when_restored(window, remaining - 1));
        window.request_animation_frame();
    } else if !window.is_maximized() {
        window.toggle_fullscreen();
    }
}

pub(super) fn has_main_window(cx: &App) -> bool {
    find_main_window(cx).is_some()
}

fn focus_main_window(window: WindowHandle<MainWindow>, cx: &mut App) {
    cx.activate(true);
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, window, _| {
            window.activate_window();
        });
    });
}

fn main_window_bounds(cx: &mut App) -> WindowBounds {
    let Some(window_information) = cx.global::<Models>().window_information.read(cx).clone() else {
        return WindowBounds::Maximized(Bounds::centered(None, size(px(1024.0), px(700.0)), cx));
    };

    let bounds = Bounds::centered(None, window_information.size, cx);
    if window_information.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

fn main_window_options(window_bounds: WindowBounds) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(window_bounds),
        window_background: WindowBackgroundAppearance::Opaque,
        window_decorations: Some(WindowDecorations::Client),
        window_min_size: Some(size(px(800.0), px(600.0))),
        titlebar: Some(TitlebarOptions {
            title: Some(tr!("APP_NAME").into()),
            appears_transparent: true,
            traffic_light_position: Some(Point {
                x: px(12.0),
                y: px(11.0),
            }),
        }),
        app_id: Some("org.li-ming1.meliora".to_string()),
        kind: WindowKind::Normal,
        ..Default::default()
    }
}

/// 启动打点（2026-10-20 实测定案）：构造 `build()` 并把耗时记进 `costs`，
/// 由 `[startup] view tree breakdown` 一行输出各子视图的构造分账。首次测量
/// 证明 11 个子视图合计仅 ~2.3ms（controls/library 各 ~0.5-1ms，其余微秒级）
/// ——"惰性化首屏视图树”的方案因此被数据否决，287ms 的建窗大头在 gpui 的
/// open_window 平台路径里。保留这份分账作为常驻观测：将来若有人给某个子视图
/// 的构造加上重活，这里会立刻显形。
fn timed_build<T>(
    label: &'static str,
    costs: &mut Vec<(&'static str, u128)>,
    build: impl FnOnce() -> T,
) -> T {
    let started = std::time::Instant::now();
    let value = build();
    costs.push((label, started.elapsed().as_micros()));
    value
}

#[cfg(windows)]
fn sync_windows_window_corners(window: &Window, dark: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
        DwmSetWindowAttribute,
    };

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(win32.hwnd.get() as *mut _);
    let corner_pref = if window.is_maximized() || window.is_fullscreen() {
        DWMWCP_DONOTROUND
    } else {
        DWMWCP_ROUND
    };
    // Subtle theme-matched 1px DWM frame border (Win32 COLORREF is 0x00BBGGRR).
    let border_color: u32 = if dark { 0x0036_2f2a } else { 0x00da_d5d0 };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_pref as *const _ as *const _,
            std::mem::size_of_val(&corner_pref) as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_color as *const _ as *const _,
            std::mem::size_of_val(&border_color) as u32,
        );
    }
}

fn build_main_window(
    window: &mut Window,
    cx: &mut App,
    toast_layer: Entity<ToastLayer>,
) -> Entity<MainWindow> {
    let window_title = tr!("APP_NAME").to_string();
    window.set_window_title(&window_title);
    #[cfg(windows)]
    sync_windows_window_corners(
        window,
        meliora_ui_core::canvas_background::is_dark_theme(cx),
    );

    // 视图树构造分解打点（2026-10-20）：`[startup] main window created` 实测
    // ~303ms，惰性化改造之前先知道时间花在哪个子视图上（教义 §1/§39：先量
    // 后改）。这是测量脚手架：拿到分账数据、惰性化落地后一并清理。
    let palette_started = std::time::Instant::now();
    let palette = CommandPalette::new(cx, window);
    tracing::info!(
        elapsed_us = palette_started.elapsed().as_micros() as u64,
        "[startup] view command_palette"
    );
    cx.set_global(CommandPaletteHolder::new(palette.clone()));
    let add_to_playlist = AddToPlaylist::new_shared(cx);
    cx.set_global(AddToPlaylistHost(add_to_playlist.clone()));

    // All main-window close entry points share original quit confirmation
    // (or tray minimization on supported platforms).
    cx.set_global(meliora_ui_core::TrayCloseHook(Some(
        crate::ui::close_request::request_close,
    )));

    // 各子视图构造耗时累加在这里，闭包末尾汇总成一行（见下面的
    // `[startup] view tree breakdown`）。
    let mut view_build_us: Vec<(&'static str, u128)> = Vec::new();

    let window_root = cx.new(|cx| {
        cx.observe_window_activation(window, |this:&mut MainWindow, window, cx| {
            this.schedule_initial_search_focus(window,cx);
            if !window.is_window_active() { super::settings::shortcut_host::clear_pressed(cx); }
            #[cfg(windows)]
            if window.is_window_active() { crate::controllers::taskbar::refresh(cx); }
            // 33ms 档的 OR 条件：桌面歌词悬浮窗开着时，主窗口失焦也不降档
            // （其主场景恰是主窗失焦的逐字扫色）。
            let broadcast_active =
                window.is_window_active() || crate::ui::desktop_lyrics::is_open(cx);
            cx.global::<PlaybackInterface>()
                .set_position_broadcast_active(broadcast_active);
        })
        .detach();

        cx.observe_window_bounds(window, |_, window, cx| {
            #[cfg(windows)]
            sync_windows_window_corners(
                window,
                meliora_ui_core::canvas_background::is_dark_theme(cx),
            );
            let window_information = cx.global::<Models>().window_information.clone();

            let maximized = window.is_maximized();
            let size = if maximized {
                window_information.read(cx).clone()
            } else {
                None
            }
            .map(|v| v.size)
            .unwrap_or(window.bounds().size);

            // 与所有其他 Models 写入一样的 `!=` 守卫：拖动窗口边框会按 OS 频率
            // 触发这里，而一次值没变的写入仍要为没有任何观察者的值付一个
            // notify effect。
            let next = WindowInformation { maximized, size };
            let changed = window_information.read(cx).as_ref() != Some(&next);
            if changed {
                window_information.write(cx, Some(next));
            }
        })
        .detach();

        cx.observe_window_appearance(window, |_, window, cx| {
            crate::ui::theme::sync_system_theme(cx, window.appearance());
            #[cfg(windows)]
            sync_windows_window_corners(
                window,
                meliora_ui_core::canvas_background::is_dark_theme(cx),
            );
            cx.refresh_windows();
        })
        .detach();

        let show_queue = cx.global::<Models>().show_queue.clone();
        let show_lyrics = cx.global::<Models>().show_lyrics.clone();
        let show_about = cx.global::<Models>().show_about.clone();
        let immersive = cx.global::<Models>().immersive.clone();
        let settings_open = cx.global::<Models>().settings_open.clone();
        let show_audio_effects = cx.global::<Models>().show_audio_effects.clone();
        let about_focus = cx.focus_handle();

        cx.observe(&settings_open, |_, _, cx| cx.notify()).detach();
        cx.observe(&show_audio_effects, |_, _, cx| cx.notify()).detach();

        cx.observe(&show_queue, |_, _, cx| {
            cx.notify();
        })
        .detach();
        let detail_queue = cx.global::<Models>().detail_show_queue.clone();
        cx.observe(&detail_queue, |_,_,cx| cx.notify()).detach();
        cx.observe(&show_lyrics, |_, _, cx| {
            cx.notify();
        })
        .detach();
        cx.observe(&show_about, |_, _, cx| {
            cx.notify();
        })
        .detach();
        cx.observe(&immersive, |this: &mut MainWindow, flag, cx| {
            if !*flag.read(cx){this.lyric_direct_generation=this.lyric_direct_generation.wrapping_add(1);}
            cx.notify();
        }).detach();
        let match_track=cx.global::<PlaybackInfo>().current_track.clone();
        cx.observe(&match_track,|this: &mut MainWindow,_,_|{
            this.lyric_direct_generation=this.lyric_direct_generation.wrapping_add(1);
        }).detach();

        // 侧边栏宽度/折叠状态不在这里观察：真正的消费者（Sidebar、Header）各自
        // observe 这些实体，MainWindow 级观察只会在折叠动画期间引发整窗逐帧重建。

        // 右侧栏是内联渲染（非实体），布局跟随分栏宽度/歌词高度变化，必须在此观察
        let queue_width = cx.global::<Models>().queue_width.clone();
        cx.observe(&queue_width, |_, _, cx| cx.notify()).detach();
        let lyrics_height = cx.global::<Models>().lyrics_height.clone();
        cx.observe(&lyrics_height, |_, _, cx| cx.notify()).detach();

        let right_sidebar_started = std::time::Instant::now();
        let right_sidebar = RightSidebar::new(cx);
        view_build_us.push(("right_sidebar", right_sidebar_started.elapsed().as_micros()));
        let lyrics_model = right_sidebar.lyrics();

        // 桌面歌词悬浮窗的全局宿主：controls 开关、启动恢复、主窗关闭联动。
        // 主窗口同步登记 [frame] 探针的按窗口归因标签。
        let main_handle = window.window_handle();
        crate::register_frame_window_label(main_handle, "main");
        cx.set_global(crate::ui::desktop_lyrics::DesktopLyricsState::new(
            lyrics_model.clone(),
            main_handle,
        ));
        cx.defer(crate::ui::library::pending_local_lyrics::pump);

        // 主窗口关闭 → 联动关闭悬浮窗：避免"只剩悬浮窗"的孤儿会话（应用
        // 无托盘，悬浮窗自身无法重建主窗口），随后全部窗口关闭自然退出。
        // 退出兜底：防抖窗口内最后一笔设置（含悬浮窗位置）同步落盘。
        cx.on_release(|_: &mut MainWindow, cx| {
            #[cfg(windows)]
            crate::controllers::taskbar::retire(cx);
            crate::ui::desktop_lyrics::close(cx);
            meliora_settings::flush_pending_settings();
        })
        .detach();

        // Native close (Alt+F4 / system menu) and custom title bar must not
        // bypass the original ask-before-closing behavior.
        window.on_window_should_close(cx, |window, cx| {
            crate::ui::close_request::request_close(window, cx);
            false
        });

        super::immersive::dynamic_cover::init_hub(cx);
        super::library::artist_detail_view::init_artist_window_backdrop(cx);
        if let Some(sub) =
            super::library::artist_detail_view::observe_artist_window_backdrop(cx, |_, cx| {
                cx.notify()
            })
        {
            sub.detach();
        }
        let album_mosaic = AlbumMosaicHost::new(cx);
        cx.set_global(MosaicHostGlobal(album_mosaic.downgrade()));
        cx.observe(&album_mosaic, |_, _, cx| cx.notify()).detach();
        let controls = timed_build("controls", &mut view_build_us, || {
            Controls::new(cx, show_queue.clone(), show_lyrics.clone())
        });
        cx.observe(&controls.read(cx).collapsed_state(), |_, _, cx| cx.notify()).detach();
        let artwork_snapshot=controls.read(cx).artwork_snapshot(cx);
        let nav = cx.global::<Models>().switcher_model.clone();
        let mut over_content = route_draws_under_island(nav.read(cx).current());
        let mut artist_was_active = super::library::artist_detail_view::artist_backdrop_active(cx);
        cx.observe(&nav, move |_, nav, cx| {
            let now = route_draws_under_island(nav.read(cx).current());
            let artist_now = super::library::artist_detail_view::artist_backdrop_active(cx);
            if artist_was_active && !artist_now {
                super::library::artist_detail_view::clear_artist_window_backdrop(cx);
            }
            if over_content != now || artist_was_active != artist_now {
                over_content = now;
                artist_was_active = artist_now;
                cx.notify();
            }
        }).detach();
        MainWindow {
            initial_search_focus:InitialSearchFocus::default(),
            canvas_transition: Default::default(),
            artwork_background: timed_build("artwork_background", &mut view_build_us, || cx.new(super::global_background::GlobalBackground::new)),
            detail_motion: DetailMotion::new(*immersive.read(cx)),
            detail_source: None,
            detail_queue_motion: QueueMotion::new(),
            main_queue_motion: QueueMotion::new(),
            #[cfg(windows)]
            last_dwm_state: None,
            album_mosaic,
            controls,
            sidebar: timed_build("sidebar", &mut view_build_us, || {
                let nav_model = cx.global::<Models>().switcher_model.clone();
                Sidebar::new(cx, nav_model)
            }),
            right_sidebar,
            library: timed_build("library", &mut view_build_us, || Library::new(cx)),
            header: timed_build("header", &mut view_build_us, || Header::new(cx)),
            #[cfg(feature="online_sources")]
            downloads: super::downloads::host(cx),
            search: timed_build("search", &mut view_build_us, || SearchView::new(cx)),
            artist_picker: timed_build("artist_picker", &mut view_build_us, || {
                ArtistPickerView::new(cx)
            }),
            show_queue,
            show_lyrics,
            show_about,
            immersive,
            settings_open,
            settings_page: None,
            show_audio_effects,
            audio_effects_modal: None,
            immersive_view: timed_build("immersive_view", &mut view_build_us, || {
                ImmersiveView::new(cx, lyrics_model,artwork_snapshot)
            }),
            disc_queue: timed_build("disc_queue", &mut view_build_us, || {
                super::immersive::disc_queue::ImmersiveDiscQueue::new(cx)
            }),
            about_focus,
            missing_folder_dialog: timed_build("missing_folder_dialog", &mut view_build_us, || {
                MissingFolderDialog::new(cx)
            }),
            corrupt_settings_dialog: timed_build(
                "corrupt_settings_dialog",
                &mut view_build_us,
                || CorruptSettingsDialog::new(cx),
            ),
            palette,
            add_to_playlist,
            // 用一个非常小的全局图片缓存
            // 这纯粹是为了保证图片*迟早*都会从内存里被移除
            //
            // 如果你的视图用了很多图片，你需要有自己的图片
            // 缓存
            image_cache: timed_build("image_cache", &mut view_build_us, || {
                MelioraImageCache::new(12, cx)
            }),
            toast_layer,
            source_update_dialog: super::settings::source_update_dialog::SourceUpdateDialog::new(cx),
            track_editor: None,
            metadata_match: None,
            lyric_match: None,
            track_editor_generation: 0,
            lyric_direct_generation: 0,
        }
    });

    // 视图树分账汇总：一行看完全部子视图的构造耗时（相邻 `[startup]` 行的
    // 时间差减去这里的各项，剩余即平台建窗开销）。惰性化对象的决策数据。
    let breakdown = view_build_us
        .iter()
        .map(|(label, us)| format!("{label}={us}us"))
        .collect::<Vec<_>>()
        .join(" ");
    tracing::info!(breakdown = %breakdown, "[startup] view tree breakdown");

    window_root
}

fn ensure_main_window(
    cx: &mut App,
    toast_layer: Entity<ToastLayer>,
) -> gpui::Result<WindowHandle<MainWindow>> {
    if let Some(window) = find_main_window(cx) {
        focus_main_window(window, cx);
        return Ok(window);
    }

    let bounds = main_window_bounds(cx);
    let options = main_window_options(bounds);
    let window = cx.open_window(options, |window, cx| {
        build_main_window(window, cx, toast_layer)
    })?;
    focus_main_window(window, cx);
    #[cfg(windows)]
    let _ = window.update(cx, |_, window, cx| crate::controllers::taskbar::init(cx, window));
    Ok(window)
}

pub fn run() -> anyhow::Result<()> {
    let toast_receiver = toasts::init();
    let data_dir = paths::data_dir();
    fs::create_dir_all(&data_dir).inspect_err(|error| {
        tracing::error!(
            ?error,
            "couldn't create data directory '{}'",
            data_dir.display(),
        )
    })?;

    // Resolve independent background playback core:
    // - Explicit LISTENFREE_CORE_PROFILE / LISTENFREE_CORE_MODE retains full
    //   control for isolated acceptance scripts and tray relaunches.
    // - On Windows portable bundles with a trusted sibling listenfree-core.exe,
    //   automatically default to Independent Core using `<portable_root>/core`
    //   unless opted out via LISTENFREE_CORE_MODE=inprocess|off|disabled.
    // - A bad endpoint is a startup error, never a second in-process audio device.
    let env_core_profile = std::env::var_os("LISTENFREE_CORE_PROFILE");
    let env_core_mode = std::env::var_os("LISTENFREE_CORE_MODE");
    let core_target = meliora_playback::core_ipc::resolve_gui_target(
        env_core_profile.as_deref().map(std::path::Path::new),
        env_core_mode.as_deref(),
        paths::portable_preview_root(),
        &std::env::current_exe()?,
        &data_dir,
    )?;
    let using_remote = core_target.is_some();
    let remote_queue: Option<Arc<RwLock<Arc<Vec<QueueItemData>>>>> =
        using_remote.then(|| Arc::new(RwLock::new(Arc::new(Vec::new()))));
    let remote_interface = if let Some((profile, mode)) = core_target {
        meliora_playback::core_ipc::ensure_core_running(&profile, mode)?;
        let interface = PlaybackInterface::attach_remote(&profile, remote_queue.as_ref().unwrap().clone())?;
        tracing::info!(?mode, "[startup] independent local playback core connected; GUI has no decoder/device");
        Some(interface)
    } else { None };

    // 启动预取：建窗前只有 pool 是硬依赖（MelioraAssetSource 要用它），而
    // app_data / playback_session / settings 三个 JSON 与主题目录枚举和
    // "连接 + 迁移"互不依赖——在 create_pool 的 block_on 期间并行读，首帧前
    // 的串行磁盘读从四次降到一次（pool 自己）。句柄带进下面的 run() 闭包
    // 收敛；正常情况下收敛点只是 join，磁盘 IO 已并行做完。
    let preload_app_data = {
        let path = data_dir.join("app_data.json");
        // `Storage::new` 只是包一个路径，读取逻辑原样跑在 blocking 池上
        meliora_core::RUNTIME.spawn_blocking(move || Storage::new(path).load_or_default())
    };
    let preload_session = {
        let path = data_dir.join("playback_session.json");
        meliora_core::RUNTIME.spawn_blocking(move || {
            if using_remote { meliora_playback::session_storage::PlaybackSessionData::default() }
            else { PlaybackSessionStorageWorker::load(&path) }
        })
    };
    let preload_settings = {
        let path = data_dir.join("settings.json");
        meliora_core::RUNTIME.spawn_blocking(move || meliora_settings::create_settings(&path))
    };
    let preload_theme_options = {
        let path = data_dir.clone();
        meliora_core::RUNTIME
            .spawn_blocking(move || crate::ui::theme::discover_theme_options(&path))
    };

    // 一次性启动打点：create_pool（连接 + 迁移）的耗时决定它是否值得异步化
    // （MelioraAssetSource 在窗口创建前就需要 pool，异步化是大手术）。数据
    // 说话——日志里 elapsed_ms 长期小于几十毫秒就不动（教义 §1/§39）。
    // 连接池的建立与 gpui 平台初始化（D3D 设备 + DirectWrite + 字体系统，
    // 实测百毫秒级）互不依赖：先把建池任务丢到 runtime 上，再同步建平台，
    // 两者重叠——原先"建池 21ms → 建平台 ~195ms"的串行等待缩短为较长的一段。
    // 四个启动预取任务同样在这段平台初始化期间并行完成。
    let pool_create_started_at = std::time::Instant::now();
    let pool_task = meliora_core::RUNTIME.spawn(create_pool(data_dir.join("library.db")));

    let platform_started_at = std::time::Instant::now();
    let platform = current_platform(false);
    let font_platform = platform.text_system();
    let application = Application::with_platform(platform);
    // 平台创建的耗时（D3D 设备 + DirectWrite + 字体系统）：gpui 在
    // `Application::run` 之前同步建好这些，之后 run() 只是直通调用闭包。
    // 与 "[startup] fonts registered" 的时间差即 run() prologue 的缺口。
    tracing::info!(
        elapsed_ms = platform_started_at.elapsed().as_millis() as u64,
        "[startup] platform created"
    );

    let pool = meliora_core::RUNTIME
        .block_on(pool_task)
        .expect("database pool task panicked")
        .inspect_err(|error| {
            tracing::error!(?error, "fatal: unable to create database pool");
        })?;
    tracing::info!(
        elapsed_ms = pool_create_started_at.elapsed().as_millis() as u64,
        "[startup] database pool ready"
    );
    let application = application.with_assets(MelioraAssetSource::new(pool.clone()));
    let toast_layer: Rc<OnceCell<Entity<ToastLayer>>> = Rc::new(OnceCell::new());
    let toast_layer_for_reopen = toast_layer.clone();
    application.on_reopen(move |cx| {
        if let Some(toast_layer) = toast_layer_for_reopen.get() {
            let _ = ensure_main_window(cx, toast_layer.clone());
        }
    });
    application.run(move |cx: &mut App| {
        // 目前并不读 Fontconfig，所以退到最「尚可」的字体渲染选项——
        // 肯定有人不同意这么选，但 Grayscale 字体渲染至少能保证文本在所有屏幕上
        // 都显示正确，亚像素 AA 做不到这点
        #[cfg(target_os = "linux")]
        cx.set_text_rendering_mode(TextRenderingMode::Grayscale);

        let fonts_started_at = std::time::Instant::now();
        find_fonts(cx).expect("unable to load fonts");
        cx.set_global(meliora_ui_core::ui_font::UiFontCatalog::new(font_platform));
        // 启动关键路径上的同步工作：全部内嵌字体（子集化后实测 0.68MB / 7 个
        // 文件，e15da5d868 SIZE-1；此前的 2.75MB/10 文件是子集化前口径）在主
        // 线程注册。此前 `[startup]` 只有数据库池一个标记，"打开到能听/
        // 看得见"这段时间完全不可测（轮转日志也取不到启动行，见 §44 第十五轮）。
        tracing::info!(
            elapsed_ms = fonts_started_at.elapsed().as_millis() as u64,
            "[startup] fonts registered"
        );

        // 字体注册之后到首帧之间曾是一段**从未被拆开过的静默等待**。2026-11-28
        // 用下面几档对 13 个会话完成归因：app 侧五档合计 ≤9ms（视图树
        // 0.1-2.9ms），静默段落在 `pre-window wiring done` 与首行视图构建之间
        // = gpui `open_window` 的平台初始化（窗口创建 + D3D/DirectWrite），
        // 12 次 233-380ms、1 次 51ms 双峰仍在；`first frame` 之后 open_window
        // 返回还差 ~32ms（show/surface 配置）。差额全在平台侧，app 侧无杠杆
        // ——打点保留作复发监控，勿为这段立项。
        // 下面按步打点，把"我们的这段"分成 存储恢复 / 会话恢复 /
        // 建窗 / 托盘与媒体键 / 桌面歌词窗口 五档，剩下的差额就归首绘
        // （`[startup] first frame`）。
        // 出数只需一次常规构建；本段任何耗时结论都必须来自这几档，不许猜。
        // 打点记的是**距字体注册的累计毫秒**（相邻两行相减即得每档耗时）：这样
        // 锚点只读不写，也不会有"最后一次赋值没人读"的告警。
        let startup_anchor = std::time::Instant::now();
        macro_rules! startup_step {
            ($label:literal) => {
                tracing::info!(
                    since_fonts_ms = startup_anchor.elapsed().as_millis() as u64,
                    concat!("[startup] ", $label)
                );
            };
        }

        let storage = Storage::new(data_dir.join("app_data.json"));
        // 启动预取的收敛点（spawn 见 run() 外）：pool 建立期间这些任务已在
        // tokio blocking 池上并行跑完，正常情况这里只是 join。任务 panic 只
        // 可能是启动期缺陷，与原先同步调用 panic 等价，直接带上下文退出。
        let storage_data = meliora_core::RUNTIME
            .block_on(preload_app_data)
            .expect("startup preload: app data task failed");
        startup_step!("app data restored");

        let session_file = data_dir.join("playback_session.json");
        let mut playback_session = meliora_core::RUNTIME
            .block_on(preload_session)
            .expect("startup preload: playback session task failed");
        if !using_remote && !playback_session.queue.is_empty(){
            let filter=meliora_playback::queue::duplicate_session_filter(&playback_session);
            match meliora_core::RUNTIME.block_on(meliora_library::scan::duplicates::redirects_filtered(&pool,Some(filter))){
                Ok(redirects)=>{meliora_playback::queue::redirect_session_duplicates(&mut playback_session,&redirects);}
                Err(err)=>tracing::warn!(%err,"could not reconcile duplicate session redirects"),
            }
        }
        startup_step!("session restored");
        let initial_position = playback_session
            .queue_position
            .filter(|position| *position < playback_session.queue.len());
        let initial_track = initial_position
            .and_then(|position| playback_session.queue.get(position))
            .map(|item| CurrentTrack::new(item.get_path().clone()));

        let queue: Arc<RwLock<Arc<Vec<QueueItemData>>>> = remote_queue.unwrap_or_else(||
            Arc::new(RwLock::new(Arc::clone(&playback_session.queue))));

        let queue_tx = if using_remote {
            // The core is the only queue/session writer in remote mode.
            None
        } else {
            let (queue_tx, queue_rx) = tokio::sync::watch::channel(playback_session.clone());
            meliora_core::RUNTIME.spawn(PlaybackSessionStorageWorker::new(session_file, queue_rx).run());
            Some(queue_tx)
        };

        // settings watcher/save 的上层副作用派发（Phase B1 拆分反转）：member
        // 无法命名上层 Global，启动时注册一次；watcher 应用 outcome 与
        // save_settings 的实时推送都会回调。
        meliora_settings::register_side_effects(meliora_settings::SettingsSideEffects {
            on_outcome_applied: apply_settings_side_effects,
            on_saved: push_settings_live,
        });
        setup_settings_with_outcome(
            cx,
            data_dir.join("settings.json"),
            meliora_core::RUNTIME
                .block_on(preload_settings)
                .expect("startup preload: settings task failed"),
        );
        setup_theme_with_options(
            cx,
            data_dir.clone(),
            meliora_core::RUNTIME
                .block_on(preload_theme_options)
                .expect("startup preload: theme options task failed"),
        );
        meliora_ui_core::canvas_background::setup(cx);
        startup_step!("settings and theme ready");
        cx.set_global(Pool(pool.clone()));

        let settings = cx.global::<SettingsGlobal>().model.read(cx);
        let language = settings.interface.language.clone();
        let playback_settings = settings.playback.clone();
        let scanning_settings = settings.scanning.clone();
        let initial_repeat = if playback_settings.always_repeat
            && playback_session.repeat == meliora_playback::events::RepeatState::NotRepeating
        {
            meliora_playback::events::RepeatState::Repeating
        } else {
            playback_session.repeat
        };
        build_models(
            cx,
            models::Queue {
                data: queue.clone(),
                position: initial_position.unwrap_or(0),
                content_epoch: 0,
            },
            &storage_data,
            initial_track,
            playback_session.shuffle,
            initial_repeat,
        );
        super::scroll_checkpoint::setup(cx,&data_dir.join("app_data.json"));
        startup_step!("models built");

        // 唤醒恢复出来的在线队列条目：签名流 URL 在应用关闭期间过期了，
        // 就在后台重新取一个新 URL，并让当前曲目/信息区都以新 URL 为键。
        #[cfg(feature = "online_sources")]
        if !using_remote { refresh_restored_online_urls(cx, &queue, &playback_settings); }

        super::keymap::load_default_keymap(cx);

        cx.set_global(modal::ModalActive::default());
        cx.set_prompt_builder(meliora_ui_core::components::alert::prompt_renderer);
        super::settings::shortcut_host::install(cx);

        let settings_model = cx.global::<SettingsGlobal>().model.clone();
        // 定向 refresh 第一批（2026-09-26 审计 A-4）：观察回调做内容级 diff，
        // 内容未变的后台写入不再触发整窗重建（内容相等 ⇒ 渲染结果逐字节等
        // 价）。这里直接比较 `Settings` 的克隆而不是 serde_json::Value：
        // 结构体没有 skip/自定义序列化字段，两种判据等价，但克隆省掉每次
        // 通知（滑条拖动可达 60Hz）建一整棵 JSON AST 的分配。
        let mut rendered_settings = settings_model.read(cx).clone();
        cx.set_animation_frame_rate_limit(rendered_settings.interface.animation_refresh_rate.limit_hz());
        tracing::info!(cap_hz=?rendered_settings.interface.animation_refresh_rate.limit_hz(), "animation-only refresh policy");
        cx.observe(&settings_model, move |model, cx| {
            let current = model.read(cx);
            if *current == rendered_settings {
                return;
            }
            if current.interface.language != rendered_settings.interface.language {
                I18N_MANAGER.write_recovered().locale =
                    Locale::new_from_locale_identifier(if current.interface.language.is_empty() {
                        "zh-CN".to_string()
                    } else {
                        current.interface.language.clone()
                    });
                // cntp_i18n caches default-locale lookups by call site, not locale.
                I18N_MANAGER.clear_cache();
            }
            #[cfg(all(windows,feature = "online_sources"))]
            if rendered_settings.interface.bilibili_source_enabled && !current.interface.bilibili_source_enabled {
                // Backup restore and external settings edits use the same
                // cross-process revocation as the original switch.
                if meliora_core::online_sources::account::AccountStore::profile().revoke_bili_playback().is_err() {
                    tracing::warn!("Bilibili playback grant could not be removed");
                }
            }
            #[cfg(feature="online_sources")]
            let bili_changed=current.interface.bilibili_source_enabled!=rendered_settings.interface.bilibili_source_enabled;
            let refresh_changed=current.interface.animation_refresh_rate != rendered_settings.interface.animation_refresh_rate;
            rendered_settings = current.clone();
            #[cfg(feature="online_sources")]
            if bili_changed {cx.defer(crate::ui::lyrics::bili_capability_changed);}
            if refresh_changed {
                cx.set_animation_frame_rate_limit(rendered_settings.interface.animation_refresh_rate.limit_hz());
                tracing::info!(cap_hz=?rendered_settings.interface.animation_refresh_rate.limit_hz(), "animation-only refresh policy");
            }
            cx.refresh_windows();
        })
        .detach();

        I18N_MANAGER.write_recovered().locale =
            Locale::new_from_locale_identifier(if language.is_empty() {
                "zh-CN".to_string()
            } else {
                language
            });

        let (scan_interface, scan_events) = start_scanner(pool.clone(), scanning_settings);
        let initial_health = cx.global::<Models>().settings_health.read(cx).clone();
        if matches!(initial_health, models::SettingsHealth::Ok) {
            // 把首次扫描推到启动之后：增量遍历会对每个音频文件做 stat，
            // 那趟磁盘 IO 过去会与首帧以及启动期的 DB 读取抢跑。扫描器本就
            // 是后台的，所以让行 1 s 毫无代价。
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                cx.update(|cx| {
                    if cx.has_global::<ScanInterface>() {
                        cx.global::<ScanInterface>().scan();
                    }
                });
            })
            .detach();
        } else {
            tracing::warn!("Settings file is corrupt; holding scanner until resolved");
        }
        // 扫描事件桥的镜像实体由 UI 侧传入（架构审计：library::scan 不再
        // 反向 import ui::models），取实体的时机与原先桥内取用完全一致。
        let scan_state = cx.global::<Models>().scan_state.clone();
        let playlist_tracker = cx.global::<Models>().playlist_tracker.clone();
        scan_interface.start_broadcast(scan_events, scan_state, playlist_tracker, cx);

        cx.set_global(scan_interface);
        startup_step!("scanner started");

        let settings_health = cx.global::<Models>().settings_health.clone();
        cx.observe(&settings_health, |health, cx| {
            if matches!(health.read(cx), models::SettingsHealth::Ok) {
                let scanning = cx
                    .global::<SettingsGlobal>()
                    .model
                    .read(cx)
                    .scanning
                    .clone();
                let scanner = cx.global::<ScanInterface>();
                scanner.update_settings(scanning);
                scanner.scan();
            }
        })
        .detach();

        // A bound Windows core keeps the original OS request alive while the
        // GUI is unloaded. Its visible mirror does not request it again.
        let power_manager = PowerManager::new(cx, playback_settings.prevent_idle,
            cfg!(windows) && remote_interface.as_ref().is_some_and(PlaybackInterface::remote_idle_power_owned));
        cx.set_global(power_manager);

        register_actions(cx);

        let last_volume = *cx.global::<PlaybackInfo>().volume.read(cx);

        // 收听统计记录器：由播放事件循环喂数据，退出时刷进 SQLite。
        let stats_handle = crate::stats::StatsHandle::new();
        // 硬 cap 阀门的 exit(70) 是裸进程退出，不走 gpui 退出路径——下面的
        // on_app_quit 排空不会执行。把记录器与连接池登记给探针线程
        // （main.rs 的 EXIT_STATS_FLUSH），阀门退出前照 on_app_quit 的同一
        // 写法补落未满 60s 的半行（见 main.rs exit(70) 分支）。
        crate::register_exit_stats_flush(
            crate::stats::StatsHandle(stats_handle.0.clone()),
            cx.global::<Pool>().0.clone(),
        );
        cx.set_global(stats_handle);

        // 被动重启（硬阀门/更新重启的 MELIORA_RESTART_HANDOFF 交接）且会话
        // 保存时正在播放：恢复分支续播而不是暂停——阀门强杀不该顺带把歌停了。
        // 主动退出再打开维持暂停不变。须在 playback_session 被 move 前读出。
        let resume_playback = if std::env::var_os(crate::RESTART_HANDOFF_ENV).is_some() {
            playback_session.playing
        } else {
            playback_settings.auto_play_on_launch
        };

        let restore_offset = if playback_settings.restore_position {
            initial_position.and_then(|index| {
                let item = playback_session.queue.get(index)?;
                storage_data.playback_resume.as_ref()?.validated_offset(index, item.get_path())
            })
        } else { None };
        let mut playback_interface: PlaybackInterface = if let Some(interface) = remote_interface {
            // The live core owns queue, volume, active song and mode. Only
            // apply the GUI's local policy/equalizer, never a stale saved queue.
            interface.update_settings(playback_settings);
            interface
        } else {
            PlaybackThread::start(queue.clone(), playback_settings, last_volume,
                playback_session, queue_tx.expect("local playback session writer"))
        };
        // 事件消费循环在 UI 层（ui::playback_bridge）：图集回收漏斗的帧间
        // drain 是 UI 职责，playback 层只保留纯命令发送端。
        super::playback_bridge::start_broadcast(&mut playback_interface, cx);

        // 被动重启的子进程原样继承 argv：不再重排 CLI 文件参数——否则会话恢复
        // 的队列之上会重复排入启动时的同一批文件（R30 main.rs 深审 handoff 缺口）。
        // 主动启动照旧解析；没有 CLI 文件时走 initial_position 的恢复跳转。
        let cli_queued = std::env::var_os(crate::RESTART_HANDOFF_ENV).is_none()
            && parse_args_and_prepare(&playback_interface);
        if !using_remote && !cli_queued && let Some(pos) = initial_position {
            playback_interface.restore_session(pos, restore_offset, resume_playback);
        }
        cx.set_global(playback_interface);
        startup_step!("playback started");

        let toast_layer_entity = ToastLayer::new(cx, toast_receiver);
        toast_layer
            .set(toast_layer_entity.clone())
            .expect("toast layer initialized once");
        // 托盘唤回的兜底宿主（正常托盘流程只显隐不销毁，见 restore_main_window）。
        cx.set_global(MainWindowHost(toast_layer_entity.clone()));

        // 启动时发起每日免费 VIP 领取，让已登录的账号不必打开设置页也能拿到
        // 今天的奖励。领取本身由持久化的「今日已领」标记守卫，所以每个自然日
        // 这里只会是空操作（零请求）。
        #[cfg(feature = "kugou")]
        crate::ui::kugou::claim_daily_vip_async();

        // 启动后在后台自动初始化已选中的自定义音源（Windows LPAC 沙箱），
        // 不阻塞首帧渲染；还原原版重启即可直接播放在线曲目的体验。
        #[cfg(all(windows, feature = "online_sources"))]
        super::settings::sources::auto_connect_saved_source(cx);

        // 自动更新：发布更新器状态、清理上一次更新重启留下的残余，并在启动
        // 高峰平息后检查一次 GitHub Releases。没有新版本时是空操作；
        // 下载/安装管线住在 updater.rs。
        #[cfg(feature = "online")]
        crate::updater::init(cx);
        #[cfg(feature = "online")]
        crate::updater::schedule_startup_check(cx);

        // app_data 的周期性自动落盘：正常退出只覆盖干净退出这一条路径，
        // 硬上限阀门（exit(70)）、崩溃与强杀都会丢音量/窗口尺寸等（音量只存在
        // 这个文件）。5 分钟一笔 ~2KB，读的是同一组实体，代价可忽略。
        {
            let storage = storage.clone();
            cx.spawn(async move |cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(300))
                        .await;
                    let data = cx.update(|cx| capture_storage_data(cx));
                    storage.save(&data);
                }
            })
            .detach();
        }

        // 退出应用时更新 `StorageData` 并把它保存到文件系统。
        cx.on_app_quit({
            move |cx| {
                // 桌面歌词位置必须先于一切落盘动作注册：gpui 退出序列先跑
                // on_app_quit 观察者、后 windows.clear() 释放窗口，而主窗
                // （SlotMap 序在前）on_release 里的 flush_pending_settings
                // 早于悬浮窗 on_release 的位置注册——那份 pending 只剩
                // 500ms 防抖，会被 ~200ms 的退出窗口掐死。这里同步把最后
                // 已知位置写进设置（注册 pending），随后主窗释放时的 flush
                // 就能看到并同步补写它。EQ 尾笔（equalizer/view.rs 的释放
                // 守卫）有同样的时序缺口——其 pending 同样注册在主窗 flush
                // 之后，只能赌防抖任务在退出竞速中落地；已知限制，本次不动
                // （改它需要把守卫逻辑挪进本闭包，超出最小改动）。
                crate::ui::desktop_lyrics::persist_now(cx);
                let data = capture_storage_data(cx);
                let scroll=super::scroll_checkpoint::finish(cx,data.library_scroll_offsets.clone());
                #[cfg(feature="online_sources")]
                let downloads=super::downloads::finish(cx);
                let storage = storage.clone();

                // 刷出最后那段未听完的记录，免得一次会话的最后几秒丢失。
                // `write_rows` 走 tokio，所以在后台线程上经 RUNTIME 的上下文执行。
                let pending_rows = {
                    let stats = cx.global::<crate::stats::StatsHandle>();
                    let mut recorder = stats.0.lock_recovered();
                    recorder.on_state(meliora_playback::thread::PlaybackState::Stopped);
                    recorder.take_pending()
                };
                let stats_pool = cx.global::<Pool>().0.clone();

                cx.background_executor().spawn(async move {
                    if let Some(scroll)=scroll {scroll.execute();}
                    #[cfg(feature="online_sources")]
                    if let Some(downloads)=downloads {let _=downloads.execute();}
                    storage.save(&data);
                    if !pending_rows.is_empty() {
                        meliora_core::RUNTIME
                            .block_on(crate::stats::queries::write_rows(&stats_pool, pending_rows));
                    }
                    crate::logging::flush();
                })
            }
        })
        .detach();

        cx.on_window_closed(|cx, _window_id| {
            close_orphaned_settings_windows(cx);
            #[cfg(windows)]
            crate::tray::reconsider_hidden_interface(cx);
        })
        .detach();
        startup_step!("shell wired");

        if let Some(window_information) = storage_data.window_information {
            // 这个中间绑定让 `cx` 的共享借用先结束，`write` 才能拿到可变借用——
            // 把 global() 直接串进 write() 是编译不过的。
            let window_information_entity = cx.global::<Models>().window_information.clone();
            window_information_entity.write(cx, Some(window_information));
        }

        startup_step!("pre-window wiring done");
        let main_window = ensure_main_window(cx, toast_layer_entity).unwrap();
        if cx
            .global::<SettingsGlobal>()
            .model
            .read(cx)
            .interface
            .start_in_full_screen
        {
            let _ = main_window.update(cx, |_, window, _| {
                if !window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
            });
        }
        startup_step!("main window created");

        // 可用性快照的启动首跑放在这里，而不是 models 构建时：首帧正是在
        // `ensure_main_window` 里画出来的，而这一趟要付连接池首次建连与首查
        // 准备的冷启动成本（实测本机 67 曲 480ms，同一份数据的暖趟只有
        // 1.7ms）。放在首帧之后，用户已经看到界面，冷启动成本落在"已经在看
        // 界面"的时间里，而不是抢在首帧前面。扫描完成事件触发的重跑照旧
        // （那时连接已暖，约 2ms）。
        models::reload_availability(cx);

        // 桌面集成（SMTC + 托盘壳）与首帧无依赖：元数据由随后的播放事件经
        // PbcHandle 推送，托盘壳只在用户交互时才被需要。整段挪出启动关键路径
        // ——用 0ms 定时器任务而不是 on_next_frame：后者依赖帧回调，而
        // start_minimized / 全遮挡下没有帧产生，桌面集成将永远装不上。
        // 定时器不依赖帧，且失败处理与原先同步调用完全一致（退化为"无桌面
        // 集成"）；PbcHandle 的全局与事件观察者在同一个 cx.update 块里装配，
        // 不存在"观察者先于全局存在"的窗口。
        let main_window_for_integrations = main_window;
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(0))
                .await;
            cx.update(|cx| {
                if !cx.global::<PlaybackInterface>().remote_system_media_owned() {
                    let _ = main_window_for_integrations.update(cx, |_, window, cx| {
                        init_pbc_task(cx, window);
                    });
                    register_pbc_event_handlers(cx);
                }

                // 系统托盘（Windows/macOS）：壳事件经 mpsc 编组回 GPUI drain 任务；
                // init 内部登记主窗口句柄，start_minimized 时以隐藏状态启动。
                // Linux 无托盘模块，不建壳（关闭行为由统一确认入口处理）。
                #[cfg(any(windows, target_os = "macos"))]
                crate::tray::init(cx);
                startup_step!("tray and media keys wired");
            });
        })
        .detach();

        // 桌面歌词悬浮窗：设置开启即随主窗口恢复（句柄与歌词实体已在主
        // 窗口构建时注入 Global）。
        if cx
            .global::<SettingsGlobal>()
            .model
            .read(cx)
            .interface
            .desktop_lyrics
        {
            crate::ui::desktop_lyrics::open(cx);
        }
        startup_step!("desktop lyrics window opened");
    });

    Ok(())
}

/// 恢复出来的在线队列条目带的是签名流 URL，应用在关闭期间它们会过期；给每一条
/// 重新取一个新 URL，长时间闲置后的会话就还能播。若刷新后的条目正是当前播放的
/// 那首，当前曲目路径会同步更新，让信息区（封面/曲名/艺人）始终以新 URL 为键。
/// 网络调用都会跳到 Tokio 运行时上。
#[cfg(feature = "online_sources")]
fn refresh_restored_online_urls(
    cx: &mut App,
    queue: &Arc<RwLock<Arc<Vec<QueueItemData>>>>,
    playback: &meliora_settings::playback::PlaybackSettings,
) {
    use meliora_playback::queue::OnlineIdentity;

    let mut stale: Vec<(usize, OnlineIdentity)> = queue
        .read_recovered()
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            meliora_core::media::is_http_path(item.get_path())
                .then(|| item.online_identity().cloned())
                .flatten()
                .filter(|identity| {
                    !matches!(
                        identity,
                        meliora_core::online_sources::OnlineIdentity::AuthorizedLx(_)
                            | meliora_core::online_sources::OnlineIdentity::AuthorizedBili(_)
                            | meliora_core::online_sources::OnlineIdentity::AuthorizedRadio(_)
                    )
                })
                .map(|identity| (idx, identity))
        })
        .collect();
    if stale.is_empty() {
        return;
    }

    // 取所有权，好让派生出的任务活得比本作用域更久；`as_str` 是 feature 门控的。
    #[cfg(feature = "kugou")]
    let kugou_quality = playback.online_quality.as_str().to_string();

    let queue = Arc::clone(queue);
    let current_track = cx.global::<PlaybackInfo>().current_track.clone();
    let current_track_path = current_track
        .read(cx)
        .as_ref()
        .map(|track| track.get_path().clone());

    // 此刻只有当前曲目必须有一个有效 URL；恢复出的队列里其余条目等真要被播放时
    // 由播放线程按需刷新（`PlaybackThread::refresh_expired_online_url`）。
    // 先刷当前这一条，给启动期的高峰封顶，让兜底路径去处理尾巴，而不是为队列里
    // 每一首曲目都烧掉一次串行的 HTTP 往返。
    const STARTUP_REFRESH_CAP: usize = 8;
    // 单次拿锁完成全部位置匹配：闭包里逐元素重锁在长队列下是 O(n) 次
    // 获取，且两次持有之间纯同步、无 await，合并安全。
    if let Some(current) = current_track_path.as_ref() {
        let q = queue.read_recovered();
        if let Some(pos) = stale
            .iter()
            .position(|(idx, _)| q.get(*idx).is_some_and(|item| item.get_path() == current))
        {
            stale.swap(0, pos);
        }
    }
    stale.truncate(STARTUP_REFRESH_CAP);

    cx.spawn(async move |cx| {
        for (idx, identity) in stale {
            let display = queue
                .read_recovered()
                .get(idx)
                // 读 display 的同时校验身份：自快照以来 idx 若已换成别的歌，
                // 它的展示元数据会随 refresh_online_url 污染 identity 的注册
                // 表条目——下方的写回守卫拦得住路径覆盖、拦不住已发生的登
                // 记（第五轮 5A-4）。身份不符即跳过本条，快照里少刷一条的
                // 代价由播放线程的按需刷新兜底。
                .filter(|item| item.online_identity() == Some(&identity))
                .and_then(|item| item.persisted_display())
                .unwrap_or((None, None, None, None));

            // 共用的刷新：取一个新 URL 并把它重新登记进该音源的流注册表
            // （歌词 / 收藏 / 下载都按这张注册表解析，所以刷新过的 URL 必须
            // 重新登记，否则轮到刷新后的流播起来时这些功能就断）。
            let ctx = meliora_core::online_sources::RefreshContext {
                #[cfg(not(feature = "kugou"))]
                provider_lifetime: std::marker::PhantomData,
                #[cfg(feature = "kugou")]
                kugou_quality: kugou_quality.as_str(),
                display,
            };
            let url = meliora_core::online_sources::refresh_online_url(&identity, &ctx).await;

            let Some(url) = url else { continue };

            let was_current = {
                let Ok(mut guard) = queue.write() else {
                    continue;
                };
                let Some(item) = Arc::make_mut(&mut guard).get_mut(idx) else {
                    continue;
                };
                // 自快照以来队列可能已经移位；绝不用来覆盖另一个条目
                if item.online_identity() != Some(&identity) {
                    continue;
                }
                let was_current = current_track_path
                    .as_ref()
                    .is_some_and(|path| path == item.get_path());
                item.replace_path(PathBuf::from(url.clone()));
                was_current
            };

            if was_current {
                current_track.update(cx, |track, cx| {
                    *track = Some(CurrentTrack::new(PathBuf::from(url)));
                    cx.notify();
                });
            }
        }
    })
    .detach();
}

/// `save_settings` 的实时推送段（Phase B1 拆分反转，从 member 的
/// save_settings 逐字随迁）：无条件推给播放线程与扫描器——设置一翻就要
/// 同时生效，不 diff 不等待。
fn push_settings_live(cx: &mut App, settings: &Settings) {
    let playback = cx.global::<PlaybackInterface>();
    playback.update_settings(settings.playback.clone());

    let scan = cx.global::<ScanInterface>();
    scan.update_settings(settings.scanning.clone());
}

/// settings watcher 应用 outcome 时的上层副作用派发（Phase B1 拆分反转，从
/// settings::apply_settings_outcome 逐字随迁）。全部块都在读上层 Global——
/// member 无法直接命名，启动时经 `register_side_effects` 注册进来。
/// 手编 settings.json 的各 diff 派发不都在播放线程的 SettingsChanged 消费
/// 路径里（prevent_idle / desktop_lyrics / 音频缓存），需要自己那条推送，
/// 否则要等重启才生效。
fn apply_settings_side_effects(
    cx: &mut App,
    current: &Settings,
    settings: &Settings,
    health: SettingsHealth,
) {
    // 把外部编辑派发给播放线程与扫描器；save_settings 自己会推送，
    // 且它的 reload diff 是空的
    if current.playback != settings.playback && cx.has_global::<PlaybackInterface>() {
        let playback = cx.global::<PlaybackInterface>();
        if current.playback.default_mode != settings.playback.default_mode {
            playback.set_playback_mode(settings.playback.default_mode.unwrap_or_default());
        }
        playback.update_settings(settings.playback.clone());
    }
    if current.scanning != settings.scanning && cx.has_global::<ScanInterface>() {
        cx.global::<ScanInterface>()
            .update_settings(settings.scanning.clone());
    }
    // Embedded mode also applies prevent_idle on the GUI power manager.
    // Independent Windows mode applies the same setting in the core worker.
    // 电源管理器需要自己那条 diff 推送，否则手工改的
    // settings.json 要等到重启才生效。
    if current.playback.prevent_idle != settings.playback.prevent_idle
        && cx.has_global::<crate::power::PowerManager>()
    {
        let power = cx.global::<crate::power::PowerManager>().clone();
        power.set_prevent_idle(cx, settings.playback.prevent_idle);
    }
    // desktop_lyrics 同样不在播放线程的 SettingsChanged 消费路径里：
    // 悬浮窗实态由 desktop_lyrics 模块自持，手编设置位后若不推送，
    // 开关按钮与窗口实态各执一词（位=true 而窗不存在）。设置位与
    // 位置都由调用方带入——本函数跑在 Settings 实体自身的 update
    // 闭包内，被调函数里不得再 read/update 该实体（重入 panic）。
    // 注意 pos 只在开关位翻转触发 open 时被消费：窗口开着时其自身
    // 位置即权威，手编仅改 pos 不会重定位已开的悬浮窗（重启或关开
    // 生效）——有意取舍，不是接线遗漏。
    if current.interface.desktop_lyrics != settings.interface.desktop_lyrics
        && cx.has_global::<crate::ui::desktop_lyrics::DesktopLyricsState>()
    {
        let on = settings.interface.desktop_lyrics;
        let pos = settings.interface.desktop_lyrics_pos;
        crate::ui::desktop_lyrics::apply_enabled(cx, on, pos);
    }
    // 设置健康度镜像：Models 持一份 `SettingsHealth` 供 UI 消费（损坏横幅等），
    // watcher 的每次应用（含 Corrupt 分支）都要同步翻色。
    if cx.has_global::<Models>() {
        let mirror = cx.global::<Models>().settings_health.clone();
        mirror.update(cx, |h, cx| {
            if *h != health {
                *h = health;
                cx.notify();
            }
        });
    }
}

/// 解析用户给出的命令行参数并处理它们。如果命令行里提供了用于播放的文件，
/// 返回 true。
///
/// 唯一的 CLI 面是可选的位置文件列表（资源管理器"打开方式"传路径）加
/// -h/--help 与 -V/--version。手写解析取代 clap：map 实测 clap 全家
/// 129,277B 代码段只为解析这一个参数（2026-11-28 体积解剖）。语义对齐
/// 旧 clap：-h/--help 与 -V/--version 打印后以退出码 0 终止（clap 的
/// parse() 在此直接 exit 进程，GUI 不启动）；未知 `-` 开头参数报错并以
/// 退出码 2 终止；`-` 视为路径值；非 UTF-8 参数原样进 PathBuf
/// （args_os，不做 lossy 转换）。
fn parse_args_and_prepare(interface: &PlaybackInterface) -> bool {
    #[cfg(feature = "listenfree_source_smoke")]
    {
        let mut args = std::env::args_os().skip(1);
        if args.next().as_deref() == Some(std::ffi::OsStr::new("--listenfree-source-fixture")) {
            use meliora_core::online_sources::lx_fixture;
            use meliora_playback::queue::{DataSource, QueueItemUIData};
            let Some(exe) = args.next() else {
                eprintln!("missing fixture child");
                std::process::exit(2)
            };
            let Some(origin) = args.next().and_then(|v| v.into_string().ok()) else {
                eprintln!("missing fixture origin");
                std::process::exit(2)
            };
            let Some(local) = args.next().map(PathBuf::from) else {
                eprintln!("missing synthetic local file");
                std::process::exit(2)
            };
            if args.next().is_some()
                || !local.is_file()
                || lx_fixture::install_fixture(PathBuf::from(exe), &origin).is_err()
            {
                eprintln!("invalid fixture arguments");
                std::process::exit(2);
            }
            let Some(url) = meliora_core::RUNTIME.block_on(lx_fixture::resolve_fixture()) else {
                eprintln!("fixture resolve failed");
                std::process::exit(2)
            };
            let (title, artist, _) = lx_fixture::display();
            let online = QueueItemData::with_ui_data(
                PathBuf::from(url),
                QueueItemUIData {
                    album_id: None,
                    name: Some(title.into()),
                    artist_name: Some(artist.into()),
                    source: DataSource::Metadata,
                    duration: None,
                    cover_url: None,
                    catalog_cover: None,
                },
            )
            .with_online_identity(lx_fixture::fixture_identity());
            interface.queue_list(vec![online, QueueItemData::new(local, None, None)]);
            return true;
        }
    }
    let mut files: Vec<PathBuf> = Vec::new();
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("Usage: ListenFreeNext [FILES]...  Queue the given audio files.");
                std::process::exit(0);
            }
            Some("-V" | "--version") => {
                println!("ListenFree Next {}", crate::VERSION_STRING);
                std::process::exit(0);
            }
            Some(s) if s.starts_with('-') && s != "-" => {
                eprintln!("error: unrecognized argument '{s}'");
                std::process::exit(2);
            }
            _ => files.push(PathBuf::from(arg)),
        }
    }

    if !files.is_empty() {
        // Positional media paths can include signed HTTP URLs. Never expose
        // a URL's path or query (or the user's local filenames) in this log.
        info!(
            count = files.len(),
            "Queueing media paths found in arguments"
        );

        interface.queue_list(
            files
                .iter()
                .map(|path| QueueItemData::new(path.clone(), None, None))
                .collect(),
        );
    }

    !files.is_empty()
}


#[cfg(test)]
mod initial_search_focus_tests{
    use super::InitialSearchFocus;
    #[test]
    fn disabled_and_inactive_launch_never_steal_focus(){
        let mut state=InitialSearchFocus::default();
        assert!(!state.schedule(false,true));
        assert!(!state.schedule(true,false)); // first actual activation consumes disabled setting
        assert!(!state.schedule(true,true));
        assert!(!state.complete(true,false));
    }
    #[test]
    fn first_active_frame_only_and_startup_modal_is_respected(){
        let mut state=InitialSearchFocus::default();
        assert!(state.schedule(true,true));
        assert!(!state.schedule(true,true));
        assert!(!state.complete(false,false)); // window lost activation before laid-out frame
        assert!(state.schedule(true,true));
        assert!(state.complete(true,false));
        assert!(!state.schedule(true,true));
        assert!(!state.complete(true,false));
        let mut modal=InitialSearchFocus::default();
        assert!(modal.schedule(true,true));assert!(!modal.complete(true,true));
        assert!(!modal.schedule(true,true));
    }
}
