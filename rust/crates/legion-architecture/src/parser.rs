use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use tree_sitter::{Node, Parser};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Declaration {
    pub name: String,
    pub qualified_name: String,
    pub kind: String,
    pub start: usize,
    pub end: usize,
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Import {
    pub specifier: String,
    pub start: usize,
    pub end: usize,
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Call {
    pub name: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ParsedFile {
    pub hash: String,
    pub language: String,
    pub lines: usize,
    pub declarations: Vec<Declaration>,
    pub imports: Vec<Import>,
    pub calls: Vec<Call>,
    pub syntax_errors: bool,
}

pub(crate) fn language(path: &str) -> Option<&'static str> {
    match path.rsplit('.').next()? {
        "ts" | "tsx" | "mts" | "cts" => Some("typescript"),
        "js" | "jsx" | "mjs" | "cjs" => Some("javascript"),
        "rs" => Some("rust"),
        "py" | "pyi" => Some("python"),
        "go" => Some("go"),
        "kt" | "kts" => Some("kotlin"),
        "swift" => Some("swift"),
        _ => None,
    }
}

pub(crate) fn parse(path: &str, content: &str, hash: String) -> Result<ParsedFile, String> {
    let language = language(path).ok_or_else(|| "Unsupported language".to_owned())?;
    let grammar = match language {
        "typescript"
            if std::path::Path::new(path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("tsx")) =>
        {
            tree_sitter_typescript::LANGUAGE_TSX
        }
        "typescript" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
        "javascript" => tree_sitter_javascript::LANGUAGE,
        "rust" => tree_sitter_rust::LANGUAGE,
        "python" => tree_sitter_python::LANGUAGE,
        "go" => tree_sitter_go::LANGUAGE,
        "kotlin" => tree_sitter_kotlin_ng::LANGUAGE,
        "swift" => tree_sitter_swift::LANGUAGE,
        _ => return Err("Unsupported language".to_owned()),
    };
    let mut parser = Parser::new();
    parser
        .set_language(&grammar.into())
        .map_err(|e| e.to_string())?;
    let tree = parser
        .parse(content, None)
        .ok_or_else(|| "Parsing was cancelled".to_owned())?;
    let mut result = ParsedFile {
        hash,
        language: language.to_owned(),
        lines: content.lines().count().max(1),
        declarations: Vec::new(),
        imports: Vec::new(),
        calls: Vec::new(),
        syntax_errors: tree.root_node().has_error(),
    };
    visit(tree.root_node(), content, "", &mut result);
    result
        .imports
        .sort_by(|a, b| (&a.specifier, a.start).cmp(&(&b.specifier, b.start)));
    result
        .imports
        .dedup_by(|a, b| a.specifier == b.specifier && a.start == b.start);
    Ok(result)
}

fn text<'a>(node: Node<'_>, content: &'a str) -> &'a str {
    content.get(node.byte_range()).unwrap_or("")
}

fn declaration_name<'a>(node: Node<'_>, content: &'a str) -> Option<&'a str> {
    if let Some(name) = node.child_by_field_name("name") {
        return Some(text(name, content));
    }
    if node.kind() == "impl_item" {
        return node
            .child_by_field_name("type")
            .map(|name| text(name, content));
    }
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .find(|child| {
            matches!(
                child.kind(),
                "simple_identifier" | "type_identifier" | "identifier"
            )
        })
        .map(|name| text(name, content))
}

fn declaration_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "function_declaration"
        | "function_definition"
        | "function_item"
        | "method_declaration"
        | "method_definition"
        | "function_signature_item" => Some("function"),
        "class_declaration" | "class_definition" | "object_declaration" => Some("class"),
        "struct_item" | "struct_declaration" => Some("struct"),
        "interface_declaration" | "trait_item" | "protocol_declaration" => Some("interface"),
        "enum_declaration" | "enum_item" => Some("enum"),
        "type_alias_declaration" | "type_item" | "type_spec" => Some("type"),
        "mod_item" => Some("module"),
        "impl_item" => Some("implementation"),
        "variable_declarator" | "const_item" | "static_item" => Some("variable"),
        _ => None,
    }
}

fn visit(node: Node<'_>, content: &str, owner: &str, file: &mut ParsedFile) {
    let nested_owner = record_declaration(node, content, owner, file);
    if matches!(
        node.kind(),
        "import_statement"
            | "import_from_statement"
            | "import_declaration"
            | "export_statement"
            | "import_header"
            | "import"
            | "use_declaration"
            | "extern_crate_declaration"
            | "mod_item"
    ) {
        let specifiers = if matches!(file.language.as_str(), "typescript" | "javascript") {
            node.child_by_field_name("source")
                .map(|source| quoted(text(source, content)))
                .unwrap_or_default()
        } else {
            import_specifiers(text(node, content), &file.language)
        };
        file.imports
            .extend(specifiers.into_iter().map(|specifier| Import {
                specifier,
                start: node.start_position().row + 1,
                end: node.end_position().row + 1,
                content_hash: crate::hash(text(node, content).as_bytes()),
            }));
    }
    if matches!(
        node.kind(),
        "call_expression" | "call" | "method_call_expression"
    ) {
        let function = node
            .child_by_field_name("function")
            .or_else(|| node.child_by_field_name("name"))
            .or_else(|| node.named_child(0));
        if let Some(function) = function {
            let expression = text(function, content);
            if matches!(expression, "require" | "import") {
                if let Some(arguments) = node.child_by_field_name("arguments") {
                    file.imports
                        .extend(
                            quoted(text(arguments, content))
                                .into_iter()
                                .map(|specifier| Import {
                                    specifier,
                                    start: node.start_position().row + 1,
                                    end: node.end_position().row + 1,
                                    content_hash: crate::hash(text(node, content).as_bytes()),
                                }),
                        );
                }
            } else if !expression.is_empty() && expression.len() < 256 {
                file.calls.push(Call {
                    name: expression.to_owned(),
                    start: node.start_position().row + 1,
                    end: node.end_position().row + 1,
                });
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        visit(child, content, &nested_owner, file);
    }
}

fn record_declaration(node: Node<'_>, content: &str, owner: &str, file: &mut ParsedFile) -> String {
    if let Some(kind) = declaration_kind(node.kind())
        && let Some(name) = declaration_name(node, content)
        && !name.is_empty()
        && name.len() <= 256
    {
        let qualified_name = if owner.is_empty() {
            name.to_owned()
        } else {
            format!("{owner}::{name}")
        };
        let occurrence = file
            .declarations
            .iter()
            .filter(|d| {
                d.qualified_name == qualified_name
                    || d.qualified_name.starts_with(&format!("{qualified_name}#"))
            })
            .count();
        let qualified_name = if occurrence == 0 {
            qualified_name
        } else {
            format!("{qualified_name}#{}", occurrence + 1)
        };
        let kind =
            node.child_by_field_name("declaration_kind")
                .map_or(kind, |kind_node| match text(kind_node, content) {
                    "struct" => "struct",
                    "enum" => "enum",
                    "actor" => "actor",
                    _ => kind,
                });
        file.declarations.push(Declaration {
            name: name.to_owned(),
            qualified_name: qualified_name.clone(),
            kind: kind.to_owned(),
            start: node.start_position().row + 1,
            end: node.end_position().row + 1,
            content_hash: crate::hash(text(node, content).as_bytes()),
        });
        return qualified_name;
    }
    owner.to_owned()
}

fn quoted(statement: &str) -> Vec<String> {
    static QUOTED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"["']([^"'\r\n]+)["']"#).expect("valid string expression"));
    QUOTED
        .captures_iter(statement)
        .map(|capture| capture[1].to_owned())
        .collect()
}

fn import_specifiers(statement: &str, language: &str) -> Vec<String> {
    match language {
        "typescript" | "javascript" | "go" => quoted(statement),
        "python" => {
            if let Some(rest) = statement.strip_prefix("from ") {
                return rest
                    .split(" import")
                    .next()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .into_iter()
                    .collect();
            }
            statement
                .strip_prefix("import ")
                .unwrap_or("")
                .split(',')
                .filter_map(|part| part.split_whitespace().next().map(str::to_owned))
                .collect()
        }
        "rust" => {
            let path = statement
                .trim()
                .trim_start_matches("pub ")
                .trim_start_matches("use ")
                .trim_start_matches("extern crate ")
                .trim_start_matches("mod ");
            let path = path
                .split(['{', ';'])
                .next()
                .unwrap_or("")
                .trim()
                .trim_end_matches("::");
            if path.is_empty()
                || statement.contains('{') && statement.trim_start().starts_with("mod ")
            {
                Vec::new()
            } else {
                vec![path.to_owned()]
            }
        }
        "kotlin" | "swift" => statement
            .trim()
            .strip_prefix("import ")
            .and_then(|s| s.split_whitespace().next())
            .map(|s| s.trim_end_matches(';').to_owned())
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}
