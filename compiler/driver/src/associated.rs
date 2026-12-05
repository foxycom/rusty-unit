use std::path::Path;

use rustc_hir::{ImplItem, ImplItemImplKind, ImplItemKind, Item, ItemKind, Node, VariantData};
use rustc_middle::ty::{self, Ty, TyCtxt, TyKind};
use rustc_span::def_id::{CRATE_DEF_ID, DefId, LOCAL_CRATE, LocalDefId};

use rusty_unit_core::associated::{Catalog, Method, MethodSignature, ReceiverMode, SCHEMA_VERSION};
use rusty_unit_core::generic::ScalarArgument;
use rusty_unit_core::report::{SkipScope, SkippedItem};
use rusty_unit_core::test_case::{Output, Signature, ValueType, valid_path};

use crate::hir::SkipRecorder;

pub fn write(
    tcx: TyCtxt<'_>,
    output: &Path,
    items: Option<&mut Vec<SkippedItem>>,
) -> Result<(), String> {
    let mut skips = SkipRecorder {
        diagnostics: true,
        items,
    };
    let methods: Vec<_> = collect_with_skips(tcx, &mut skips)
        .into_iter()
        .map(|(_, method)| method)
        .collect();
    let has_references = methods
        .iter()
        .any(|method| method.call.has_reference_parameters());
    let catalog = Catalog {
        schema_version: if methods
            .iter()
            .any(|method| method.call.generic_owner.is_some())
        {
            SCHEMA_VERSION
        } else if has_references {
            2
        } else {
            1
        },
        name: tcx.crate_name(LOCAL_CRATE).to_string(),
        methods,
    };
    crate::output::write(
        output,
        serde_json::to_vec_pretty(&catalog).map_err(|error| error.to_string())?,
    )
}

pub fn collect(tcx: TyCtxt<'_>, diagnostics: bool) -> Vec<(LocalDefId, Method)> {
    let mut skips = SkipRecorder {
        diagnostics,
        items: None,
    };
    collect_with_skips(tcx, &mut skips)
}

pub(crate) fn collect_with_skips(
    tcx: TyCtxt<'_>,
    skips: &mut SkipRecorder<'_>,
) -> Vec<(LocalDefId, Method)> {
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
            match method_with_skips(tcx, item, skips) {
                Ok(method) => methods.push((item.owner_id.def_id, method)),
                Err(_) if crate::hir::enum_method_target(tcx, item).is_some() => {}
                Err(reason) => skips.record(
                    SkipScope::Api,
                    "associated",
                    "associated",
                    "method",
                    tcx.def_path_str(item.owner_id.def_id.to_def_id()),
                    reason,
                ),
            }
        }
    }
    methods.sort_by(|(_, left), (_, right)| left.path.cmp(&right.path));
    methods
}

pub fn method(tcx: TyCtxt<'_>, item: &ImplItem<'_>, diagnostics: bool) -> Result<Method, String> {
    let mut skips = SkipRecorder {
        diagnostics,
        items: None,
    };
    method_with_skips(tcx, item, &mut skips)
}

fn method_with_skips(
    tcx: TyCtxt<'_>,
    item: &ImplItem<'_>,
    skips: &mut SkipRecorder<'_>,
) -> Result<Method, String> {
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
    let generic_impl = tcx.generics_of(impl_id).count() != 0;
    if !tcx.generics_of(id).own_params.is_empty()
        || (generic_impl
            && item
                .generics
                .params
                .iter()
                .any(|param| !param.is_elided_lifetime()))
    {
        return Err("method-level generic parameters are not supported".into());
    }
    if !tcx.visibility(id).is_public() {
        return Err("method is not public".into());
    }
    if sig.header.is_unsafe() || sig.header.is_async() {
        return Err("unsafe and async methods are not supported".into());
    }
    if generic_impl {
        return instantiate(tcx, item, impl_id, skips);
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
    let owner = ValueType::Struct(tcx.def_path_str(owner_def.did()));
    let src_file_path = crate::hir::source_path(tcx, item.span)?;
    if src_file_path != crate::hir::source_path(tcx, *span)? {
        return Err("owner and methods must be in the same source file".into());
    }
    let original = tcx.fn_sig(id).instantiate_identity();
    let sig = tcx.normalize_erasing_regions(env, original);
    build(
        tcx,
        item,
        owner_ty,
        owner,
        src_file_path,
        original.skip_normalization(),
        sig,
    )
}

fn instantiate<'tcx>(
    tcx: TyCtxt<'tcx>,
    item: &ImplItem<'_>,
    impl_id: DefId,
    skips: &mut SkipRecorder<'_>,
) -> Result<Method, String> {
    let id = item.owner_id.def_id.to_def_id();
    crate::generic::check_bounds(tcx, impl_id)?;
    crate::generic::check_simple_clauses(tcx, id)?;
    let owner = tcx.type_of(impl_id);
    let identity = owner.instantiate_identity().skip_normalization();
    let TyKind::Adt(def, args) = identity.kind() else {
        return Err("generic impl owner must be a named struct with one type parameter".into());
    };
    let [param] = args.as_slice() else {
        return Err("generic impl owner must take exactly one type argument".into());
    };
    let Some(owner_id) = def.did().as_local() else {
        return Err("generic impl owner is not local".into());
    };
    if !matches!(param.as_type().map(|ty| ty.kind()), Some(TyKind::Param(param)) if param.index == 0)
    {
        return Err("generic impl owner must use the impl type parameter directly".into());
    }
    let source = crate::hir::source_path(tcx, item.span)?;
    let mut chosen = None;
    for argument in ScalarArgument::SUPPORTED {
        let candidate = (|| {
            let args = crate::generic::scalar_args(tcx, argument);
            crate::generic::prove_bounds(tcx, impl_id, args)?;
            crate::generic::prove_bounds(tcx, id, args)?;
            let target = crate::generic_struct::definition(tcx, owner_id, argument)?;
            if target.src_file_path != source {
                return Err("owner and methods must be in the same source file".into());
            }
            let env = ty::TypingEnv::fully_monomorphized();
            let owner_ty = tcx.normalize_erasing_regions(env, owner.instantiate(tcx, args));
            let original = tcx.fn_sig(id).instantiate(tcx, args);
            let signature = tcx
                .try_normalize_erasing_regions(env, original)
                .map_err(|_| "could not resolve method signature type projection")?;
            build(
                tcx,
                item,
                owner_ty,
                ValueType::GenericStruct(target.ty),
                source.clone(),
                original.skip_normalization(),
                signature,
            )
        })();
        match candidate {
            Ok(method) if chosen.is_none() => {
                chosen = Some(method);
                if !skips.diagnostics && skips.items.is_none() {
                    break;
                }
            }
            Ok(method) => skips.record(
                SkipScope::Instantiation,
                "associated",
                "associated",
                "method",
                method.path,
                "only one instantiation per MIR body is selected",
            ),
            Err(reason) => skips.record(
                SkipScope::Instantiation,
                "associated",
                "associated",
                "method",
                format!(
                    "{}::<{}>::{}",
                    tcx.def_path_str(owner_id),
                    argument.rust_name(),
                    item.ident.name
                ),
                reason,
            ),
        }
    }
    chosen.ok_or_else(|| "no admissible concrete impl method".into())
}

fn build<'tcx>(
    tcx: TyCtxt<'tcx>,
    item: &ImplItem<'_>,
    owner_ty: Ty<'tcx>,
    owner: ValueType,
    src_file_path: String,
    original: ty::PolyFnSig<'tcx>,
    signature: ty::PolyFnSig<'tcx>,
) -> Result<Method, String> {
    let generic_owner = match &owner {
        ValueType::GenericStruct(ty) if ty.valid_path() => Some(ty.clone()),
        ValueType::Struct(name) if valid_path(name) => None,
        _ => return Err("unsupported Rust identifier in owner path".into()),
    };
    let owner_key = owner.owned_struct_key().unwrap().into_owned();
    let name = item.ident.name.as_str();
    if !valid_path(name) {
        return Err("unsupported Rust identifier in callable path".into());
    }
    let path = format!("{owner_key}::{name}");
    let id = item.owner_id.def_id.to_def_id();
    let sig = signature.skip_binder();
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
                if generic_owner.is_none() && *inner == owner_ty && call_lifetime(original) {
                    return Ok(ValueType::Reference {
                        owner: owner_key.clone(),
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
        Output::Value(owner)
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
            owner: owner_key,
            generic_owner,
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
