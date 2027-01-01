use std::path::{Path, PathBuf};

use coqui_acp_api::guatiao::{List, Map};
use guatiao_bridge::Engine as _;
use guatiao_source_js::JsEngine;

use super::{locate, strip};

fn prepare(config: &Map, home: &Path) -> Result<Option<Map>, String> {
    super::prepare(config, home, &JsEngine::MANIFESTS, None)
}

/// A folder of this test's own, removed when the test ends.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = crate::test_isolation::temp_dir()
            .join(format!("canoa-ts-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        Self(folder)
    }

    fn write(&self, relative: &str, text: &str) -> PathBuf {
        let file = self.0.join(relative);
        std::fs::create_dir_all(file.parent().expect("a parent")).expect("a folder");
        std::fs::write(&file, text).expect("a file");
        file
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `text` with its backslashes as slashes, so paths written either way compare.
fn slashed(text: &str) -> String {
    text.replace('\\', "/")
}

fn refused(source: &str) -> String {
    match strip(source, "a.ts") {
        Ok(stripped) => panic!("stripped, to {}", stripped.code),
        Err(error) => error.to_string(),
    }
}

#[test]
fn types_are_stripped_and_a_map_comes_back() {
    let source = "import type { A } from './a';\ninterface P<T> { x: T }\nfunction f<T>(a: P<T>): T { return a.x as T; }\nconsole.log(f<number>({ x: 1 }));\n";
    let stripped = strip(source, "a.ts").expect("strips");
    assert!(stripped.code.contains("function f(a)"), "{}", stripped.code);
    assert!(
        !stripped.code.contains("interface") && !stripped.code.contains("import"),
        "{}",
        stripped.code
    );
    assert!(stripped.map.to_json_string().contains("\"mappings\""));
}

#[test]
fn what_leaves_nothing_behind_is_accepted() {
    let source = "declare enum D { A }\ndeclare namespace N { enum E { A } }\nnamespace Types { export interface I { a: number } export type T = I; }\nabstract class C { abstract f(): void; private x?: number; constructor(a: number, b?: string) {} }\ndeclare module 'm' { enum E { A } }\nexport {};\n";
    strip(source, "a.ts").expect("strips");
}

#[test]
fn a_syntax_error_names_its_file_line_and_column() {
    let error = refused("const a = 1;\nlet x: = 1;\n");
    assert!(error.starts_with("a.ts:2:"), "{error}");
}

#[test]
fn an_enum_is_refused_with_its_line() {
    let error = refused("const a = 1;\n\nenum Mode { Ask, Code }\n");
    assert!(error.starts_with("a.ts:3:1: `enum`"), "{error}");
    let error = refused("const enum Mode { Ask }\n");
    assert!(error.starts_with("a.ts:1:1: `const enum`"), "{error}");
}

#[test]
fn a_namespace_that_holds_values_is_refused_with_its_line() {
    let error = refused("interface I {}\nnamespace N {\n  export const x = 1;\n}\n");
    assert!(
        error.starts_with("a.ts:2:1: a `namespace` that holds values"),
        "{error}"
    );
    let error = refused("namespace A.B { export function f() {} }\n");
    assert!(error.contains("a `namespace` that holds values"), "{error}");
}

#[test]
fn a_parameter_property_is_refused_with_its_line() {
    let error = refused("class A {\n  constructor(\n    public name: string,\n  ) {}\n}\n");
    assert!(
        error.starts_with("a.ts:3:5: a parameter property"),
        "{error}"
    );
    assert!(
        refused("class A { constructor(readonly a: number) {} }").contains("a parameter property")
    );
}

#[test]
fn a_decorator_is_refused_with_its_line() {
    let error = refused("function d(c: unknown) {}\n\n@d\nclass A {}\n");
    assert!(error.starts_with("a.ts:3:1: a decorator"), "{error}");
}

#[test]
fn export_equals_is_refused_with_its_line() {
    let error = refused("const a = 1;\nexport = a;\n");
    assert!(error.starts_with("a.ts:2:1: `export =`"), "{error}");
}

#[test]
fn import_equals_is_refused_with_its_line() {
    let error = refused("\nimport fs = require('fs');\n");
    assert!(error.starts_with("a.ts:2:1: `import x = ...`"), "{error}");
}

#[test]
fn every_refusal_in_a_file_is_reported() {
    let error = refused("enum A { X }\nenum B { Y }\n");
    assert!(
        error.contains("a.ts:1:1:") && error.contains("a.ts:2:1:"),
        "{error}"
    );
}

fn config_of(dirs: &[&Path]) -> Map {
    let mut config = Map::new();
    config.set(
        "dirs",
        List::from_iter(dirs.iter().map(|dir| dir.to_string_lossy().into_owned())),
    );
    config
}

fn manifest(main: &str) -> String {
    format!(
        "type = \"js\"\nname = \"lib\"\nmain = \"{main}\"\nkinds = []\npaths = [\".\", \"../shared\"]\n"
    )
}

fn manifests_of(config: &Map) -> Vec<String> {
    guatiao_bridge::text_list(config, "manifests").expect("a list")
}

#[test]
fn a_library_with_javascript_only_is_left_as_it_is() {
    let folder = Folder::new("plain");
    folder.write("libs/lib/lib.guatiao", &manifest("lib.js"));
    folder.write("libs/lib/lib.js", "export const a = 1;\n");
    let config = config_of(&[&folder.0.join("libs")]);
    let prepared = prepare(&config, &folder.0.join("home")).expect("prepares");
    assert!(prepared.is_none());
    assert!(!folder.0.join("home").exists());
}

#[test]
fn a_typescript_library_is_read_from_a_copy_with_its_types_stripped() {
    let folder = Folder::new("copy");
    folder.write("libs/lib/lib.guatiao", &manifest("lib.ts"));
    folder.write(
        "libs/lib/lib.ts",
        "import { shared } from '../shared/shared.mts';\nexport const a: number = shared;\n",
    );
    folder.write(
        "libs/shared/shared.mts",
        "export const shared: number = 1 as number;\n",
    );
    folder.write("libs/lib/notes.js", "export const kept = true;\n");
    let home = folder.0.join("home");
    let config = config_of(&[&folder.0.join("libs")]);
    let prepared = prepare(&config, &home)
        .expect("prepares")
        .expect("a library with TypeScript is copied");
    let manifests = manifests_of(&prepared);
    assert_eq!(manifests.len(), 1, "{manifests:?}");
    let manifest = PathBuf::from(&manifests[0]);
    assert!(
        manifest.starts_with(home.join("typescript")),
        "{manifest:?}"
    );
    let copy = manifest.parent().expect("a folder");
    let lib = std::fs::read_to_string(copy.join("lib.ts")).expect("the entry");
    assert!(!lib.contains(": number"), "{lib}");
    assert!(lib.contains("export const a = shared"), "{lib}");
    let shared =
        std::fs::read_to_string(copy.join("../shared/shared.mts")).expect("the shared file");
    assert!(!shared.contains("as number"), "{shared}");
    assert_eq!(
        std::fs::read_to_string(copy.join("notes.js")).expect("a script"),
        "export const kept = true;\n"
    );
    // The same files make the same copy, which is not written again.
    let written = std::fs::metadata(&manifest)
        .and_then(|m| m.modified())
        .expect("a time");
    let again = prepare(&config, &home).expect("prepares").expect("a copy");
    assert_eq!(manifests_of(&again), manifests);
    assert_eq!(
        std::fs::metadata(&manifest)
            .and_then(|m| m.modified())
            .expect("a time"),
        written
    );
    // A changed file makes a copy of its own.
    folder.write(
        "libs/shared/shared.mts",
        "export const shared: number = 2 as number;\n",
    );
    let changed = prepare(&config, &home).expect("prepares").expect("a copy");
    assert_ne!(manifests_of(&changed), manifests);
}

#[test]
fn a_file_that_cannot_be_stripped_refuses_to_load_with_the_reason() {
    let folder = Folder::new("refused");
    folder.write("libs/lib/lib.guatiao", &manifest("lib.ts"));
    folder.write("libs/lib/lib.ts", "const a = 1;\n\nenum Mode { Ask }\n");
    let config = config_of(&[&folder.0.join("libs")]);
    let prepared = prepare(&config, &folder.0.join("home"))
        .expect("prepares")
        .expect("a copy");
    let copy = PathBuf::from(&manifests_of(&prepared)[0]);
    let module = std::fs::read_to_string(copy.parent().expect("a folder").join("lib.ts"))
        .expect("the module");
    assert!(module.starts_with("throw new Error("), "{module}");
    // The reason names the file as the person wrote it, and its line.
    assert!(
        module.contains("lib.ts:3:1: `enum` is not erasable"),
        "{module}"
    );
}

#[test]
fn a_position_in_the_copy_is_written_as_the_typescripts() {
    let folder = Folder::new("locate");
    folder.write("libs/lib/lib.guatiao", &manifest("lib.ts"));
    let original = folder.write(
        "libs/lib/lib.ts",
        "interface Shape {\n  name: string;\n}\n\nexport function area(shape: Shape): number {\n  return shape.name.length;\n}\n",
    );
    let config = config_of(&[&folder.0.join("libs")]);
    let prepared = prepare(&config, &folder.0.join("home"))
        .expect("prepares")
        .expect("a copy");
    let copy = PathBuf::from(&manifests_of(&prepared)[0]);
    let copy = copy.parent().expect("a folder");
    let code = std::fs::read_to_string(copy.join("lib.ts")).expect("the module");
    let (line, column) = code
        .lines()
        .enumerate()
        .find_map(|(line, text)| text.find("shape.name").map(|column| (line + 1, column + 1)))
        .expect("the statement is in the output");
    let message = format!(
        "lib: TypeError: cannot read property 'length' (at {}:{line}:{column})",
        copy.join("lib.ts").display()
    );
    let located = locate(&message);
    // In the TypeScript it is on line 6, after two spaces and `return `.
    assert_eq!(
        slashed(&located),
        slashed(&format!(
            "lib: TypeError: cannot read property 'length' (at {}:6:10)",
            original.display()
        )),
        "{code}"
    );
    // A path with no position becomes the original path alone.
    assert_eq!(
        slashed(&locate(&format!(
            "{} exports no Provider",
            copy.join("lib.ts").display()
        ))),
        slashed(&format!("{} exports no Provider", original.display()))
    );
}
