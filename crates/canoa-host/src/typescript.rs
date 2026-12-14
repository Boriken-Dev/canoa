//! Providers written in TypeScript, for the JavaScript source the host carries.
//!
//! QuickJS runs JavaScript, so before a library reaches the source its `.ts` and `.mts` files are stripped of their types (oxc),
//! and the library, with its code files, is kept as a copy under the host's home that the source reads. Only erasable syntax is
//! accepted, as Node's own type stripping accepts it: what has to be rewritten to run (`enum`, a `namespace` that holds values,
//! parameter properties, `import x = require()`, `export =`) or that QuickJS cannot parse (decorators) is refused, with the file,
//! line and column. No type is checked: that is the author's editor and `tsc`.
//!
//! A copy is named by the library's id and a digest of its files, so a library whose files did not change is not stripped again,
//! and each stripped file has its source map beside it for [`locate`], which writes the positions in a message back as the
//! TypeScript's.

use alloc::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use coqui_acp_api::guatiao::library::Host;
use coqui_acp_api::guatiao::{List, Map};
use guatiao_bridge::manifest::{self, Found, ManifestFormat};
use guatiao_bridge::text_list;
use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Declaration, Decorator, FormalParameter, ImportOrExportKind, Statement, TSEnumDeclaration,
    TSExportAssignment, TSExternalModuleDeclaration, TSGlobalDeclaration,
    TSImportEqualsDeclaration, TSNamespaceDeclaration, TSNamespaceDeclarationBody,
};
use oxc_ast_visit::{Visit, walk};
use oxc_codegen::{Codegen, CodegenOptions, CodegenReturn};
use oxc_diagnostics::Diagnostics;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::{GetSpan as _, SourceType, Span};
use oxc_transformer::{TransformOptions, Transformer};

pub use oxc_sourcemap::SourceMap;

/// Names the stripper in the digest of a library's files: a copy made by another version of it is not reused.
const STRIPPER: &str = "oxc-0.160";

/// The extensions of the files of a library that are copied: its code, and the `package.json` that may name its entry.
const CODE: [&str; 5] = ["js", "mjs", "json", "ts", "mts"];

/// The most files one library's copy holds and how deep it looks, as the source's own stamp does: a library is a package, not a disk.
const MOST_FILES: usize = 10_000;
const DEEPEST: usize = 8;

/// Where the source map of a stripped file is kept, under the copy's folder, by the file's path.
const MAPS: &str = ".canoa-maps";

/// Written last in a copy: a folder without it was not finished.
const COMPLETE: &str = ".complete";

/// Why a source did not strip: each reason, with the file, line and column, on one line.
#[derive(Debug)]
pub struct Error(pub String);

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl core::error::Error for Error {}

/// A TypeScript file as JavaScript, and the map from the JavaScript's positions back to the TypeScript's.
pub struct Stripped {
    pub code: String,
    pub map: SourceMap<'static>,
}

/// The line and column (from 1) of the byte `offset` of `source`.
fn position(source: &str, offset: usize) -> (usize, usize) {
    let before = &source[..offset.min(source.len())];
    let line = before.matches('\n').count() + 1;
    let column = before
        .rsplit('\n')
        .next()
        .map_or(0, |last| last.chars().count())
        + 1;
    (line, column)
}

/// The JavaScript `source` (TypeScript, named `name`) strips to, and the map back to `source`'s lines. Only the types are removed:
/// nothing is downleveled and no type is checked, and syntax that is not erasable is refused.
///
/// # Errors
///
/// A syntax error or a refused construct, each as `name:line:column: why`, joined by `; `.
pub fn strip(source: &str, name: &str) -> Result<Stripped, Error> {
    let path = Path::new(name);
    let allocator = Allocator::default();
    let source_type = SourceType::ts().with_module(true);
    let parsed = Parser::new(&allocator, source, source_type).parse();
    if parsed.diagnostics.has_errors() {
        return Err(Error(render(&parsed.diagnostics, source, name)));
    }
    let mut program = parsed.program;
    let mut refusals = Refusals {
        source,
        name,
        found: Vec::new(),
    };
    refusals.visit_program(&program);
    if !refusals.found.is_empty() {
        return Err(Error(refusals.found.join("; ")));
    }
    let semantic = SemanticBuilder::new().build(&program);
    let transform = Transformer::new(&allocator, path, &TransformOptions::default())
        .build_with_scoping(semantic.semantic.into_scoping(), &mut program);
    if transform.diagnostics.has_errors() {
        return Err(Error(render(&transform.diagnostics, source, name)));
    }
    let options = CodegenOptions {
        source_map_path: Some(path.to_path_buf()),
        ..CodegenOptions::default()
    };
    let CodegenReturn { code, map, .. } = Codegen::new().with_options(options).build(&program);
    let map = map.ok_or_else(|| Error(format!("{name}: no source map was produced")))?;
    Ok(Stripped {
        code,
        map: map.into_owned(),
    })
}

fn render(diagnostics: &Diagnostics, source: &str, name: &str) -> String {
    diagnostics
        .errors()
        .map(|each| {
            let (line, column) = each
                .labels
                .first()
                .map_or((1, 1), |label| position(source, label.offset() as usize));
            format!("{name}:{line}:{column}: {}", each.message)
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The constructs a type stripper cannot just remove, found in a parsed file.
struct Refusals<'s> {
    source: &'s str,
    name: &'s str,
    found: Vec<String>,
}

impl Refusals<'_> {
    fn refuse(&mut self, span: Span, what: &str, instead: &str) {
        let (line, column) = position(self.source, span.start as usize);
        self.found.push(format!(
            "{}:{line}:{column}: {what} is not erasable TypeScript, so a provider cannot use it; {instead}",
            self.name
        ));
    }
}

/// Whether a statement in a namespace is only types, which a namespace that holds nothing else may have.
fn only_types(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::TSTypeAliasDeclaration(_) | Statement::TSInterfaceDeclaration(_) => true,
        Statement::TSNamespaceDeclaration(nested) => namespace_only_types(nested),
        Statement::TSExternalModuleDeclaration(_) => true,
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::TSTypeAliasDeclaration(_) | Declaration::TSInterfaceDeclaration(_) => true,
            Declaration::TSNamespaceDeclaration(nested) => namespace_only_types(nested),
            _ => false,
        },
        // `export { A }` inside a namespace names values and types alike: not types only.
        _ => false,
    }
}

/// Whether a `namespace` emits nothing: it is ambient, or holds only types.
fn namespace_only_types(namespace: &TSNamespaceDeclaration<'_>) -> bool {
    if namespace.declare {
        return true;
    }
    match &namespace.body {
        TSNamespaceDeclarationBody::TSNamespaceDeclaration(nested) => namespace_only_types(nested),
        TSNamespaceDeclarationBody::TSModuleBlock(block) => block.body.iter().all(only_types),
    }
}

impl<'a> Visit<'a> for Refusals<'_> {
    fn visit_ts_enum_declaration(&mut self, it: &TSEnumDeclaration<'a>) {
        // `declare enum` is a type and leaves nothing behind.
        if !it.declare {
            let what = if it.r#const { "`const enum`" } else { "`enum`" };
            self.refuse(
                it.span,
                what,
                "write a union of literals, or an object with `as const`",
            );
        }
    }

    fn visit_ts_namespace_declaration(&mut self, it: &TSNamespaceDeclaration<'a>) {
        if !namespace_only_types(it) {
            self.refuse(
                it.span,
                "a `namespace` that holds values",
                "use a module, or an object",
            );
        }
    }

    // `declare module 'm' { ... }` and `declare global { ... }` describe types and hold no code that runs.
    fn visit_ts_external_module_declaration(&mut self, _: &TSExternalModuleDeclaration<'a>) {}

    fn visit_ts_global_declaration(&mut self, _: &TSGlobalDeclaration<'a>) {}

    fn visit_formal_parameter(&mut self, it: &FormalParameter<'a>) {
        if it.accessibility.is_some() || it.readonly || it.r#override {
            self.refuse(
                it.span,
                "a parameter property",
                "declare the field in the class and assign it in the constructor",
            );
        }
        walk::walk_formal_parameter(self, it);
    }

    fn visit_decorator(&mut self, it: &Decorator<'a>) {
        self.refuse(
            it.span,
            "a decorator",
            "call the function on the class instead",
        );
    }

    fn visit_ts_export_assignment(&mut self, it: &TSExportAssignment<'a>) {
        self.refuse(
            it.span,
            "`export =`",
            "use `export default` or named exports",
        );
    }

    fn visit_ts_import_equals_declaration(&mut self, it: &TSImportEqualsDeclaration<'a>) {
        if it.import_kind != ImportOrExportKind::Type {
            self.refuse(it.span(), "`import x = ...`", "use `import` and `const`");
        }
    }
}

/// A copy of a library, and where its files came from, for [`locate`].
struct Copy {
    /// The copy's folder, as the source names its files.
    folder: String,
    /// The folder the copy's paths are relative to in the library's own place.
    origin: PathBuf,
}

/// Every copy of a library the process has made, kept so a position in a copy's JavaScript is reported in the TypeScript it came from.
static COPIES: Mutex<Vec<Copy>> = Mutex::new(Vec::new());

fn copies() -> std::sync::MutexGuard<'static, Vec<Copy>> {
    COPIES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What `text` says with the path of a file of a copy written as the library's own file, and, where the path is followed by a line and
/// a column (`file:12:5`, as QuickJS writes a position), the position of the TypeScript the JavaScript at it was stripped from.
pub(crate) fn locate(text: &str) -> String {
    let copies = copies();
    let mut out = text.to_owned();
    for copy in copies.iter() {
        let mut from = 0;
        while let Some(at) = out[from..].find(&copy.folder) {
            let start = from + at;
            let after = start + copy.folder.len();
            let (relative, line, column, end) = reference(&out[after..]);
            let relative = relative.trim_start_matches(['/', '\\']).to_owned();
            let original = copy.origin.join(&relative);
            let at_source = line
                .zip(column)
                .and_then(|(line, column)| source_position(&copy.folder, &relative, line, column));
            let replacement = match (at_source, line, column) {
                (Some((line, column)), _, _) => {
                    format!("{}:{line}:{column}", original.display())
                }
                (None, Some(line), Some(column)) => {
                    format!("{}:{line}:{column}", original.display())
                }
                (None, Some(line), None) => format!("{}:{line}", original.display()),
                (None, None, _) => original.display().to_string(),
            };
            out.replace_range(start..after + end, &replacement);
            from = start + replacement.len();
        }
    }
    out
}

/// The path that follows a folder in a message, with the line and the column after it, and where it ends.
fn reference(rest: &str) -> (String, Option<usize>, Option<usize>, usize) {
    let path_end = rest
        .find(|c: char| c.is_whitespace() || matches!(c, ':' | ')' | '(' | '\'' | '"' | ','))
        .unwrap_or(rest.len());
    let mut end = path_end;
    let mut numbers = [None, None];
    for slot in &mut numbers {
        let tail = &rest[end..];
        let Some(digits) = tail.strip_prefix(':') else {
            break;
        };
        let length = digits.chars().take_while(char::is_ascii_digit).count();
        if length == 0 {
            break;
        }
        *slot = digits[..length].parse().ok();
        end += 1 + length;
    }
    (rest[..path_end].to_owned(), numbers[0], numbers[1], end)
}

/// The TypeScript position (from 1) of a JavaScript position (from 1) of a stripped file, by the map kept beside it.
fn source_position(
    folder: &str,
    relative: &str,
    line: usize,
    column: usize,
) -> Option<(usize, usize)> {
    let file = Path::new(folder).join(MAPS).join(format!("{relative}.map"));
    let text = std::fs::read_to_string(file).ok()?;
    let map = SourceMap::from_json_string(&text).ok()?;
    let table = map.generate_lookup_table();
    let line = u32::try_from(line.checked_sub(1)?).ok()?;
    let column = u32::try_from(column.checked_sub(1)?).ok()?;
    // A column before the line's first token is that token's.
    let token = map
        .lookup_token(&table, line, column)
        .or_else(|| table.get(line as usize)?.first().copied())?;
    Some((
        token.get_src_line() as usize + 1,
        token.get_src_col() as usize + 1,
    ))
}

/// A library's files, by their path under the folder they are all under, and where each is.
type Files = BTreeMap<PathBuf, PathBuf>;

/// The code files under `root`, by the path they have under `ancestor`.
fn walk(root: &Path, ancestor: &Path, depth: usize, files: &mut Files) {
    if depth > DEEPEST || files.len() >= MOST_FILES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            if path
                .file_name()
                .is_some_and(|name| name == "node_modules" || name == MAPS)
            {
                continue;
            }
            walk(&path, ancestor, depth + 1, files);
        } else if is_code(&path)
            && let Ok(relative) = path.strip_prefix(ancestor)
        {
            files.insert(relative.to_path_buf(), path);
        }
    }
}

fn extension(path: &Path) -> Option<&str> {
    path.extension().and_then(|extension| extension.to_str())
}

fn is_code(path: &Path) -> bool {
    let declarations = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with(".d.ts") || name.ends_with(".d.mts"));
    !declarations && extension(path).is_some_and(|extension| CODE.contains(&extension))
}

fn is_typescript(path: &Path) -> bool {
    matches!(extension(path), Some("ts" | "mts"))
}

/// `path` made absolute, with `.` and `..` resolved by name (a link is not followed), so the library's folders can be compared.
fn absolute(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The deepest folder that holds every one of `paths`.
fn common_ancestor(paths: &[PathBuf]) -> PathBuf {
    let mut ancestor: Vec<_> = paths[0].components().collect();
    for path in &paths[1..] {
        let shared = ancestor
            .iter()
            .zip(path.components())
            .take_while(|(a, b)| *a == b)
            .count();
        ancestor.truncate(shared);
    }
    ancestor.into_iter().collect()
}

/// The source's configuration with every library that has TypeScript replaced by its copy, or `None` when none has any.
///
/// The libraries are found as the source finds them (`dirs`, with their immediate subfolders, and `manifests`); the result names
/// each by its manifest, in `manifests`, and has no `dirs`.
///
/// # Errors
///
/// A copy that could not be written, or a `dirs` or `manifests` that is not a list of text. With a `host`, each manifest is read
/// through it and so passes the registry's check; `None` reads the files.
pub(crate) fn prepare(
    config: &Map,
    home: &Path,
    format: &ManifestFormat,
    host: Option<Host>,
) -> Result<Option<Map>, String> {
    let paths = |key| -> Result<Vec<PathBuf>, String> {
        Ok(text_list(config, key)
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(PathBuf::from)
            .collect())
    };
    let found = manifest::find(format, &paths("dirs")?, &paths("manifests")?, host);
    let mut manifests = Vec::new();
    let mut any = false;
    for each in &found {
        let library = match each {
            Found::Library(library) => library,
            // Left for the source to refuse, as it would have.
            Found::Broken { path, .. } => {
                manifests.push(path.clone());
                continue;
            }
            _ => continue,
        };
        let folder = library.path().parent().unwrap_or(Path::new("."));
        let mut roots = vec![absolute(folder)];
        roots.extend(library.paths().iter().map(|path| absolute(Path::new(path))));
        let ancestor = common_ancestor(&roots);
        let mut files = Files::new();
        for root in &roots {
            walk(root, &ancestor, 0, &mut files);
        }
        if !files.values().any(|file| is_typescript(file)) {
            manifests.push(library.path().to_path_buf());
            continue;
        }
        any = true;
        let manifest = absolute(library.path());
        let relative = manifest
            .strip_prefix(&ancestor)
            .map_err(|_| format!("{}: not under its library's folders", manifest.display()))?
            .to_path_buf();
        files.insert(relative.clone(), manifest);
        let copy = copy_of(library.id(), &ancestor, &files, home)?;
        manifests.push(copy.join(relative));
    }
    if !any {
        return Ok(None);
    }
    let mut prepared = config.clone();
    prepared.set("dirs", List::new());
    prepared.set(
        "manifests",
        List::from_iter(
            manifests
                .iter()
                .map(|path| path.to_string_lossy().into_owned()),
        ),
    );
    Ok(Some(prepared))
}

/// The folder under `home` holding `files` (found under `origin`) with the TypeScript among them stripped: made when the digest of
/// the files and of the stripper names none yet, and kept for the next run (a library that changes leaves its earlier folders).
fn copy_of(id: &str, origin: &Path, files: &Files, home: &Path) -> Result<PathBuf, String> {
    use sha2::Digest as _;

    let mut contents = BTreeMap::new();
    let mut digest = sha2::Sha256::new();
    digest.update(STRIPPER.as_bytes());
    for (relative, file) in files {
        let bytes = std::fs::read(file).map_err(|error| format!("{}: {error}", file.display()))?;
        let name = relative.to_string_lossy();
        digest.update((name.len() as u64).to_le_bytes());
        digest.update(name.as_bytes());
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(&bytes);
        contents.insert(relative, (file, bytes));
    }
    let digest = data_encoding::HEXLOWER.encode(&digest.finalize());
    let id: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let parent = home.join("typescript");
    let folder = parent.join(format!("{id}-{}", &digest[..16]));
    if !folder.join(COMPLETE).is_file() {
        let building = parent.join(format!("{id}-{}.{}", &digest[..16], std::process::id()));
        let _ = std::fs::remove_dir_all(&building);
        write_copy(&building, &contents)?;
        std::fs::write(building.join(COMPLETE), "").map_err(|error| error.to_string())?;
        if std::fs::rename(&building, &folder).is_err() {
            // Another host of this home made it first.
            let _ = std::fs::remove_dir_all(&building);
            if !folder.join(COMPLETE).is_file() {
                return Err(format!("{}: could not be written", folder.display()));
            }
        }
    }
    copies().push(Copy {
        folder: folder.display().to_string(),
        origin: origin.to_path_buf(),
    });
    Ok(folder)
}

/// Writes each file into `folder`, the TypeScript stripped. A file that does not strip is written as a module that refuses to load
/// with the reason, so the library is refused with the file and line in its words and the others are offered as before.
fn write_copy(
    folder: &Path,
    contents: &BTreeMap<&PathBuf, (&PathBuf, Vec<u8>)>,
) -> Result<(), String> {
    for (relative, (file, bytes)) in contents {
        let target = folder.join(relative);
        let written = if is_typescript(file) {
            let name = file.display().to_string();
            let source = String::from_utf8_lossy(bytes);
            match strip(&source, &name) {
                Ok(stripped) => {
                    let map = folder
                        .join(MAPS)
                        .join(format!("{}.map", relative.display()));
                    write(&map, stripped.map.to_json_string().as_bytes())?;
                    stripped.code.into_bytes()
                }
                Err(error) => {
                    tracing::warn!("{error}");
                    let reason = serde_json::Value::String(error.to_string());
                    format!("throw new Error({reason});\n").into_bytes()
                }
            }
        } else {
            bytes.clone()
        };
        write(&target, &written)?;
    }
    Ok(())
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    std::fs::write(path, bytes).map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
#[path = "typescript_tests.rs"]
mod tests;
