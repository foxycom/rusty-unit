use std::fmt::{self, Write};

use serde::{Deserialize, Serialize};

use crate::model::{Analysis, Callable, Primitive, Type};

pub const SKIP_REPORT_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipScope {
    Api,
    Instantiation,
    MethodSequence,
}

/// One exclusion observed during compiler analysis or engine filtering.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SkippedItem {
    pub scope: SkipScope,
    pub stage: String,
    pub kind: String,
    pub path: String,
    pub reason: String,
}

/// Versioned skip diagnostics written alongside analysis and search outputs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkipReport {
    pub schema_version: u32,
    pub name: String,
    pub driver_report_available: bool,
    pub items: Vec<SkippedItem>,
}

impl SkipReport {
    /// Format a compact summary of the first `limit` skipped items for CLI diagnostics.
    pub fn summary(&self, limit: usize) -> String {
        if self.items.is_empty() {
            return if self.driver_report_available {
                "no exclusions were reported"
            } else {
                "driver did not provide skip diagnostics; no engine exclusions were reported"
            }
            .into();
        }
        let preview: Vec<_> = self
            .items
            .iter()
            .take(limit)
            .map(|item| format!("{} {} ({})", item.kind, item.path, item.reason))
            .collect();
        let remaining = self.items.len().saturating_sub(preview.len());
        let availability = if self.driver_report_available {
            ""
        } else {
            "; driver did not provide skip diagnostics"
        };
        if remaining > 0 {
            format!(
                "{} exclusion(s): {}; +{remaining} more{availability}",
                self.items.len(),
                preview.join("; ")
            )
        } else {
            format!(
                "{} exclusion(s): {}{availability}",
                self.items.len(),
                preview.join("; ")
            )
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Prim(primitive) => match primitive {
                Primitive::Int(name) | Primitive::Uint(name) | Primitive::Float(name) => {
                    out.write_str(&name.to_lowercase())
                }
                Primitive::Bool => out.write_str("bool"),
                Primitive::Char => out.write_str("char"),
                Primitive::Str => out.write_str("str"),
            },
            Self::Ref(inner, mutable) => {
                write!(out, "&{}{inner}", if *mutable { "mut " } else { "" })
            }
            Self::Struct(ty) => out.write_str(&ty.name),
        }
    }
}

pub fn hir(analysis: &Analysis) -> String {
    let mut out = format!("Crate: {}\n\nStruct constructors:\n", analysis.name);
    for callable in &analysis.callables {
        if let Callable::StructInit(init) = callable {
            let fields = init
                .params
                .iter()
                .map(|field| format!("{}: {}", field.name.as_deref().unwrap_or("_"), field.ty))
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(
                out,
                "  {} {{ {} }} [{}]",
                init.return_type.name,
                fields,
                if init.is_public {
                    "public construction"
                } else {
                    "module-local construction"
                }
            )
            .unwrap();
        }
    }
    out.push_str("\nFunctions:\n");
    for callable in &analysis.callables {
        if let Callable::Function(function) = callable {
            let params = function
                .params
                .iter()
                .map(|param| param.ty.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            let output = function
                .return_type
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_else(|| "()".into());
            writeln!(
                out,
                "  {}fn {}({params}) -> {output}",
                if function.is_public { "pub " } else { "" },
                function.name
            )
            .unwrap();
        }
    }
    out
}
