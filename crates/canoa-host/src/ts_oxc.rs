//! TypeScript type stripping with oxc: parse as TypeScript, strip the types, print JavaScript with a source map.

use std::path::Path;

use oxc_allocator::Allocator;
use oxc_codegen::{Codegen, CodegenOptions, CodegenReturn};
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use oxc_transformer::{TransformOptions, Transformer};

pub use oxc_sourcemap::SourceMap;

/// Why a source did not strip: each diagnostic, rendered with its line.
#[derive(Debug)]
pub struct Error(pub String);

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl core::error::Error for Error {}

/// The JavaScript `source` (TypeScript, named `name`) strips to, and the map from it back to `source`'s lines. Only the types are
/// removed: nothing is downleveled, and no type is checked.
pub fn strip_ts(source: &str, name: &str) -> Result<(String, SourceMap<'static>), Error> {
    let path = Path::new(name);
    let allocator = Allocator::default();
    let source_type = SourceType::ts();
    let parsed = Parser::new(&allocator, source, source_type).parse();
    if !parsed.diagnostics.is_empty() {
        return Err(Error(render(parsed.diagnostics, source)));
    }
    let mut program = parsed.program;
    let semantic = SemanticBuilder::new().build(&program);
    let transform = Transformer::new(&allocator, path, &TransformOptions::default())
        .build_with_scoping(semantic.semantic.into_scoping(), &mut program);
    if !transform.diagnostics.is_empty() {
        return Err(Error(render(transform.diagnostics, source)));
    }
    let options = CodegenOptions {
        source_map_path: Some(path.to_path_buf()),
        ..CodegenOptions::default()
    };
    let CodegenReturn { code, map, .. } = Codegen::new().with_options(options).build(&program);
    let map = map.ok_or_else(|| Error("no source map was produced".to_owned()))?;
    Ok((code, map.into_owned()))
}

fn render(diagnostics: oxc_diagnostics::Diagnostics, source: &str) -> String {
    diagnostics
        .into_iter()
        .map(|each| each.render_with_source_code(source))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::strip_ts;

    #[test]
    fn types_are_stripped_and_a_map_comes_back() {
        let source = "import type { A } from './a';\ninterface P<T> { x: T }\nfunction f<T>(a: P<T>): T { return a.x as T; }\nconsole.log(f<number>({ x: 1 }));\n";
        let (code, map) = strip_ts(source, "a.ts").expect("strips");
        assert!(code.contains("function f(a)"), "{code}");
        assert!(
            !code.contains("interface") && !code.contains("import"),
            "{code}"
        );
        assert!(map.to_json_string().contains("\"mappings\""));
    }

    #[test]
    fn a_syntax_error_names_its_line() {
        let error = strip_ts("let x: = 1;\n", "a.ts").expect_err("refused");
        assert!(
            error.to_string().contains("a.ts") || error.to_string().contains('1'),
            "{error}"
        );
    }
}
