mod api;
mod app;
mod clients;
#[cfg(test)]
mod fonts;
mod i18n;
mod jobs;
#[cfg(test)]
mod mock;
mod mcp;
mod profiles;
mod server;
mod sessions;
mod usage;
mod update;

fn main() {
    // Headless runs move large values through deep frames; a debug build gives every move its
    // own stack slot and overflows Windows' 1 MB main-thread stack. A windowed run must keep the
    // event loop on the main thread (winit requires it), so only headless runs move to a
    // roomier thread.
    #[cfg(all(windows, debug_assertions))]
    if rune::tooling::is_headless() {
        std::thread::Builder::new()
            .name("cliproxy-gui".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(app::run)
            .expect("spawn the app thread")
            .join()
            .expect("the app thread finishes");
        return;
    }
    app::run();
}
