// App settings: kept as a GPUI global, saved as JSON in
// <app data>/Realtime Tex Desktop/settings.json (~/Library/Application Support on the Mac), and edited in the Settings
// window (⌘,), built with ui/setting, our copy of gpui-kit's settings widget.
mod fields;
mod model;
mod pages;
mod window;

#[cfg(test)]
pub(crate) use fields::{ACCENTS, THEME_GREEN};
pub use model::*;
pub use window::SettingsView;
