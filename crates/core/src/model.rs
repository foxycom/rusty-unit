//! Compiler-independent subset of the original Rust-to-Java JSON contract.

use std::collections::BTreeMap;

use serde::Serialize;

#[derive(Serialize)]
pub struct Analysis {
    pub name: String,
    pub callables: Vec<Callable>,
    pub impls: BTreeMap<String, Vec<String>>,
}

#[derive(Serialize)]
pub enum Callable {
    Function(Function),
    StructInit(StructInit),
}

impl Callable {
    pub fn name(&self) -> &str {
        match self {
            Self::Function(function) => &function.name,
            Self::StructInit(init) => &init.return_type.name,
        }
    }
}

#[derive(Serialize)]
pub struct Function {
    pub name: String,
    pub params: Vec<Param>,
    pub return_type: Option<Type>,
    pub src_file_path: String,
    pub is_public: bool,
    pub generics: Vec<Type>,
    pub global_id: String,
}

#[derive(Serialize)]
pub struct StructInit {
    pub params: Vec<Param>,
    #[serde(serialize_with = "serialize_struct_type")]
    pub return_type: Struct,
    pub src_file_path: String,
    pub is_public: bool,
}

fn serialize_struct_type<S: serde::Serializer>(
    ty: &Struct,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    // Keep the externally tagged {"Struct": {...}} shape of RuTy.
    serializer.serialize_newtype_variant("Type", 0, "Struct", ty)
}

#[derive(Serialize)]
pub struct Param {
    pub ty: Type,
    pub mutable: bool,
    pub name: Option<String>,
}

impl Param {
    pub fn new(ty: Type, name: Option<String>) -> Self {
        let mutable = matches!(ty, Type::Ref(_, true));
        Self { ty, mutable, name }
    }
}

#[derive(Serialize)]
pub enum Type {
    Prim(Primitive),
    Ref(Box<Type>, bool),
    Struct(Struct),
}

#[derive(Serialize)]
pub enum Primitive {
    Int(&'static str),
    Uint(&'static str),
    Float(&'static str),
    Bool,
    Char,
    Str,
}

#[derive(Serialize)]
pub struct Struct {
    pub name: String,
    pub generics: Vec<Type>,
    pub is_local: bool,
}
