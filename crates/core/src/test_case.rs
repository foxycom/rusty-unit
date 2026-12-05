//! Initial, deliberately scalar test-case IR. No source snippets are accepted.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ValueId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScalarType {
    I32,
    Bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Literal {
    I32(i32),
    Bool(bool),
}
impl Literal {
    fn ty(self) -> ScalarType {
        match self {
            Self::I32(_) => ScalarType::I32,
            Self::Bool(_) => ScalarType::Bool,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "type", rename_all = "snake_case")]
pub enum Output {
    Unit,
    Value(ScalarType),
    /// A known callable whose return type is outside this first IR subset.
    /// It may be invoked, but the result cannot be bound or used as an argument.
    DiscardOnly,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signature {
    pub parameters: Vec<ScalarType>,
    pub output: Output,
}
pub type Signatures = BTreeMap<String, Signature>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Statement {
    Literal {
        result: ValueId,
        value: Literal,
    },
    Call {
        function: String,
        arguments: Vec<ValueId>,
        result: Option<ValueId>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestCase {
    pub schema_version: u32,
    pub statements: Vec<Statement>,
}

impl TestCase {
    pub fn i32_call(function: &str, arguments: &[i32]) -> Result<Self, String> {
        if arguments.len() > 10000 {
            return Err("test case has too many arguments".into());
        }
        let mut statements: Vec<_> = arguments
            .iter()
            .enumerate()
            .map(|(index, value)| Statement::Literal {
                result: ValueId(index as u32),
                value: Literal::I32(*value),
            })
            .collect();
        statements.push(Statement::Call {
            function: function.into(),
            arguments: (0..arguments.len())
                .map(|index| ValueId(index as u32))
                .collect(),
            result: None,
        });
        Ok(Self {
            schema_version: 1,
            statements,
        })
    }

    pub fn validate(&self, signatures: &Signatures) -> Result<(), String> {
        if self.schema_version != 1 {
            return Err("unsupported test-case schema version".into());
        }
        if self.statements.is_empty() || self.statements.len() > 10001 {
            return Err("test case must contain 1..10001 statements".into());
        }
        let mut values = BTreeMap::new();
        for (index, statement) in self.statements.iter().enumerate() {
            let define = match statement {
                Statement::Literal { result, value } => Some((*result, value.ty())),
                Statement::Call {
                    function,
                    arguments,
                    result,
                } => {
                    if !valid_path(function) {
                        return Err(format!("statement {index}: invalid callable path"));
                    }
                    let signature = signatures
                        .get(function)
                        .ok_or_else(|| format!("statement {index}: unknown function {function}"))?;
                    if arguments.len() != signature.parameters.len() {
                        return Err(format!("statement {index}: wrong argument count"));
                    }
                    for (argument, expected) in arguments.iter().zip(&signature.parameters) {
                        let actual = values.get(argument).ok_or_else(|| {
                            format!("statement {index}: undefined value {}", argument.0)
                        })?;
                        if actual != expected {
                            return Err(format!("statement {index}: argument type mismatch"));
                        }
                    }
                    match (result, &signature.output) {
                        (None, _) => None,
                        (Some(id), Output::Value(ty)) => Some((*id, *ty)),
                        (Some(_), _) => {
                            return Err(format!("statement {index}: return value cannot be bound"));
                        }
                    }
                }
            };
            if let Some((id, ty)) = define {
                if values.insert(id, ty).is_some() {
                    return Err(format!("statement {index}: duplicate value {}", id.0));
                }
            }
        }
        Ok(())
    }

    /// Rendering is only possible after validating against analyzed signatures.
    pub fn render_rust(&self, signatures: &Signatures) -> Result<String, String> {
        self.validate(signatures)?;
        let mut text = String::new();
        for statement in &self.statements {
            match statement {
                Statement::Literal { result, value } => {
                    let (ty, expression) = match value {
                        Literal::I32(value) => ("i32", format!("{value}_i32")),
                        Literal::Bool(value) => ("bool", value.to_string()),
                    };
                    text.push_str(&format!("let value_{}: {ty} = {expression};\n", result.0));
                }
                Statement::Call {
                    function,
                    arguments,
                    result,
                } => {
                    let destination = result
                        .map(|id| format!("value_{}", id.0))
                        .unwrap_or_else(|| "_".into());
                    let arguments = arguments
                        .iter()
                        .map(|id| format!("value_{}", id.0))
                        .collect::<Vec<_>>()
                        .join(", ");
                    text.push_str(&format!(
                        "let {destination} = crate::{function}({arguments});\n"
                    ));
                }
            }
        }
        Ok(text)
    }
}

fn valid_path(path: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
        "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
        "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait",
        "true", "type", "unsafe", "use", "where", "while", "abstract", "become", "box", "do",
        "final", "gen", "macro", "override", "priv", "try", "typeof", "unsized", "virtual",
        "yield",
    ];
    path.split("::").all(|part| {
        let raw = part.starts_with("r#");
        let name = part.strip_prefix("r#").unwrap_or(part);
        if name.is_empty()
            || name == "_"
            || (!raw && KEYWORDS.contains(&name))
            || (raw && ["crate", "self", "super", "Self"].contains(&name))
        {
            return false;
        }
        name.chars().enumerate().all(|(index, c)| {
            c == '_' || c.is_ascii_alphabetic() || (index > 0 && c.is_ascii_digit())
        })
    })
}
