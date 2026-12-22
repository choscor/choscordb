#[cfg(unix)]
fn run() -> Result<(), String> {
    use choscordb_crash_tests::{acknowledge, documents, engine};
    use std::path::PathBuf;

    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [scenario, folder, answers, seed] = arguments.as_slice() else {
        return Err("usage: crash_worker <engine|document kind> <folder> <answers> <seed>".into());
    };
    let (folder, answers) = (PathBuf::from(folder), PathBuf::from(answers));
    let seed = seed.parse().map_err(|_| "the seed must be a number")?;
    let answer = |index, outcome: &Result<(), String>| {
        acknowledge::write(&answers, index, outcome).map_err(|error| error.to_string())
    };
    match scenario.as_str() {
        "engine" => {
            let mut session = engine::Session::open(&folder).map_err(|error| error.to_string())?;
            let steps = engine::plan(seed);
            for (index, step) in steps.iter().enumerate() {
                answer(index, &session.run(step))?;
            }
            answer(steps.len(), &session.saved().map(|_| ()))
        }
        name => {
            let kind = documents::Kind::from_name(name).ok_or("the scenario is unknown")?;
            let [_, step] = documents::plan(kind, seed);
            answer(0, &documents::run(&folder, step))
        }
    }
}

#[cfg(not(unix))]
fn run() -> Result<(), String> {
    Err("crash_worker needs Linux".into())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
