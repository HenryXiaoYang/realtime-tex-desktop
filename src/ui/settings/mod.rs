// App settings: kept as a GPUI global, saved as JSON in
// <app data>/Realtime Tex Desktop/settings.json (~/Library/Application Support on the Mac), and edited in the Settings
// window (⌘,).
mod fields;
mod model;
mod pages;
mod rows;
mod window;

pub use model::*;
pub use window::SettingsView;
