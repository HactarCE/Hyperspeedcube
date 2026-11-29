use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use arcstr::ArcStr;

mod ctx;
mod file_store;
mod scope;
mod special;

pub use ctx::EvalCtx;
pub use file_store::Modules;
use itertools::Itertools;
pub use scope::{Builtins, ParentScope, Scope};
pub use special::SpecialVariables;

use crate::{
    ErrorExt, FileId, FullDiagnostic, HpsEngine, Map, Result, Span, Spanned, Str, Value, ValueData,
    Warning, ast,
};

/// Script runtime.
pub struct Runtime {
    /// Source file names and contents.
    pub modules: Modules,
    /// Built-ins to be imported into every file.
    pub builtins: Arc<Scope>,
    /// Registered puzzle engines.
    pub puzzle_engines: HashMap<String, Arc<dyn HpsEngine>>,
    /// Registered twist system engines.
    pub twist_system_engines: HashMap<String, Arc<dyn HpsEngine>>,

    /// Function to call on print. It takes a filename (`None` if unknown) and a
    /// message.
    pub on_print: Box<dyn Send + Sync + FnMut(Option<&str>, String)>,
    /// Function to call on warning or error.
    pub on_diagnostic: Box<dyn Send + Sync + FnMut(&Modules, FullDiagnostic)>,
    /// Number of warnings and errors reported since the last time this counter
    /// was reset.
    pub diagnostic_count: usize,

    /// Cache of compiled regexes.
    regex_cache: HashMap<Str, regex::Regex>,
}

impl fmt::Debug for Runtime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Runtime").finish_non_exhaustive()
    }
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            modules: Default::default(),
            builtins: Scope::new(),
            puzzle_engines: HashMap::new(),
            twist_system_engines: HashMap::new(),

            on_print: Box::new(|filename, s| println!("[{}] [INFO] {s}", filename.unwrap_or(""))),
            on_diagnostic: Box::new(|files, e| {
                let filename = files.get_path(e.span.context).unwrap_or("");
                eprintln!("[{filename}] {}", e.formatted(files));
            }),
            diagnostic_count: 0,

            regex_cache: HashMap::new(),
        }
    }
}

impl Runtime {
    /// Constructs a new runtime with no files.
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses any files that have not yet been parsed.
    ///
    /// Files are parsed automatically as they are needed, but it may be more
    /// efficient to call this method first.
    pub fn parse_all(&mut self) {
        for i in 0..self.modules.len() {
            self.file_ast(i as FileId);
        }
    }

    /// Parses any files that have not yet been parsed and executes any files
    /// that have not yet been executed.
    ///
    /// Files are executed automatically as they are imported, so it is not
    /// necessary to call this method if there is a specific entry point (like a
    /// main file where execution starts).
    ///
    /// Files are executed in an unspecified order.
    pub fn exec_all_files(&mut self) {
        for i in 0..self.modules.len() {
            self.load_module(i as FileId);
        }
    }

    /// Returns the top-level AST for a file, or `None` if it doesn't exist.
    pub fn file_ast(&mut self, file_id: FileId) -> Option<Arc<ast::Node>> {
        let file = self.modules.get_mut(file_id)?;
        match file.ast.clone() {
            Some(ast) => Some(ast),
            None => {
                let contents = file.contents.clone();
                let ast =
                    crate::parse::parse(file_id as FileId, &contents).unwrap_or_else(|errors| {
                        self.report_diagnostics(errors);
                        let span = Span {
                            start: 0,
                            end: contents.len() as u32,
                            context: file_id,
                        };
                        (ast::NodeContents::Error, span)
                    });
                let file = self.modules.get_mut(file_id)?;
                file.ast = Some(Arc::new(ast));
                file.ast.clone()
            }
        }
    }

    /// Executes a file if it has not yet been executed, and then returns its
    /// return value / exports.
    ///
    /// Returns `None` if the file doesn't exist. Returns `Err(())` if the file
    /// failed to load (in which case an error has already been reported).
    pub fn load_module(&mut self, file_id: FileId) -> Option<&Result<Value, ()>> {
        let file = self.modules.get(file_id)?;
        match file.result {
            // extra lookup is necessary to appease borrowchecker
            Some(_) => self.modules.get(file_id)?.result.as_ref(),
            None => {
                let result = self.load_module_uncached(file_id)?;
                let file = self.modules.get_mut(file_id)?;
                file.result = Some(result);
                file.result.as_ref()
            }
        }
    }
    fn load_module_uncached(&mut self, file_id: FileId) -> Option<Result<Value, ()>> {
        let file = self.modules.get(file_id)?;
        let submodules = file.submodules.clone();
        let file_path = file.file_path.clone();
        let mut exports: Option<Map> = None;
        for submodule_id in submodules {
            match self.load_module(submodule_id).cloned() {
                Some(Ok(submodule_return_value)) => {
                    exports.get_or_insert_default().insert(
                        self.modules.module_name(submodule_id)?,
                        submodule_return_value,
                    );
                }
                _ => {
                    // submodule failed to load or doesn't exist
                    if !file_path.is_empty() {
                        self.report_diagnostic(
                            Warning::ErrorInSubmodule(file_path).at(crate::BUILTIN_SPAN),
                        );
                    }
                    return Some(Err(()));
                }
            }
        }
        let ast = self.file_ast(file_id)?;
        let scope = Scope::new_top_level(&self.builtins);
        // TODO: consider spawning a thread here to reset the stack size
        let mut ctx = EvalCtx::new(&scope, self, crate::BUILTIN_SPAN, &mut exports);
        let result = ctx
            .eval(&ast)
            .or_else(FullDiagnostic::try_resolve_return_value)
            .map(|return_value| match exports.take() {
                Some(exports) => ValueData::Map(Arc::new(exports)).at(ast.1),
                None => return_value,
            })
            .map_err(|e| {
                if !e.is_silent() {
                    self.report_diagnostic(e);
                }
            });
        Some(result)
    }

    /// Calls [`Self::on_print`], which by default prints a message to stdout.
    pub fn print(&mut self, span: Span, s: impl ToString) {
        let filename = self.modules.get_path(span.context);
        (self.on_print)(filename, s.to_string());
    }
    /// Calls [`Self::on_diagnostic`], which by default prints a message to
    /// stderr.
    pub fn report_diagnostic(&mut self, e: FullDiagnostic) {
        if e.is_silent() {
            return;
        }
        self.diagnostic_count += 1;
        (self.on_diagnostic)(&mut self.modules, e);
    }

    /// Calls [`Self::report_diagnostic`] on each error.
    pub fn report_diagnostics(&mut self, errors: impl IntoIterator<Item = FullDiagnostic>) {
        for e in errors {
            self.report_diagnostic(e);
        }
    }

    /// Reports a diagnostic in the case of an error, and converts the error to
    /// [`eyre::Report`].
    pub fn report_and_convert_to_eyre(&mut self, e: FullDiagnostic) -> eyre::Report {
        let formatted = e.formatted(&*self);
        self.report_diagnostic(e);
        eyre::eyre!(formatted) // TODO: include better backtrace info
    }

    /// Locks the map of built-ins and executes a closure with it.
    pub fn with_builtins<R>(&mut self, f: impl FnOnce(&mut Builtins<'_>) -> R) -> R {
        f(&mut Builtins(&mut self.builtins.names.lock()))
    }

    /// Registers a puzzle engine for the runtime.
    pub fn register_puzzle_engine(&mut self, name: &str, engine: Arc<dyn HpsEngine>) {
        self.puzzle_engines.insert(name.to_string(), engine);
    }
    /// Registers a twist system engine for the runtime.
    pub fn register_twist_system_engine(&mut self, name: &str, engine: Arc<dyn HpsEngine>) {
        self.twist_system_engines.insert(name.to_string(), engine);
    }

    /// Returns a puzzle engine by name, or an error if it does not exist.
    pub fn puzzle_engine_callback(
        &self,
        engine_name: &str,
        engine_name_span: Span,
    ) -> Result<Arc<dyn HpsEngine>> {
        let opt = self.puzzle_engines.get(engine_name).cloned();
        opt.ok_or_else(|| {
            format!(
                "unknown puzzle engine {engine_name:?}; supported engines: {:?}",
                self.puzzle_engines.keys().collect_vec(),
            )
            .at(engine_name_span)
        })
    }
    /// Returns a twist system engine by name, or an error if it does not exist.
    pub fn twist_system_engine_callback(
        &self,
        engine_name: &str,
        engine_name_span: Span,
    ) -> Result<Arc<dyn HpsEngine>> {
        let opt = self.twist_system_engines.get(engine_name).cloned();
        opt.ok_or_else(|| {
            format!(
                "unknown twist system engine {engine_name:?}; supported engines: {:?}",
                self.twist_system_engines.keys().collect_vec(),
            )
            .at(engine_name_span)
        })
    }

    /// Reports a warning.
    pub fn warn_at(&mut self, span: Span, w: impl Into<Warning>) {
        self.report_diagnostic(w.into().at(span));
    }

    /// Returns a function that can be used to report warnings.
    pub fn warnf_at<T: ToString>(&mut self, span: Span) -> impl FnMut(T) {
        move |msg| self.warn_at(span, msg.to_string())
    }

    /// Compiles a regex, returning a cached one if possible.
    pub fn compile_regex(
        &mut self,
        (regex_str, regex_span): Spanned<Str>,
    ) -> Result<&regex::Regex> {
        match self.regex_cache.entry(regex_str) {
            std::collections::hash_map::Entry::Occupied(e) => Ok(e.into_mut()),
            std::collections::hash_map::Entry::Vacant(e) => {
                let regex = regex::Regex::new(e.key()).at(regex_span)?;
                Ok(e.insert(regex))
            }
        }
    }
}

impl ariadne::Cache<FileId> for &Runtime {
    type Storage = ArcStr;

    fn fetch(&mut self, id: &FileId) -> Result<&ariadne::Source<ArcStr>, impl fmt::Debug> {
        self.modules.ariadne_source(*id)
    }

    fn display<'a>(&self, id: &'a FileId) -> Option<impl fmt::Display + 'a> {
        self.modules.ariadne_display(*id)
    }
}
