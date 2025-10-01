use xtask::main_with_args;

fn main() {
    let args = std::env::args().skip(1);
    main_with_args("cargo xtask", args).unwrap();
}
