//! Manual hardware check: `cargo run -p zeus-board --example blink -- <sketch dir> <arduino-cli dir>`
use std::path::PathBuf;
use zeus_board::{choose_port, ArduinoCli, compile, compile_and_upload, ensure_cores, list_ports, PortChoice};
use zeus_core::SystemRunner;

fn main() {
    let mut args = std::env::args().skip(1);
    let sketch = PathBuf::from(args.next().expect("sketch dir"));
    let tool_dirs = args.next().map(PathBuf::from).into_iter().collect();
    let system = SystemRunner { tool_dirs };
    let data = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("ZeusCode").join("board-data");

    ensure_cores(&system, &data).expect("cores");
    let runner = ArduinoCli::new(&system, &data);
    println!("cores OK");
    let ports = list_ports(&runner).expect("board list");
    match choose_port(ports) {
        PortChoice::One(p) => println!("upload: {:?}", compile_and_upload(&runner, &sketch, &p)),
        PortChoice::Many(v) => println!("several boards: {v:?}"),
        PortChoice::None => {
            compile(&runner, &sketch, "arduino:avr:nano").expect("compile");
            println!("no board connected: compiled only (arduino:avr:nano)");
        }
    }
}
