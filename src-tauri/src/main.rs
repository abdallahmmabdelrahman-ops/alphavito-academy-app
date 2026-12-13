// Alphavito Academy desktop app (Windows and macOS). The app itself is in lib.rs, which the Android
// app shares.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    alphavito_academy_lib::run()
}
