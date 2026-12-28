// The Settings window: its title bar over the pages.
use super::pages::pages;
use crate::ui::palette;
use crate::ui::setting::Settings;
use crate::ui::workspace::CloseTab;
use gpui_kit::component::{ActiveTheme, TitleBar};
use gpui_kit::*;

/// The Settings window; focused as it opens, so its keys (⌘W) reach it before anything is
/// clicked.
pub struct SettingsView(FocusHandle);

impl SettingsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self(focus)
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // a drawn title bar, so it follows the theme like the main window's
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .track_focus(&self.0)
            // ⌘W closes this window as it closes any
            .on_action(|_: &CloseTab, window, _| window.remove_window())
            .child(
                TitleBar::new()
                    .child(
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
                    )
                    .bg(cx.theme().title_bar)
                    .border_color(cx.theme().title_bar_border),
            )
            .child(
                div().flex_1().min_h_0().child(
                    Settings::new("settings")
                        // solid: a translucent theme sidebar is the workspace's glass alone
                        .sidebar_style(
                            &gpui_kit::StyleRefinement::default().bg(palette::backdrop(cx.theme())),
                        )
                        .pages(pages(cx)),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::SettingsView;
    use crate::ui::settings::model::AppSettings;
    use crate::ui::settings::pages::tests::OnPage;
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt;

    /// ⌘W closes the Settings window, as it closes any window, and no other.
    #[gpui_kit::test]
    fn cmd_w_closes_the_settings_window(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
            crate::ui::keymap::bind_all(cx);
        });
        let other = cx.add_window(|_, _| OnPage(0));
        let (_, vcx) = cx.add_window_view(SettingsView::new);
        vcx.run_until_parked();
        assert_eq!(vcx.update(|_, cx| cx.windows().len()), 2);
        vcx.update(|window, cx| window.press(&crate::ui::keymap::platform_key("cmd-w"), cx));
        vcx.run_until_parked();
        let left = cx.update(|cx| cx.windows());
        assert_eq!(left, [*other]);
    }
}
