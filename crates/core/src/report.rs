use std::fmt::{self, Write};

use crate::model::{Analysis, Callable, Primitive, Type};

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
