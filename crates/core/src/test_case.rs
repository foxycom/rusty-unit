//! Typed scalar/owned-struct test-case IR. No source snippets are accepted.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ValueId(pub u32);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    I32,
    Bool,
    Struct(String),
}

/// Compatibility name for the initial scalar IR API. New code uses ValueType.
pub type ScalarType = ValueType;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    pub ty: ValueType,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructDefinition {
    pub fields: Vec<Field>,
}
pub type Structs = BTreeMap<String, StructDefinition>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldValue {
    pub name: String,
    pub value: ValueId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Literal {
    I32(i32),
    Bool(bool),
}
impl Literal {
    fn ty(self) -> ValueType {
        match self {
            Self::I32(_) => ValueType::I32,
            Self::Bool(_) => ValueType::Bool,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "type", rename_all = "snake_case")]
pub enum Output {
    Unit,
    Value(ValueType),
    /// A known callable whose return type is outside this first IR subset.
    /// It may be invoked, but the result cannot be bound or used as an argument.
    DiscardOnly,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signature {
    pub parameters: Vec<ValueType>,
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
    Construct {
        result: ValueId,
        name: String,
        fields: Vec<FieldValue>,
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
    /// Scalar slots follow parameter order, then field declaration order.
    pub fn from_inputs(
        function: &str,
        inputs: &[i32],
        signatures: &Signatures,
        structs: &Structs,
    ) -> Result<Self, String> {
        if inputs.len() > 10000 {
            return Err("test case has too many inputs".into());
        }
        let signature = signatures.get(function).ok_or("unknown function")?;
        let mut statements = Vec::new();
        let mut arguments = Vec::new();
        let mut position = 0;
        let mut has_struct = false;
        fn emit(
            ty: &ValueType,
            inputs: &[i32],
            position: &mut usize,
            statements: &mut Vec<Statement>,
        ) -> Result<ValueId, String> {
            let input = *inputs
                .get(*position)
                .ok_or("not enough scalar input slots")?;
            *position += 1;
            let value = match ty {
                ValueType::I32 => Literal::I32(input),
                ValueType::Bool => Literal::Bool(input != 0),
                ValueType::Struct(_) => {
                    return Err("nested struct generation is not supported yet".into());
                }
            };
            let id = ValueId(statements.len() as u32);
            statements.push(Statement::Literal { result: id, value });
            Ok(id)
        }
        for parameter in &signature.parameters {
            if let ValueType::Struct(name) = parameter {
                has_struct = true;
                let definition = structs.get(name).ok_or("unknown struct")?;
                let mut fields = Vec::new();
                for field in &definition.fields {
                    fields.push(FieldValue {
                        name: field.name.clone(),
                        value: emit(&field.ty, inputs, &mut position, &mut statements)?,
                    });
                }
                let result = ValueId(statements.len() as u32);
                statements.push(Statement::Construct {
                    result,
                    name: name.clone(),
                    fields,
                });
                arguments.push(result);
            } else {
                arguments.push(emit(parameter, inputs, &mut position, &mut statements)?);
            }
        }
        if position != inputs.len() {
            return Err("too many scalar input slots".into());
        }
        statements.push(Statement::Call {
            function: function.into(),
            arguments,
            result: None,
        });
        let program = Self {
            schema_version: if has_struct { 2 } else { 1 },
            statements,
        };
        program.validate_with_structs(signatures, structs)?;
        Ok(program)
    }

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
        self.validate_with_structs(signatures, &Structs::new())
    }

    pub fn validate_with_structs(
        &self,
        signatures: &Signatures,
        structs: &Structs,
    ) -> Result<(), String> {
        if self.schema_version != 1 && self.schema_version != 2 {
            return Err("unsupported test-case schema version".into());
        }
        if self.statements.is_empty() || self.statements.len() > 10001 {
            return Err("test case must contain 1..10001 statements".into());
        }
        let mut values = BTreeMap::new();
        let mut moved = BTreeSet::new();
        for (index, statement) in self.statements.iter().enumerate() {
            let define = match statement {
                Statement::Literal { result, value } => Some((*result, value.ty())),
                Statement::Construct {
                    result,
                    name,
                    fields,
                } => {
                    if self.schema_version != 2 || !valid_path(name) {
                        return Err(format!(
                            "statement {index}: struct construction requires IR v2 and a valid type path"
                        ));
                    }
                    let definition = structs
                        .get(name)
                        .ok_or_else(|| format!("statement {index}: unknown struct {name}"))?;
                    if fields.len() != definition.fields.len() {
                        return Err(format!("statement {index}: wrong field count"));
                    }
                    let mut names = BTreeSet::new();
                    for field in fields {
                        if field.name.contains("::")
                            || !valid_path(&field.name)
                            || !names.insert(&field.name)
                        {
                            return Err(format!("statement {index}: invalid or duplicate field"));
                        }
                        let expected = definition
                            .fields
                            .iter()
                            .find(|f| f.name == field.name)
                            .ok_or_else(|| {
                                format!("statement {index}: unknown field {}", field.name)
                            })?;
                        use_value(
                            &values,
                            &mut moved,
                            field.value,
                            &expected.ty,
                            structs,
                            index,
                        )?;
                    }
                    Some((*result, ValueType::Struct(name.clone())))
                }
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
                        use_value(&values, &mut moved, *argument, expected, structs, index)?;
                    }
                    match (result, &signature.output) {
                        (None, _) => None,
                        (Some(id), Output::Value(ty)) => {
                            if let ValueType::Struct(name) = ty {
                                if self.schema_version != 2 || !structs.contains_key(name) {
                                    return Err(format!(
                                        "statement {index}: unknown or unsupported result struct"
                                    ));
                                }
                            }
                            Some((*id, ty.clone()))
                        }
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
        self.render_with_structs(signatures, &Structs::new())
    }

    pub fn render_with_structs(
        &self,
        signatures: &Signatures,
        structs: &Structs,
    ) -> Result<String, String> {
        self.validate_with_structs(signatures, structs)?;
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
                Statement::Construct {
                    result,
                    name,
                    fields,
                } => {
                    let fields = fields
                        .iter()
                        .map(|field| format!("{}: value_{}", field.name, field.value.0))
                        .collect::<Vec<_>>()
                        .join(", ");
                    text.push_str(&format!(
                        "let value_{} = crate::{name} {{ {fields} }};\n",
                        result.0
                    ));
                }
            }
        }
        Ok(text)
    }
}

fn use_value(
    values: &BTreeMap<ValueId, ValueType>,
    moved: &mut BTreeSet<ValueId>,
    id: ValueId,
    expected: &ValueType,
    structs: &Structs,
    index: usize,
) -> Result<(), String> {
    let actual = values
        .get(&id)
        .ok_or_else(|| format!("statement {index}: undefined value {}", id.0))?;
    if moved.contains(&id) {
        return Err(format!(
            "statement {index}: use after move of value {}",
            id.0
        ));
    }
    if actual != expected {
        return Err(format!("statement {index}: argument type mismatch"));
    }
    if let ValueType::Struct(name) = actual {
        if !structs.contains_key(name) {
            return Err(format!("statement {index}: unknown struct type"));
        }
        // No Copy trait facts are exported yet: all structs are conservatively moved.
        moved.insert(id);
    }
    Ok(())
}

/// Syntactic ASCII path check; visibility still requires analyzed compiler facts.
pub fn valid_path(path: &str) -> bool {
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
