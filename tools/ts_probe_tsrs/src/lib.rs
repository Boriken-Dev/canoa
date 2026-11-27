//! Strips TypeScript with the emit crates of tsrs, with no checker pass: the type eraser and the runtime-syntax transform, then the printer.
//! `name` must be an absolute, normalized path.
use std::rc::Rc;

use tsrs_ast::{ExternalModuleIndicatorOptions, SourceFileParseOptions};
use tsrs_core::tspath::Path;
use tsrs_core::{CompilerOptions, ModuleKind, P, ScriptKind};
use tsrs_printer::{PrintHandlers, PrinterOptions};
use tsrs_transformers::{TransformOptions, tstransforms};

pub fn strip_ts(source: &str, name: &str) -> Result<String, String> {
    let options = P::new(CompilerOptions::default());
    let parse = SourceFileParseOptions {
        file_name: name.to_owned(),
        path: Path(name.into()),
        external_module_indicator_options: ExternalModuleIndicatorOptions::default(),
    };
    let file = tsrs_parser::parse_source_file(parse, source, ScriptKind::TS);
    let context = tsrs_printer::new_emit_context();
    let resolver =
        tsrs_transformers::ReferenceResolverRef::Plain(tsrs_binder::new_reference_resolver(
            options,
            tsrs_binder::ReferenceResolverHooks::<()>::default(),
        ));
    let opts = TransformOptions {
        context,
        compiler_options: options,
        resolver,
        emit_resolver: None,
        get_emit_module_format_of_file: Rc::new(|_| ModuleKind::ES_NEXT),
        content_mapper_extension_rewrites: Vec::new(),
        use_case_sensitive_file_names: true,
    };
    let mut file = file;
    for factory in [
        tstransforms::new_type_eraser_transformer,
        tstransforms::new_runtime_syntax_transformer,
    ] {
        if let Some(t) = factory(&opts) {
            file = t.transform_source_file(file);
        }
    }
    let mut printer = tsrs_printer::new_printer(
        PrinterOptions::default(),
        PrintHandlers::default(),
        Some(context),
    );
    Ok(printer.emit_source_file(file))
}
