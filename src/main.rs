use ncm_decoder::decoder;


fn main() {
    let file = std::env::args().nth(1).expect("Usage: <program> <file>");

    decoder::decode(&file).expect("Failed to decode the file");
}
