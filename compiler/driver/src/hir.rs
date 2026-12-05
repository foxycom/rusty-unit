use std::collections::BTreeMap;
use std::path::PathBuf;

use rustc_hir::def::DefKind;
use rustc_hir::{Item, ItemKind, VariantData};
use rustc_middle::ty::{self, Ty, TyCtxt, TyKind};
use rustc_span::def_id::{DefId, LOCAL_CRATE};
use rustc_span::{FileName, Span, Symbol};

use crate::model::{Analysis, Callable, Function, Param, Primitive, Struct, StructInit, Type};

pub struct Options {
    pub output: Option<PathBuf>,
    pub report: Option<PathBuf>,
    pub methods: Option<PathBuf>,
    pub generics: Option<PathBuf>,
    pub crate_name: String,
}

impl Options {
    pub fn from_env() -> Result<Option<Self>, String> {
        let output = crate::output::optional_path("RU_HIR_OUTPUT")?;
        let report = crate::output::optional_path("RU_HIR_REPORT")?;
        let methods = crate::output::optional_path("RU_ASSOCIATED_OUTPUT")?;
        let generics = crate::output::optional_path("RU_GENERIC_OUTPUT")?;
        if output.is_none() && report.is_none() && methods.is_none() && generics.is_none() {
            return Ok(None);
        }
        let crate_name = crate::output::crate_name()?;
        Ok(Some(Self {
            output,
            report,
            methods,
            generics,
            crate_name,
        }))
    }

    pub fn write(&self, tcx: TyCtxt<'_>) -> Result<(), String> {
        if let Some(path) = &self.methods {
            crate::associated::write(tcx, path)?;
        }
        if let Some(path) = &self.generics {
            crate::generic::write(tcx, path)?;
        }
        if self.output.is_none() && self.report.is_none() {
            return Ok(());
        }
        let analysis = analyze(tcx);
        if let Some(path) = &self.output {
            let bytes = serde_json::to_vec_pretty(&analysis).map_err(|error| error.to_string())?;
            crate::output::write(path, bytes)?;
        }
        if let Some(path) = &self.report {
            crate::output::write(path, crate::report::hir(&analysis))?;
        }
        Ok(())
    }
}

fn analyze(tcx: TyCtxt<'_>) -> Analysis {
    let mut callables = Vec::new();
    for item_id in tcx.hir_crate_items(()).free_items() {
        let item = tcx.hir_item(item_id);
        let result = match item.kind {
            ItemKind::Fn { .. } => function(tcx, item).map(Callable::Function),
            ItemKind::Struct(_, _, VariantData::Struct { fields, .. }) => {
                struct_init(tcx, item, fields).map(Callable::StructInit)
            }
            ItemKind::Struct(..) => Err("tuple and unit structs are not supported yet".into()),
            // Modules are traversed via hir_crate_items. Associated items, enums,
            // traits, constants, and other item kinds are outside this milestone.
            _ => continue,
        };
        match result {
            Ok(callable) => callables.push(callable),
            Err(reason) => eprintln!(
                "rusty-unit-driver: HIR: skipping {}: {reason}",
                tcx.def_path_str(item.owner_id.def_id.to_def_id())
            ),
        }
    }
    callables.sort_by(|left, right| left.name().cmp(right.name()));
    Analysis {
        name: tcx.crate_name(LOCAL_CRATE).to_string(),
        callables,
        impls: BTreeMap::new(),
    }
}

fn check_item(tcx: TyCtxt<'_>, item: &Item<'_>) -> Result<DefId, String> {
    let def_id = item.owner_id.def_id.to_def_id();
    if item.span.from_expansion() {
        return Err("macro-generated items are not supported yet".into());
    }
    if tcx.generics_of(def_id).count() != 0 {
        return Err("generic items are not supported yet".into());
    }
    let mut parent = tcx.opt_parent(def_id);
    while let Some(def_id) = parent {
        if tcx.def_kind(def_id) != DefKind::Mod {
            return Err(
                "items nested inside functions are not callable from generated tests".into(),
            );
        }
        parent = tcx.opt_parent(def_id);
    }
    Ok(def_id)
}

pub(crate) fn function(tcx: TyCtxt<'_>, item: &Item<'_>) -> Result<Function, String> {
    let (def_id, sig) = checked_function(tcx, item)?;
    let params = sig
        .inputs()
        .iter()
        .map(|&ty| convert_type(tcx, ty).map(|ty| Param::new(ty, None)))
        .collect::<Result<_, _>>()?;
    let return_type = if sig.output().is_unit() {
        None
    } else {
        Some(convert_type(tcx, sig.output())?)
    };
    let name = tcx.def_path_str(def_id);
    Ok(Function {
        global_id: name.replace("::", "__"),
        name,
        params,
        return_type,
        src_file_path: source_path(tcx, item.span)?,
        is_public: tcx.visibility(def_id).is_public(),
        generics: Vec::new(),
    })
}

pub(crate) enum StringReturn {
    Opaque,
    Result,
    DurationResult,
}

/// Native parser discovery does not need to represent a discarded return type
/// in the legacy HIR wire format.
pub(crate) fn string_target(
    tcx: TyCtxt<'_>,
    item: &Item<'_>,
) -> Option<(String, String, StringReturn)> {
    let (def_id, sig) = checked_function(tcx, item).ok()?;
    let [argument] = sig.inputs() else {
        return None;
    };
    if !matches!(argument.kind(), TyKind::Ref(_, inner, mutability)
        if matches!(inner.kind(), TyKind::Str) && !mutability.is_mut())
        || !tcx.visibility(def_id).is_public()
    {
        return None;
    }

    // The test uses the definition's crate-relative path, not a guessed reexport.
    let root = LOCAL_CRATE.as_def_id();
    let mut parent = tcx.opt_parent(def_id);
    while let Some(module) = parent {
        if module == root {
            break;
        }
        if !tcx.visibility(module).is_accessible_from(root, tcx) {
            return None;
        }
        parent = tcx.opt_parent(module);
    }
    let output = match sig.output().kind() {
        TyKind::Adt(def, args) if tcx.is_diagnostic_item(rustc_span::sym::Result, def.did()) => {
            if matches!(args.type_at(0).kind(), TyKind::Adt(payload, _)
                if tcx.is_diagnostic_item(Symbol::intern("Duration"), payload.did()))
            {
                StringReturn::DurationResult
            } else {
                StringReturn::Result
            }
        }
        _ => StringReturn::Opaque,
    };
    Some((
        tcx.def_path_str(def_id),
        source_path(tcx, item.span).ok()?,
        output,
    ))
}

pub(crate) fn checked_function<'tcx>(
    tcx: TyCtxt<'tcx>,
    item: &Item<'_>,
) -> Result<(DefId, ty::FnSig<'tcx>), String> {
    let ItemKind::Fn { sig, .. } = item.kind else {
        return Err("not a free function".into());
    };
    if sig.header.is_unsafe() {
        return Err("unsafe functions are not supported".into());
    }
    if sig.header.is_async() {
        return Err("async functions are not supported".into());
    }
    let def_id = check_item(tcx, item)?;
    let sig = tcx
        .normalize_erasing_regions(
            ty::TypingEnv::non_body_analysis(tcx, def_id),
            tcx.fn_sig(def_id).instantiate_identity(),
        )
        .skip_binder();
    if sig.abi() != rustc_abi::ExternAbi::Rust || sig.c_variadic() {
        return Err("non-Rust ABIs and variadic functions are not supported".into());
    }
    Ok((def_id, sig))
}

fn struct_init(
    tcx: TyCtxt<'_>,
    item: &Item<'_>,
    fields: &[rustc_hir::FieldDef<'_>],
) -> Result<StructInit, String> {
    let def_id = check_item(tcx, item)?;
    let mut is_public = tcx.visibility(def_id).is_public();
    let mut params = Vec::new();
    for field in fields {
        let field_id = field.def_id.to_def_id();
        is_public &= tcx.visibility(field_id).is_public();
        let ty = tcx.normalize_erasing_regions(
            ty::TypingEnv::non_body_analysis(tcx, def_id),
            tcx.type_of(field_id).instantiate_identity(),
        );
        let ty = convert_type(tcx, ty)?;
        params.push(Param::new(ty, Some(field.ident.name.to_string())));
    }
    Ok(StructInit {
        params,
        return_type: Struct {
            name: tcx.def_path_str(def_id),
            generics: Vec::new(),
            is_local: true,
        },
        src_file_path: source_path(tcx, item.span)?,
        is_public,
    })
}

fn convert_type(tcx: TyCtxt<'_>, ty: Ty<'_>) -> Result<Type, String> {
    let ty = match ty.kind() {
        TyKind::Bool => Type::Prim(Primitive::Bool),
        TyKind::Char => Type::Prim(Primitive::Char),
        TyKind::Str => Type::Prim(Primitive::Str),
        // These are wire-format names consumed by PrimDeserializer.java, not
        // rustc's Debug output (which now prints e.g. "i32" rather than "I32").
        TyKind::Int(kind) => Type::Prim(Primitive::Int(match kind {
            ty::IntTy::I8 => "I8",
            ty::IntTy::I16 => "I16",
            ty::IntTy::I32 => "I32",
            ty::IntTy::I64 => "I64",
            ty::IntTy::I128 => "I128",
            ty::IntTy::Isize => "Isize",
        })),
        TyKind::Uint(kind) => Type::Prim(Primitive::Uint(match kind {
            ty::UintTy::U8 => "U8",
            ty::UintTy::U16 => "U16",
            ty::UintTy::U32 => "U32",
            ty::UintTy::U64 => "U64",
            ty::UintTy::U128 => "U128",
            ty::UintTy::Usize => "Usize",
        })),
        TyKind::Float(ty::FloatTy::F32) => Type::Prim(Primitive::Float("F32")),
        TyKind::Float(ty::FloatTy::F64) => Type::Prim(Primitive::Float("F64")),
        TyKind::Ref(_, inner, mutability) => {
            Type::Ref(Box::new(convert_type(tcx, *inner)?), mutability.is_mut())
        }
        TyKind::Adt(def, args) if def.is_struct() && def.did().is_local() && args.is_empty() => {
            Type::Struct(Struct {
                name: tcx.def_path_str(def.did()),
                generics: Vec::new(),
                is_local: true,
            })
        }
        _ => return Err(format!("unsupported type {ty}")),
    };
    Ok(ty)
}

pub(crate) fn source_path(tcx: TyCtxt<'_>, span: Span) -> Result<String, String> {
    let FileName::Real(name) = tcx.sess.source_map().span_to_filename(span) else {
        return Err("item has no real source file".into());
    };
    let path = name.local_path().ok_or("source file has no local path")?;
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()
            .map_err(|error| error.to_string())?
            .join(path)
    };
    Ok(path.to_string_lossy().into_owned())
}
