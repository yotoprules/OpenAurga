//! Applies the change to a whole H.264 file: sps IN OUT
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let d = std::fs::read(&a[1]).unwrap();
    std::fs::write(&a[2], openaurga_proto::sps::without_reordering(&d).expect("no parameter set")).unwrap();
}
