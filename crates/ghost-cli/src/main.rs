fn main() {
    println!("ghost {} ({})", env!("CARGO_PKG_VERSION"), option_env!("GHOST_GIT_SHA").unwrap_or("dev"));
}
