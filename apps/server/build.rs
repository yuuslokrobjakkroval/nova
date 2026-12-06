// The browser UI is the desktop app's React build, embedded by rust-embed (src/web.rs).
fn main() {
    let dist = std::path::Path::new("../desktop/frontend/dist");
    println!("cargo:rerun-if-changed=../desktop/frontend/dist");
    if !dist.join("index.html").exists() {
        println!("cargo:warning=apps/desktop/frontend/dist is missing: run `npm install && npm run build` there first, or the server has no web UI");
        let _ = std::fs::create_dir_all(dist);
    }
}
