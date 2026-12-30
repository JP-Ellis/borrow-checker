//! Renders the command registry and every type it reaches to TypeScript.

use core::any::TypeId;
use std::collections::BTreeMap;

use bc_api::AuthInfo;
use bc_api::BcError;
use bc_api::Command;
use bc_api::CreatedToken;
use bc_api::DeviceAnswer;
use bc_api::DeviceCode;
use bc_api::DevicePoll;
use bc_api::DeviceRequest;
use bc_api::DeviceStart;
use bc_api::MAX_BODY_MIB;
use bc_api::NewToken;
use bc_api::QueryProblem;
use bc_api::Reply;
use bc_api::StoredUpload;
use bc_api::TokenInfo;
use serde_json::Value;
use serde_json::json;
use ts_rs::Config;
use ts_rs::TS;
use ts_rs::TypeVisitor;

/// First lines of every generated file.
pub(crate) const HEADER: &str =
    "// Generated from `crates/bc-api` by `mise run gen:api`. Do not edit.\n";

/// The hand-written client that follows the types.
const CLIENT: &str = include_str!("client.ts");

/// Widest union kept on one line.
const LINE_WIDTH: usize = 100;

/// The `ts-rs` settings: a JSON number is a `number`, whatever its Rust width.
///
/// # Returns
///
/// The settings, independent of the environment.
pub(crate) fn config() -> Config {
    Config::new().with_large_int("number")
}

/// Collects the declaration of each named type it visits, sorted by name.
struct Types {
    /// Settings for every rendering.
    config: Config,
    /// Name to the type it came from and its declaration.
    found: BTreeMap<String, (TypeId, String)>,
}

impl TypeVisitor for Types {
    fn visit<T>(&mut self)
    where
        T: TS + 'static + ?Sized,
    {
        if T::output_path().is_some() {
            let name = T::ident(&self.config);
            let id = TypeId::of::<T::WithoutGenerics>();
            if let Some((known, _)) = self.found.get(&name) {
                assert!(*known == id, "two types are named `{name}` in TypeScript");
                // Its dependencies are in; the arguments of a generic can differ.
                T::visit_generics(self);
                return;
            }
            let docs = T::docs().unwrap_or_default();
            let decl = format!("{docs}export {}", T::decl(&self.config));
            self.found.insert(name, (id, layout(&decl)));
            // A container's dependencies are its item's, past the check above:
            // following them from a `Vec` never ends for a recursive type.
            T::visit_dependencies(self);
        }
        T::visit_generics(self);
    }
}

/// Generates [`commands`] over every command in the registry.
macro_rules! commands {
    ($($command:ty),+) => {
        /// Collects the types and entry of every command.
        ///
        /// # Arguments
        ///
        /// * `types` - Receives each command's argument and output types.
        ///
        /// # Returns
        ///
        /// Wire name to `Commands` entry.
        fn commands(types: &mut Types) -> BTreeMap<&'static str, String> {
            BTreeMap::from([$((<$command>::NAME, command::<$command>(types))),+])
        }
    };
}

bc_api::for_each_command!(commands);

/// Collects one command's types and renders its `Commands` entry.
///
/// # Arguments
///
/// * `types` - Receives the argument and output types.
///
/// # Returns
///
/// The entry, with the command's documentation.
fn command<C>(types: &mut Types) -> String
where
    C: Command,
{
    types.visit::<C::Args>();
    types.visit::<C::Output>();
    format!(
        "/**\n *{}\n */\n{}: {{ args: {}; output: {} }};\n",
        C::DOCS.trim_end().replace('\n', "\n *"),
        C::NAME,
        C::Args::name(&types.config),
        C::Output::name(&types.config),
    )
}

/// Renders `contract.ts`.
///
/// # Returns
///
/// The whole file.
pub(crate) fn contract() -> String {
    let mut types = Types {
        config: config(),
        found: BTreeMap::new(),
    };
    types.visit::<BcError>();
    types.visit::<Reply<()>>();
    // `PUT /uploads` answers with it, and no command does.
    types.visit::<StoredUpload>();
    // The `/auth/` routes take and answer these.
    types.visit::<AuthInfo>();
    types.visit::<TokenInfo>();
    types.visit::<NewToken>();
    types.visit::<CreatedToken>();
    types.visit::<DeviceStart>();
    types.visit::<DeviceCode>();
    types.visit::<DeviceRequest>();
    types.visit::<DeviceAnswer>();
    types.visit::<DevicePoll>();
    let entries: String = commands(&mut types).into_values().collect();

    let decls: Vec<String> = types.found.into_values().map(|(_, decl)| decl).collect();
    let type_text = decls.join("\n");
    let interface = layout(&format!("export interface Commands {{\n{entries}}}"));
    let errors = errors();
    format!(
        "{HEADER}\n// MARK: Types\n\n{type_text}\n\
         // MARK: Commands\n\n\
         /** Every command's argument and output type, by name. */\n{interface}\n\
         // MARK: Limits\n\n\
         /** Most an uploaded statement, or any other request body, may hold, in MiB. */\n\
         export const MAX_BODY_MIB = {MAX_BODY_MIB};\n\n\
         // MARK: Errors\n\n{errors}\n\
         {CLIENT}"
    )
}

/// Renders the table of what each error kind's `detail` holds and says.
///
/// The kinds are those the generated `BcError` type lists. Each one's text is
/// the `Display` of the value that serde reads for it, so a new variant is
/// covered or, with a payload of a new shape, stops the export.
///
/// # Returns
///
/// The declarations that `client.ts` reads.
#[expect(
    clippy::panic,
    reason = "an error without a message must stop the export"
)]
fn errors() -> String {
    /// Stands for the detail's text in a message.
    const SLOT: &str = "{}";
    let problem = |message: &str| json!({ "message": message, "start": 0_i32, "end": 0_i32 });
    let read = |value: Value| serde_json::from_value::<BcError>(value).ok();

    let declared = BcError::inline(&config());
    let mut rows = String::new();
    for kind in declared
        .split("\"kind\": \"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
    {
        let bodies = [
            ("none", json!({ "kind": kind }), 0_usize),
            ("text", json!({ "kind": kind, "detail": SLOT }), 1),
            (
                "problems",
                json!({ "kind": kind, "detail": [problem(SLOT)] }),
                1,
            ),
        ];
        let Some((detail, message)) = bodies.into_iter().find_map(|(detail, body, slots)| {
            let message = read(body)?.to_string();
            (message.matches(SLOT).count() == slots).then_some((detail, message))
        }) else {
            panic!("`BcError` kind `{kind}` has a detail the client cannot describe");
        };
        rows.push_str("  ");
        rows.push_str(&[kind, ": { detail: '", detail, "', message: "].concat());
        rows.push_str(&Value::from(message).to_string());
        rows.push_str(" },\n");
    }

    let two = BcError::Query(vec![
        QueryProblem::new("<", 0, 0),
        QueryProblem::new(">", 0, 0),
    ])
    .to_string();
    let Some((_, separator)) = two.strip_suffix('>').and_then(|text| text.split_once('<')) else {
        panic!("a query error does not list its problems in order");
    };
    format!(
        "/** What each kind's `detail` holds, and its message with `{SLOT}` for that text. */\n\
         const ERRORS: Record<\n  BcError['kind'],\n  \
         {{ detail: 'none' | 'text' | 'problems'; message: string }}\n> = {{\n{rows}}};\n\n\
         /** What stands between two problems in a message. */\n\
         const PROBLEM_SEPARATOR = {separator:?};\n"
    )
}

/// Lays out one declaration, whose comments are on lines of their own.
///
/// Each documented field gets a line, each variant of a long or documented
/// union gets a line, and a level of nesting indents by two spaces. A Rust
/// example in a comment is dropped.
///
/// # Arguments
///
/// * `decl` - The declaration as `ts-rs` writes it.
///
/// # Returns
///
/// The declaration, ending in one newline.
fn layout(decl: &str) -> String {
    let split = splits_union(decl);
    let mut out = String::new();
    let mut comment: Vec<&str> = Vec::new();
    let mut depth = 0_usize;
    for line in decl.lines().map(str::trim).filter(|line| !line.is_empty()) {
        // A split union's variants sit one level in, and so do their fields.
        let base = usize::from(split && depth > 0);
        if is_comment(line) {
            comment.push(line);
            if line == "*/" {
                push_comment(&mut out, depth.saturating_add(base), &comment);
                comment.clear();
            }
            continue;
        }
        let mut code = String::new();
        let mut opened = 0_usize;
        for c in line.chars() {
            match c {
                '{' | '<' | '(' | '[' => opened = opened.saturating_add(1),
                '}' if opened == 0 => {
                    // Closes an object that an earlier line opened.
                    push_line(&mut out, depth.saturating_add(base), &code);
                    depth = depth.saturating_sub(1);
                    code = "  ".repeat(base);
                }
                '}' | '>' | ')' | ']' => opened = opened.saturating_sub(1),
                '|' if split && opened == 0 && depth == 0 => {
                    push_line(&mut out, 0, &code);
                    code = String::from("  ");
                }
                _ => {}
            }
            code.push(c);
            if c == '=' && split && opened == 0 && depth == 0 {
                push_line(&mut out, 0, &code);
                code = String::from("  |");
            }
        }
        let started_in = depth.saturating_add(if depth > 0 { base } else { 0 });
        push_line(&mut out, started_in, &code);
        depth = depth.saturating_add(opened);
    }
    out
}

/// Whether a declaration is a union that needs a line per variant.
fn splits_union(decl: &str) -> bool {
    let code: Vec<&str> = decl.lines().filter(|line| !is_comment(line)).collect();
    let mut depth = 0_u32;
    let mut union = false;
    for c in code.iter().flat_map(|line| line.chars()) {
        match c {
            '{' | '<' | '(' | '[' => depth = depth.saturating_add(1),
            '}' | '>' | ')' | ']' => depth = depth.saturating_sub(1),
            '|' if depth == 0_u32 => union = true,
            _ => {}
        }
    }
    let width: usize = code.iter().map(|line| line.len()).sum();
    // More than one line of code means a comment stands between two of them.
    union && (width > LINE_WIDTH || code.iter().filter(|line| !line.trim().is_empty()).count() > 1)
}

/// Whether a line belongs to a doc comment.
fn is_comment(line: &str) -> bool {
    line.trim_start().starts_with(['*', '/'])
}

/// Appends a doc comment without its Rust example, on one line when it fits.
fn push_comment(out: &mut String, depth: usize, comment: &[&str]) {
    let mut text: Vec<&str> = comment
        .iter()
        .filter(|line| !matches!(**line, "/**" | "*/"))
        .map(|line| line.trim_start_matches('*'))
        .take_while(|line| line.trim() != "# Example")
        .collect();
    while text.last().is_some_and(|line| line.trim().is_empty()) {
        text.pop();
    }
    if let [only] = text.as_slice() {
        push_line(out, depth, &format!("/**{only} */"));
        return;
    }
    push_line(out, depth, "/**");
    for line in text {
        push_line(out, depth, &format!(" *{line}"));
    }
    push_line(out, depth, " */");
}

/// Appends `code` at `depth`, unless it is blank.
fn push_line(out: &mut String, depth: usize, code: &str) {
    if !code.trim().is_empty() {
        out.push_str(&"  ".repeat(depth));
        out.push_str(code.trim_end());
        out.push('\n');
    }
}
