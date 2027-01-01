use std::collections::BTreeSet;
use std::path::Path;
use std::{fs, io};

/// What a program has beside its verbs, as the contract tells pack authors too.
const ONEIRON_SDK_DTS: &str = include_str!("../../../../contracts/sdk/oneiron.d.ts");

/// The SDK less each global of one line that `declarations` declares itself. TypeScript refuses a
/// second `const` of a name even where the types agree, and of a function declared twice it no
/// longer tells what is wrong with a call.
fn sdk_beside(declarations: &str) -> String {
    let own: BTreeSet<&str> = globals(declarations).collect();
    let kept =
        |line: &&str| !line.ends_with(";\n") || !globals(line).any(|name| own.contains(name));
    ONEIRON_SDK_DTS.split_inclusive('\n').filter(kept).collect()
}

/// The names that `declarations` declares for the whole project.
fn globals(declarations: &str) -> impl Iterator<Item = &str> {
    declarations.split("declare ").skip(1).filter_map(|rest| {
        let (_kind, name) = rest.split_once(' ')?;
        name.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .next()
    })
}

pub(super) fn write_project(run: &Path, declarations: &str, program: &str) -> io::Result<()> {
    // As a module a program may await at its top, and its own names are not the globals'.
    let config = r#"{
        "compilerOptions": {
            "target":"ES2022", "module":"ES2022", "moduleDetection":"force", "types":[]
        },
        "files": ["oneiron-sdk.d.ts", "code-mode.d.ts", "program.ts"]
    }"#;
    fs::write(run.join("tsconfig.json"), config)?;
    fs::write(run.join("oneiron-sdk.d.ts"), sdk_beside(declarations))?;
    fs::write(run.join("code-mode.d.ts"), declarations)?;
    fs::write(run.join("program.ts"), program)
}
