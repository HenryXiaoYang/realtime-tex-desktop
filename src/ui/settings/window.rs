// The Settings window: its title bar over the search, the pages' names and the page picked.
use super::pages::pages;
use super::rows::{Group, Page};
use crate::ui::actions::CloseTab;
use crate::ui::card::{CARD_RADIUS, bare_split, round_corners};
use crate::ui::controls::{Button, small_input};
use crate::ui::dialog::{layers, window_root};
use crate::ui::keymap;
use crate::ui::palette;
use crate::ui::tab::{self, TabExt as _};
use beui::ActiveTheme as _;
use beui::bounce_sidebar::{BounceSidebar, BounceSidebarItem};
use beui::field::{Field as TextField, FieldEvent};
use beui::prelude::lucide;
use gpui_kit::base::ScrollBounce;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, Theme, TitleBar, resizable_panel};
use gpui_kit::prelude::*;
use gpui_kit::*;

/// The Settings window; focused as it opens, so its keys (⌘W) reach it before anything is
/// clicked.
pub struct SettingsView {
    focus: FocusHandle,
    search: Entity<TextField>,
    /// The page shown, and the group marked in the list of pages (none: the page itself), by
    /// their places in `pages()`.
    page: usize,
    group: Option<usize>,
    /// The page's groups, and what it was last made for: the page, the search, the groups that
    /// have a match.
    list: ListState,
    listed: (usize, String, Vec<usize>),
    /// Where the page was last scrolled to, and whether that was a jump: the list then corrects
    /// it at the page's end.
    top: ListOffset,
    jumped: bool,
    _search: Subscription,
}

impl SettingsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let search = cx.new(|cx| TextField::new(window, cx).placeholder("Search settings"));
        let _search = cx.subscribe(&search, |_, _, ev, cx| {
            if matches!(ev, FieldEvent::Change) {
                cx.notify();
            }
        });
        Self {
            focus,
            search,
            page: 0,
            group: None,
            // (measured whole: where its end is decides which group is marked; and drawn to its
            // end, where ⇧Tab goes from the search)
            list: ListState::new(0, ListAlignment::Top, px(10_000.0)).measure_all(),
            listed: Default::default(),
            top: ListOffset::default(),
            jumped: false,
            _search,
        }
    }

    /// Goes to the page called `title`; with none it stays where it is.
    pub fn show(&mut self, title: Option<&str>, cx: &mut Context<Self>) {
        if let Some(page) = pages(cx).iter().position(|p| Some(p.title) == title) {
            (self.page, self.group) = (page, None);
            self.search.update(cx, |search, cx| search.set_text("", cx));
            cx.notify();
        }
    }

    /// The pages with the rows the search finds, each group with its place on its page; the page
    /// shown moves to the first that has any.
    fn find(&mut self, cx: &App) -> Vec<(Page, Vec<usize>)> {
        let query = self.search.read(cx).text();
        let mut found: Vec<(Page, Vec<usize>)> = Vec::new();
        for mut page in pages(cx) {
            let mut places = Vec::new();
            for (ix, group) in page.groups.iter_mut().enumerate() {
                group.rows.retain(|row| row.matches(query));
                if !group.rows.is_empty() {
                    places.push(ix);
                }
            }
            page.groups.retain(|g| !g.rows.is_empty());
            found.push((page, places));
        }
        // (where nothing is found the page stays, for when the search is cleared)
        if found[self.page].1.is_empty()
            && let Some(first) = found.iter().position(|(_, places)| !places.is_empty())
        {
            self.page = first;
            self.group = None;
        }
        let places = &found[self.page].1;
        self.group = self
            .group
            .filter(|g| places.is_empty() || places.contains(g));
        found
    }

    fn scroll_to_group(&mut self, at: usize) {
        self.list.scroll_to(ListOffset {
            item_ix: at,
            offset_in_item: px(0.0),
        });
        self.top = self.list.logical_scroll_top();
        self.jumped = true;
    }

    /// The list made again for another page or search, at the group marked; and the mark moved
    /// where the user scrolls.
    fn follow(&mut self, page: &Page, places: &[usize], cx: &mut App) {
        let query = self.search.read(cx).text();
        if self.listed.0 != self.page || self.listed.1 != query || self.listed.2 != places {
            self.listed = (self.page, query.to_string(), places.to_vec());
            self.list.reset(places.len());
            // the row whose key was waited for may be gone (or its window was closed)
            keymap::stop_recording(cx);
            let at = places.iter().position(|p| Some(*p) == self.group);
            return self.scroll_to_group(at.unwrap_or(0));
        }
        let top = self.list.logical_scroll_top();
        let jumped = std::mem::take(&mut self.jumped);
        if top == std::mem::replace(&mut self.top, top) || jumped {
            return;
        }
        // the last groups cannot reach the top: there one picked stays marked, else the last is
        let end = self.list.is_scrolled_to_end() == Some(true);
        let marked = places.iter().position(|p| Some(*p) == self.group);
        if end && marked.is_some_and(|at| at > top.item_ix) {
            return;
        }
        let at = if end { places.len() - 1 } else { top.item_ix };
        self.group = (0..=at)
            .rev()
            .find(|ix| page.groups[*ix].title.is_some())
            .map(|ix| places[ix]);
    }

    /// The pages by name, and under the one shown its groups.
    fn render_pages(
        &self,
        found: &[(Page, Vec<usize>)],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut items = Vec::new();
        for (ix, (page, places)) in found.iter().enumerate() {
            if places.is_empty() {
                continue;
            }
            let icon = Icon::default().path(format!("icons/{}.svg", page.icon));
            let title = page.title;
            let icon = div()
                .debug_selector(|| format!("page-{title}"))
                .child(icon.size(px(16.0)));
            items.push(BounceSidebarItem::new(ix.to_string(), page.title).icon(icon));
            if ix == self.page && places.len() > 1 {
                items.extend(page.groups.iter().zip(places).filter_map(|(group, place)| {
                    // under the page's name, further in
                    let title = group.title?;
                    let indent = div()
                        .debug_selector(|| format!("group-{title}"))
                        .w(px(26.0))
                        .h(px(16.0));
                    let item = BounceSidebarItem::new(format!("{ix}-{place}"), title);
                    Some(item.icon(indent))
                }));
            }
        }
        let now = match self.group {
            Some(group) => format!("{}-{group}", self.page),
            None => self.page.to_string(),
        };
        BounceSidebar::new("pages")
            .aria_label("Settings pages")
            .text_sm()
            .items(items)
            .value(now)
            .on_change(cx.listener(|this, picked: &SharedString, _, cx| {
                let mut places = picked.split('-').map(|p| p.parse::<usize>().ok());
                this.page = places.next().flatten().unwrap_or_default();
                this.group = places.next().flatten();
                // the list is made again for another page, and goes to the group then
                if this.page == this.listed.0 {
                    let at = this.listed.2.iter().position(|p| Some(*p) == this.group);
                    this.scroll_to_group(at.unwrap_or(0));
                }
                cx.notify();
            }))
    }

    /// The page shown: its name and reset over its groups.
    fn render_page(&self, page: Page, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let changed: Vec<_> = page
            .groups
            .iter()
            .flat_map(|group| &group.rows)
            .filter(|row| row.is_changed(cx))
            .map(|row| row.reset.clone())
            .collect();
        let Page { title, groups, .. } = page;
        let last = groups.len().saturating_sub(1);
        let groups = list(self.list.clone(), move |ix, window, cx| {
            div()
                .w_full()
                .px(PADDING)
                .pt(px(20.0))
                .when(ix == last, |d| d.pb(px(24.0)))
                .children(groups.get(ix).map(|group: &Group| group.draw(window, cx)))
                .into_any_element()
        });
        let (view, scroll) = (self.list.clone(), self.list.clone());
        div()
            .id(title)
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .h(px(56.0))
                    .px(PADDING)
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .when(!changed.is_empty(), |d| {
                        d.child(
                            Button::new("reset")
                                .icon(Icon::default().path("icons/undo-2.svg"))
                                .ghost()
                                .small()
                                .tip("Reset All")
                                .debug_selector(|| "reset".into())
                                .on_click(move |_, _, cx| {
                                    for reset in &changed {
                                        reset(cx);
                                    }
                                }),
                        )
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    // the room lets the group over the control be drawn, for ⇧Tab
                    .reveals(
                        px(96.0),
                        move || view.viewport_bounds(),
                        move |by| scroll.scroll_by(-by.y),
                    )
                    .child(ScrollBounce::new("bounce", &self.list, groups.size_full()))
                    .vertical_scrollbar(&self.list),
            )
    }
}

/// Beside a page's content: more than the scrollbar's track, which covers the page's edge while
/// it shows, and the ring of a control.
const PADDING: Pixels = px(24.0);

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let mut found = self.find(cx);
        let (page, places) = &found[self.page];
        let any = !places.is_empty();
        if any {
            self.follow(page, places, cx);
        }
        if self.jumped {
            // drawn again once the list has settled, so that the next scroll is the user's
            cx.defer_in(window, |_, _, cx| cx.notify());
        }
        let names = self.render_pages(&found, cx).into_any_element();
        let page = if any {
            let page = found.swap_remove(self.page).0;
            self.render_page(page, cx).into_any_element()
        } else {
            div()
                .debug_selector(|| "settings-no-results".into())
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(lucide::SEARCH.size_5())
                .child("No matching settings")
                .into_any_element()
        };
        let side = div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div().px_3().pt_1().pb_3().child(
                    small_input(&self.search)
                        .aria_label("Search settings")
                        .left_icon(lucide::SEARCH.size_3p5()),
                ),
            )
            .child(
                div()
                    .id("side")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_2()
                    .pb_3()
                    .tools("pages", 1)
                    .child(tab::seen("pages", names)),
            );
        let backdrop = palette::backdrop(Theme::global(cx));
        window_root(cx)
            .flex()
            .flex_col()
            .bg(backdrop)
            .track_focus(&self.focus)
            // a shortcut waited for is given up by a press elsewhere, as on the search
            .capture_any_mouse_down(|_, _, cx| keymap::stop_recording(cx))
            // ⌘W closes this window as it closes any
            .on_action(|_: &CloseTab, window, _| window.remove_window())
            .child(
                // a drawn title bar, so it follows the theme like the main window's
                TitleBar::new().border_b_0().bg(transparent_black()).child(
                    // moves the window, like the main window's title bar
                    div()
                        .id("title-drag")
                        .flex_1()
                        .h_full()
                        .flex()
                        .items_center()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .on_mouse_down(MouseButton::Left, |ev, window, cx| {
                            cx.stop_propagation();
                            if ev.click_count == 2 {
                                window.titlebar_double_click();
                            } else {
                                window.start_window_move();
                            }
                        })
                        .child("Settings"),
                ),
            )
            .child(
                div().flex_1().min_h_0().child(
                    bare_split("settings")
                        .child(
                            resizable_panel()
                                .size(px(220.0))
                                .size_range(px(160.0)..px(360.0))
                                .child(side),
                        )
                        .child(
                            resizable_panel().child(
                                div().size_full().pr_2().pb_2().child(
                                    div()
                                        .relative()
                                        .size_full()
                                        .rounded(px(CARD_RADIUS))
                                        .bg(theme.background)
                                        .shadow_xs()
                                        .child(page)
                                        .child(round_corners(backdrop, theme.border)),
                                ),
                            ),
                        ),
                ),
            )
            // a question or an error of the app's own, which asks in the window in front
            .children(layers(window, cx))
    }
}

// it finds elements by `debug_selector`, which gpui records in debug builds only
#[cfg(all(test, debug_assertions))]
mod tests {
    use super::SettingsView;
    use crate::ui::controls::focus;
    use crate::ui::dialog;
    use crate::ui::keymap;
    use crate::ui::settings::model::{AppSettings, OutlineDepth, Zoom};
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        Bounds, Entity, Modifiers, Pixels, ScrollDelta, ScrollEvent, TestAppContext,
        VisualTestContext, point, px, size,
    };

    const GENERAL: usize = 0;
    const EDITOR: usize = 2;
    const FILES: usize = 3;

    fn open(cx: &mut TestAppContext) -> (Entity<SettingsView>, &mut VisualTestContext) {
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
            keymap::bind_all(cx);
        });
        let (view, cx) = cx.add_window_view(SettingsView::new);
        cx.simulate_resize(size(px(860.0), px(620.0)));
        draw(cx);
        (view, cx)
    }

    fn draw(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| window.render_frame(cx));
        }
    }

    fn search(view: &Entity<SettingsView>, query: &str, cx: &mut VisualTestContext) {
        let field = view.read_with(cx, |view, _| view.search.clone());
        field.update(cx, |field, cx| {
            field.select_all(cx);
            field.insert(query, cx);
        });
        draw(cx);
    }

    fn show(view: &Entity<SettingsView>, page: usize, cx: &mut VisualTestContext) {
        view.update(cx, |view, cx| {
            (view.page, view.group) = (page, None);
            cx.notify();
        });
        draw(cx);
    }

    fn at(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> (usize, Option<usize>) {
        view.read_with(cx, |view, _| (view.page, view.group))
    }

    fn found(selector: &str, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str()))
    }

    fn row(title: &str, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        found(&format!("row-{title}"), cx)
    }

    /// A click on what `selector` names, `from_right` of its right edge.
    fn click_at(selector: &str, from_right: f32, cx: &mut VisualTestContext) {
        let b = found(selector, cx).unwrap_or_else(|| panic!("{selector}"));
        let at = point(b.right() - px(from_right), b.center().y);
        cx.simulate_click(at, Modifiers::default());
        draw(cx);
    }

    fn click(selector: &str, cx: &mut VisualTestContext) {
        click_at(selector, 8.0, cx);
    }

    fn press(key: &str, cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.press(key, cx));
        draw(cx);
    }

    /// `text` typed over what a row's field holds.
    fn type_in(title: &str, text: &str, cx: &mut VisualTestContext) {
        click_at(&format!("control-{title}"), 110.0, cx);
        press(&keymap::platform_key("cmd-a"), cx);
        cx.simulate_input(text);
        draw(cx);
    }

    /// What sends the person to a setting opens its page, in the one Settings window; closed, it
    /// opens again.
    #[gpui_kit::test]
    fn there_is_one_settings_window(cx: &mut TestAppContext) {
        use crate::ui::workspace::{SettingsWindow, open_settings, open_settings_at};
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let typesetting = Some("Typesetting");
        let mut last = None;
        for (page, shown) in [(None, GENERAL), (typesetting, 4), (None, 4)] {
            cx.update(|cx| match page {
                Some(_) => open_settings_at(page, cx),
                None => open_settings(cx),
            });
            cx.run_until_parked();
            assert_eq!(cx.windows().len(), 1);
            assert_eq!(*last.get_or_insert(cx.windows()[0]), cx.windows()[0]);
            cx.update(|cx| {
                let view = cx.global::<SettingsWindow>().1.upgrade().unwrap();
                assert_eq!(view.read(cx).page, shown);
                if page.is_none() {
                    // (left at a search for something else)
                    let search = view.read(cx).search.clone();
                    search.update(cx, |search, cx| search.set_text("auto-save", cx));
                }
            });
        }
        let first = last.unwrap();
        first
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
        cx.update(|cx| open_settings_at(typesetting, cx));
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 1);
        assert_ne!(cx.windows()[0], first);
        cx.update(|cx| {
            let view = cx.global::<SettingsWindow>().1.upgrade().unwrap();
            assert_eq!(view.read(cx).page, 4);
        });
    }

    /// ⌘W closes the Settings window, as it closes any window, and no other.
    #[gpui_kit::test]
    fn cmd_w_closes_the_settings_window(cx: &mut TestAppContext) {
        let (_, vcx) = open(cx);
        let other = vcx.cx.add_window(SettingsView::new);
        vcx.run_until_parked();
        vcx.update(|window, cx| window.press(&keymap::platform_key("cmd-w"), cx));
        vcx.run_until_parked();
        assert_eq!(vcx.cx.update(|cx| cx.windows()), [*other]);
    }

    /// What goes wrong while Settings is in front is said there, and Return closes it.
    #[gpui_kit::test]
    fn an_error_shows_in_front(cx: &mut TestAppContext) {
        let (_, cx) = open(cx);
        cx.update(|window, cx| drop(dialog::prompt("Couldn’t open", None, &["OK"], window, cx)));
        draw(cx);
        assert!(found("answer-0", cx).is_some());
        // the frame that hands it the keys
        cx.update(|window, cx| window.simulate_next_frame(cx));
        press("enter", cx);
        assert!(!cx.update(|window, cx| dialog::asking(window, cx)));
    }

    /// Every page draws all its rows' controls, at the smallest and largest interface font too.
    #[gpui_kit::test]
    fn every_page_draws(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        for size in [10.0, 16.0, 24.0] {
            cx.update(|_, cx| AppSettings::set(cx, |s| s.ui_font_size = size));
            for page in 0..6 {
                show(&view, page, cx);
                assert_eq!(at(&view, cx), (page, None));
            }
        }
    }

    /// The search keeps the page while it has a match, else shows the first that has; what it
    /// finds nothing for says so, and clearing it brings the page back.
    #[gpui_kit::test]
    fn the_search_finds_rows(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        show(&view, EDITOR, cx);
        search(&view, "FONT", cx);
        assert_eq!(at(&view, cx), (EDITOR, None));
        assert!(row("Source font size", cx).is_some() && row("Line numbers", cx).is_none());
        // (by a word it does not show)
        search(&view, "lualatex", cx);
        assert_eq!(at(&view, cx).0, 4);
        assert!(row("TeX folder", cx).is_some() && row("rtex binary", cx).is_none());
        search(&view, "no such setting", cx);
        assert!(cx.debug_bounds("settings-no-results").is_some());
        search(&view, "", cx);
        assert_eq!(at(&view, cx), (4, None));
        assert!(row("rtex binary", cx).is_some());
    }

    /// A group picked in the list is scrolled to and marked, also from another page and in a
    /// search; scrolling marks the group at the top.
    #[gpui_kit::test]
    fn the_list_follows_the_page(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        click("page-Keyboard shortcuts", cx);
        assert_eq!(at(&view, cx), (5, None));
        click("group-Format", cx);
        assert_eq!(at(&view, cx), (5, Some(3)));
        let bold = row("Bold", cx).expect("the group's first row");
        assert!(
            bold.top() > px(80.0) && bold.bottom() < px(250.0),
            "{bold:?}"
        );
        let scroll = |by: f32, cx: &mut VisualTestContext| {
            cx.simulate_event(ScrollEvent {
                position: point(px(600.0), px(400.0)),
                delta: ScrollDelta::Pixels(point(px(0.0), px(by))),
                ..Default::default()
            });
            draw(cx);
        };
        scroll(-20000.0, cx);
        assert_eq!(at(&view, cx), (5, Some(6)), "the last group with a title");
        scroll(40000.0, cx);
        assert_eq!(at(&view, cx), (5, Some(0)));
        // a group keeps its mark while the search still shows it
        click("group-Format", cx);
        search(&view, "text", cx);
        assert_eq!(at(&view, cx), (5, Some(3)));
        search(&view, "undo", cx);
        assert_eq!(at(&view, cx), (5, None));
    }

    /// The page's reset puts back the page's settings the search shows, and no others.
    #[gpui_kit::test]
    fn reset_puts_back_what_is_shown(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        show(&view, EDITOR, cx);
        assert!(found("reset", cx).is_none());
        cx.update(|_, cx| {
            AppSettings::set(cx, |s| {
                s.default_zoom = Zoom::FitWidth;
                s.source_font = "Fira Code".into();
                s.terminal_font = "Fira Code".into();
                s.terminal_font_size = 20.0;
                s.line_numbers = false;
                s.autosave = false;
            })
        });
        draw(cx);
        search(&view, "font", cx);
        click("reset", cx);
        let now = |cx: &mut VisualTestContext| cx.update(|_, cx| AppSettings::get(cx).clone());
        let s = now(cx);
        assert_eq!((s.source_font.as_str(), s.line_numbers), ("", false));
        search(&view, "", cx);
        click("reset", cx);
        let others = AppSettings {
            autosave: false,
            ..AppSettings::default()
        };
        assert_eq!(now(cx), others);
    }

    /// A number is typed, kept in its range, and stepped with the buttons and the arrow keys.
    #[gpui_kit::test]
    fn numbers_are_typed_and_stepped(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let delay =
            |cx: &mut VisualTestContext| cx.update(|_, cx| AppSettings::get(cx).autosave_delay);
        const ROW: &str = "Auto-save delay (seconds)";
        type_in(ROW, "2.5", cx);
        assert_eq!(delay(cx), 2.5);
        press("up", cx);
        assert_eq!(delay(cx), 3.0);
        press("pagedown", cx);
        assert_eq!(delay(cx), 0.5, "ten steps end at the least");
        press("down", cx);
        assert_eq!(delay(cx), 0.5);
        click_at(&format!("control-{ROW}"), 14.0, cx);
        assert_eq!(delay(cx), 1.0);
        type_in(ROW, "600", cx);
        assert_eq!(delay(cx), 60.0);
        // the page's reset reaches the field: a step goes on from the default
        cx.update(|_, cx| AppSettings::set(cx, |s| s.autosave_delay = 1.0));
        draw(cx);
        press("up", cx);
        assert_eq!(delay(cx), 1.5);
        // it takes no keys while auto-save is off
        cx.update(|_, cx| AppSettings::set(cx, |s| s.autosave = false));
        draw(cx);
        type_in(ROW, "9", cx);
        assert_eq!(delay(cx), 1.5);
        assert_eq!(at(&view, cx).0, GENERAL);
    }

    /// A text setting follows what is typed, trimmed; a switch, a list and segments what is
    /// clicked.
    #[gpui_kit::test]
    fn the_controls_set_their_settings(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let now = |cx: &mut VisualTestContext| cx.update(|_, cx| AppSettings::get(cx).clone());
        show(&view, FILES, cx);
        type_in("Hide files matching", " *.aux ", cx);
        assert_eq!(now(cx).hide_files, "*.aux");
        click("control-Show hidden files", cx);
        assert!(now(cx).show_hidden_files);
        click("control-Outline depth", cx);
        press("down", cx);
        press("enter", cx);
        assert_eq!(now(cx).outline_depth, OutlineDepth::Paragraphs);
        click("page-Appearance", cx);
        click_at("control-Theme", 20.0, cx);
        assert_eq!(now(cx).theme, "dark");
    }

    /// A font picked in the list is the setting; the first item empties it.
    #[gpui_kit::test]
    fn picking_a_font_sets_it(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        show(&view, EDITOR, cx);
        cx.update(|_, cx| AppSettings::set(cx, |s| s.source_font = "Gone Mono".into()));
        search(&view, "source font", cx);
        let font = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| AppSettings::get(cx).source_font.clone())
        };
        for (typed, want) in [(crate::ui::MONO, ""), ("nothing like it", "")] {
            type_in("Source font", typed, cx);
            press("enter", cx);
            assert_eq!(font(cx), want);
            press("escape", cx);
        }
    }

    /// The terminal's font and size are its own: the source keeps what it has.
    #[gpui_kit::test]
    fn the_terminals_font_is_not_the_sources(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        show(&view, EDITOR, cx);
        let before = AppSettings {
            source_font: "Gone Mono".into(),
            terminal_font: "Gone Mono".into(),
            ..AppSettings::default()
        };
        cx.update(|_, cx| AppSettings::set(cx, |s| *s = before.clone()));
        search(&view, "terminal", cx);
        type_in("Terminal font", "built-in", cx);
        press("enter", cx);
        type_in("Terminal font size", "20", cx);
        let after = AppSettings {
            terminal_font: "".into(),
            terminal_font_size: 20.0,
            ..before
        };
        assert_eq!(cx.update(|_, cx| AppSettings::get(cx).clone()), after);
    }

    /// A row's key, clicked, takes the next one pressed; another command's asks first.
    #[gpui_kit::test]
    fn a_shortcut_is_recorded(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        search(&view, "bold", cx);
        let field = view.read_with(cx, |view, _| view.search.clone());
        cx.update(|window, cx| focus(&field, window, cx));
        let key = |id: &str, cx: &mut VisualTestContext| {
            cx.update(|_, cx| AppSettings::get(cx).shortcuts.get(id).cloned())
        };
        click("sc-bold", cx);
        // a plain key is not one, nor typed in the search (⌃⌥K is no command's on any platform)
        press("x", cx);
        press("ctrl-alt-k", cx);
        assert_eq!(key("bold", cx).as_deref(), Some("ctrl-alt-k"));
        click("sc-bold", cx);
        press("escape", cx);
        press("ctrl-alt-x", cx);
        assert_eq!(key("bold", cx).as_deref(), Some("ctrl-alt-k"));
        let italic = keymap::platform_key("cmd-i");
        click("sc-bold", cx);
        press(&italic, cx);
        assert_eq!(key("bold", cx).as_deref(), Some("ctrl-alt-k"));
        click("sc-replace-bold", cx);
        assert_eq!(key("bold", cx), Some(italic));
        assert_eq!(key("italic", cx).as_deref(), Some(""));
        click("sc-reset-bold", cx);
        assert_eq!(key("bold", cx), None);
        assert_eq!(field.read_with(cx, |f, _| f.text().to_string()), "bold");
        // an editing key stays what it is, and says so until another is pressed; Backspace
        // leaves the command none
        click("sc-bold", cx);
        for fixed in ["cmd-c", "cmd-v", "cmd-z", "cmd-shift-left"] {
            press(&keymap::platform_key(fixed), cx);
            assert_eq!(key("bold", cx), None, "{fixed}");
            assert!(cx.debug_bounds("sc-refused").is_some(), "{fixed}");
        }
        press("ctrl-alt-k", cx);
        assert!(cx.debug_bounds("sc-refused").is_none());
        assert_eq!(key("bold", cx).as_deref(), Some("ctrl-alt-k"));
        click("sc-bold", cx);
        press("backspace", cx);
        assert_eq!(key("bold", cx).as_deref(), Some(""));
    }

    /// A key waited for and never pressed takes none of those typed elsewhere: in another window,
    /// in the search, on another page or in Settings opened again.
    #[gpui_kit::test]
    fn a_shortcut_left_half_recorded_takes_no_other_keys(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let other = cx.cx.add_window(SettingsView::new);
        let other = &mut VisualTestContext::from_window(other.into(), &cx.cx);
        draw(other);
        let written = other.update(|window, cx| {
            let view = window.root::<SettingsView>().unwrap().unwrap();
            let field = view.read(cx).search.clone();
            focus(&field, window, cx);
            field
        });
        let bold = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| AppSettings::get(cx).shortcuts.get("bold").cloned())
        };
        let text = |cx: &mut VisualTestContext| written.read_with(cx, |f, _| f.text().to_string());
        search(&view, "bold", cx);
        click("sc-bold", cx);
        other.simulate_input("abc");
        press("backspace", other);
        assert_eq!((text(other).as_str(), bold(cx)), ("ab", None));
        press("ctrl-alt-k", cx);
        assert_eq!(bold(cx), None, "it is over");

        // back to the search, to look for another
        let field = view.read_with(cx, |view, _| view.search.clone());
        cx.update(|window, cx| focus(&field, window, cx));
        click("sc-bold", cx);
        cx.simulate_click(point(px(110.0), px(50.0)), Modifiers::default());
        press("end", cx);
        cx.simulate_input("er");
        assert_eq!(field.read_with(cx, |f, _| f.text().to_string()), "bolder");

        search(&view, "bold", cx);
        click("sc-bold", cx);
        search(&view, "", cx);
        show(&view, GENERAL, cx);
        press("ctrl-alt-k", cx);
        assert_eq!(bold(cx), None, "another page");

        search(&view, "bold", cx);
        click("sc-bold", cx);
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
        let again = cx.cx.add_window(SettingsView::new);
        let again = &mut VisualTestContext::from_window(again.into(), &cx.cx);
        draw(again);
        press("ctrl-alt-k", again);
        assert_eq!(bold(other), None, "opened again");
    }

    /// Tab goes from the search to the pages' names, one stop with the arrow keys inside, and through
    /// all of a page's controls; it applies what is typed in one.
    #[gpui_kit::test]
    fn tab_reaches_every_control(cx: &mut TestAppContext) {
        use crate::ui::tab::walk::{at as on, press, walk};
        const PAGES: [&[&str]; 5] = [
            &[
                "On launch",
                "Recent projects kept",
                "Auto-save",
                "Auto-save delay (seconds)",
                "Compile when quitting",
                "Open the PDF after export",
                "Export the PDF when quitting",
            ],
            &[
                "System",
                "Interface font size",
                "Dark pages",
                "Blinking caret",
                "Show ribbon tools",
                "Show sidebar",
            ],
            &[
                "Open files at",
                "Visual",
                "Live formula preview",
                r"Enter makes a gap with \\\\ (no first-line indent), not a paragraph",
                "Underline misspelled words",
                "Typing \\ opens the source",
                "Pinch to zoom",
                "Source font",
                "Source font size",
                "Source box font",
                "Line numbers",
                "Soft wrap",
                "Autocomplete",
                "Terminal font",
                "Terminal font size",
                "Match case by default",
            ],
            &["Show hidden files", "Hide files matching", "Outline depth"],
            &[
                "rtex binary",
                "Choose…",
                "TeX folder",
                "Choose…",
                "Download rtex automatically",
                "Paragraph time limit (ms)",
                "Reuse drawn pictures",
                "Diagnostics folder",
                "Choose…",
                "Clear",
            ],
        ];
        let (view, cx) = open(cx);
        cx.update(|window, _| window.activate_window());
        press("tab", cx);
        for (page, controls) in PAGES.into_iter().enumerate() {
            for h in [620.0, 480.0] {
                cx.simulate_resize(size(px(720.0), px(h)));
                show(&view, page, cx);
                let stops = walk(cx).unwrap();
                assert_eq!(stops[..2], ["Search settings", "General"]);
                // (only the Mac has a checker)
                let spelling = |c: &&str| *c != "Underline misspelled words";
                let controls = controls.iter().copied();
                let controls = controls.filter(|c| cfg!(target_os = "macos") || spelling(c));
                assert_eq!(stops[2..], controls.collect::<Vec<_>>());
            }
        }
        show(&view, 5, cx);
        let shortcuts = keymap::commands().len();
        assert_eq!(walk(cx).unwrap().len(), 2 + shortcuts);

        show(&view, 1, cx);
        ["tab", "up", "enter"].iter().for_each(|key| press(key, cx));
        assert_eq!(on(cx), "Keyboard shortcuts");
        assert_eq!(at(&view, cx), (5, None));
        while on(cx) != "General" {
            press("up", cx);
        }
        ["enter", "tab", "tab"]
            .iter()
            .for_each(|key| press(key, cx));
        assert_eq!(
            (on(cx).as_str(), at(&view, cx)),
            ("Recent projects kept", (0, None))
        );
        cx.simulate_input("7");
        press("tab", cx);
        assert_eq!(on(cx), "Auto-save");
        let before = cx.update(|_, cx| AppSettings::get(cx).clone());
        press("space", cx);
        let after = cx.update(|_, cx| AppSettings::get(cx).clone());
        assert_eq!(before.recent_kept, 7);
        assert_ne!(before.autosave, after.autosave);
    }

    /// The controls, with their 3 px focus rings, stay clear of the scrollbar's track, which
    /// covers the page's right edge while it shows.
    #[gpui_kit::test]
    fn focus_rings_clear_the_scrollbar(cx: &mut TestAppContext) {
        let (_, cx) = open(cx);
        for ui in [10.0, 16.0, 24.0] {
            cx.update(|_, cx| AppSettings::set(cx, |s| s.ui_font_size = ui));
            draw(cx);
            let row = row("Auto-save", cx).expect("the row");
            // the page's card ends 8 px before the window
            let track = px(860.0 - 8.0) - gpui_kit::base::Scrollbar::width();
            assert!(row.right() + px(3.0) < track, "at {ui} px: {row:?}");
        }
    }
}
