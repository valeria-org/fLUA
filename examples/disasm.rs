use fLUA::{Chunk, FmtFormatter, Formatter};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("usage: disasm <luac-or-luajit-chunk>")?;
    let bytes = std::fs::read(path)?;
    let chunk = Chunk::decode(&bytes)?;
    println!(
        "{:?}, {:?}, root prototype {}",
        chunk.header().version,
        chunk.header().endianness,
        chunk.root_index()
    );
    for (index, prototype) in chunk.prototypes().iter().enumerate() {
        println!(
            "\nprototype {index} ({} parameters, {} stack slots)",
            prototype.num_params, prototype.max_stack_size
        );
        for instruction in prototype.instructions() {
            let mut text = String::new();
            FmtFormatter::new().format(instruction, &mut text)?;
            println!(
                "  {:04x}  {:08x}  {text}",
                instruction.ip(),
                instruction.word()
            );
        }
    }
    Ok(())
}
