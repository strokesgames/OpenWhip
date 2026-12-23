#![windows_subsystem = "windows"]

fn main() {
    #[cfg(windows)]
    openwhip::win::app::run();
}
