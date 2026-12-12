//! Shaded sketches shipped with the CLI for offline playback and editing.
macro_rules! sketches {
    ($($name:literal),+ $(,)?) => {
        &[$(($name, include_str!(concat!("../../../examples/gallery/shaded/", $name, ".js")))),+]
    };
}

const EXAMPLES: &[(&str, &str)] = sketches!(
    "bar-chart",
    "cat-seesaw",
    "git-merge",
    "http-request",
    "ironworks",
    "job-queue",
    "kite",
    "loading",
    "loom",
    "planet",
    "rain-city",
    "title-card",
);

pub fn source(name: &str) -> Result<&'static str, String> {
    EXAMPLES
        .iter()
        .find(|(id, _)| *id == name)
        .map(|(_, source)| *source)
        .ok_or_else(|| format!("unknown example '{name}'. Run 'easel example' to list the names."))
}

pub fn print(args: &[String]) -> Result<(), String> {
    match args {
        [] => {
            for (id, _) in EXAMPLES {
                println!("{id}");
            }
        }
        [id] => print!("{}", source(id)?),
        _ => return Err("usage: easel example [name]".into()),
    }
    Ok(())
}
