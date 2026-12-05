use std::path::Path;

use rustc_hir::{ImplItem, ImplItemImplKind, ImplItemKind, Item, ItemKind, Node, VariantData};
use rustc_middle::ty::{self, Ty, TyCtxt, TyKind};
use rustc_span::def_id::{CRATE_DEF_ID, LOCAL_CRATE, LocalDefId};

use rusty_unit_core::associated::{Catalog, Method, MethodSignature, ReceiverMode, SCHEMA_VERSION};
use rusty_unit_core::test_case::{Output, Signature, ValueType, valid_path};

pub fn write(tcx: TyCtxt<'_>, output: &Path) -> Result<(), String> {
    let methods: Vec<_> = collect(tcx, true)
        .into_iter()
        .map(|(_, method)| method)
        .collect();
    let has_references = methods
        .iter()
        .any(|method| method.call.has_reference_parameters());
    let catalog = Catalog {
        schema_version: if has_references { SCHEMA_VERSION } else { 1 },
        name: tcx.crate_name(LOCAL_CRATE).to_string(),
        methods,
    };
    crate::output::write(
        output,
        serde_json::to_vec_pretty(&catalog).map_err(|error| error.to_string())?,
    )
}

pub fn collect(tcx: TyCtxt<'_>, diagnostics: bool) -> Vec<(LocalDefId, Method)> {
    let mut methods = Vec::new();
    for id in tcx.hir_crate_items(()).free_items() {
        let ItemKind::Impl(implementation) = tcx.hir_item(id).kind else {
            continue;
        };
        for &id in implementation.items {
            let item = tcx.hir_impl_item(id);
            if !matches!(item.kind, ImplItemKind::Fn(..)) {
                continue;
            }
            match method(tcx, item) {
                Ok(method) => methods.push((item.owner_id.def_id, method)),
                Err(reason) if diagnostics => eprintln!(
                    "rusty-unit-driver: associated: skipping {}: {reason}",
                    tcx.def_path_str(item.owner_id.def_id.to_def_id()),
                ),
                Err(_) => {}
            }
        }
    }
    methods.sort_by(|(_, left), (_, right)| left.path.cmp(&right.path));
    methods
}

pub fn method(tcx: TyCtxt<'_>, item: &ImplItem<'_>) -> Result<Method, String> {
    let ImplItemKind::Fn(sig, _) = item.kind else {
        return Err("not an associated function".into());
    };
    let id = item.owner_id.def_id.to_def_id();
    let impl_id = tcx.parent(id);
    if !matches!(item.impl_kind, ImplItemImplKind::Inherent { .. }) {
        return Err("trait impls are not supported".into());
    }
    if tcx.parent(impl_id) != CRATE_DEF_ID.to_def_id() {
        return Err("only crate-root impls are supported".into());
    }
    if item.span.from_expansion() {
        return Err("macro-generated methods are not supported".into());
    }
    if tcx.generics_of(id).count() != 0 || tcx.generics_of(impl_id).count() != 0 {
        return Err("generic methods and impls are not supported".into());
    }
    if !tcx.visibility(id).is_public() {
        return Err("method is not public".into());
    }
    if sig.header.is_unsafe() || sig.header.is_async() {
        return Err("unsafe and async methods are not supported".into());
    }
    let env = ty::TypingEnv::non_body_analysis(tcx, id);
    let owner_ty = tcx.normalize_erasing_regions(env, tcx.type_of(impl_id).instantiate_identity());
    let TyKind::Adt(owner_def, args) = owner_ty.kind() else {
        return Err("only local named structs can own supported methods".into());
    };
    let Some(owner_id) = owner_def.did().as_local() else {
        return Err("owner is not local".into());
    };
    let Node::Item(Item {
        kind: ItemKind::Struct(_, _, VariantData::Struct { fields, .. }),
        span,
        ..
    }) = tcx.hir_node_by_def_id(owner_id)
    else {
        return Err("owner is not a named struct".into());
    };
    if tcx.parent(owner_def.did()) != CRATE_DEF_ID.to_def_id()
        || !args.is_empty()
        || span.from_expansion()
        || !tcx.visibility(owner_def.did()).is_public()
        || fields.iter().any(|field| {
            let field_id = field.def_id.to_def_id();
            !tcx.visibility(field_id).is_public()
                || !valid_path(field.ident.name.as_str())
                || scalar(
                    tcx.normalize_erasing_regions(
                        env,
                        tcx.type_of(field_id).instantiate_identity(),
                    ),
                )
                .is_none()
        })
    {
        return Err("owner must be a public crate-root struct with public i32/bool fields".into());
    }
    let owner = tcx.def_path_str(owner_def.did());
    let path = format!("{owner}::{}", item.ident.name);
    if !valid_path(&path) {
        return Err("unsupported Rust identifier in callable path".into());
    }
    let src_file_path = crate::hir::source_path(tcx, item.span)?;
    if src_file_path != crate::hir::source_path(tcx, *span)? {
        return Err("owner and methods must be in the same source file".into());
    }
    let original = tcx.fn_sig(id).instantiate_identity();
    let sig = tcx.normalize_erasing_regions(env, original).skip_binder();
    if sig.abi() != rustc_abi::ExternAbi::Rust || sig.c_variadic() {
        return Err("non-Rust ABIs and variadic methods are not supported".into());
    }
    let mut inputs = sig.inputs();
    // Normalization erases regions, so check the unnormalized signature before
    // treating an actual Rust reference as a borrow confined to the call.
    let original_inputs = original.skip_binder().inputs();
    let receiver = if matches!(
        tcx.associated_item(id).kind,
        ty::AssocKind::Fn { has_self: true, .. }
    ) {
        let (first, rest) = inputs
            .split_first()
            .ok_or("receiver is missing from signature")?;
        inputs = rest;
        match first.kind() {
            _ if *first == owner_ty => ReceiverMode::Owned,
            TyKind::Ref(_, inner, mutability)
                if *inner == owner_ty && call_lifetime(original_inputs[0]) =>
            {
                if mutability.is_mut() {
                    ReceiverMode::Mutable
                } else {
                    ReceiverMode::Shared
                }
            }
            _ => return Err("unsupported receiver type".into()),
        }
    } else {
        ReceiverMode::Static
    };
    let original_inputs = &original_inputs[sig.inputs().len() - inputs.len()..];
    let parameters = inputs
        .iter()
        .zip(original_inputs)
        .map(|(&ty, &original)| {
            if let TyKind::Ref(_, inner, mutability) = ty.kind() {
                if *inner == owner_ty && call_lifetime(original) {
                    return Ok(ValueType::Reference {
                        owner: owner.clone(),
                        mutable: mutability.is_mut(),
                    });
                }
            }
            scalar(ty).ok_or_else(|| format!("unsupported parameter type {original}"))
        })
        .collect::<Result<_, _>>()?;
    let result = sig.output();
    let output = if result.is_unit() {
        Output::Unit
    } else if result == owner_ty {
        Output::Value(ValueType::Struct(owner.clone()))
    } else if let Some(ty) = scalar(result) {
        Output::Value(ty)
    } else {
        return Err(format!("unsupported return type {result}"));
    };
    Ok(Method {
        path,
        src_file_path,
        is_public: true,
        call: MethodSignature {
            owner,
            receiver,
            signature: Signature { parameters, output },
        },
    })
}

fn call_lifetime(ty: Ty<'_>) -> bool {
    matches!(ty.kind(), TyKind::Ref(region, ..) if matches!(region.kind(), ty::ReBound(..)))
}

fn scalar(ty: Ty<'_>) -> Option<ValueType> {
    match ty.kind() {
        TyKind::Int(ty::IntTy::I32) => Some(ValueType::I32),
        TyKind::Bool => Some(ValueType::Bool),
        _ => None,
    }
}
