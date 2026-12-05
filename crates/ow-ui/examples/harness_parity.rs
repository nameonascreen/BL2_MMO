//! BL2_MMO fork: writes `ow_ui::harness::wrapper(movie)` to a file, to compare with tools/hud_harness_swf.py.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    std::fs::write(&a[2], ow_ui::harness::wrapper(&a[1])).unwrap();
}
