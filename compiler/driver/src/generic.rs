use std::path::Path;

use rustc_hir::{Item, ItemKind};
use rustc_infer::infer::TyCtxtInferExt;
use rustc_middle::ty::{self, Ty, TyCtxt, TyKind};
use rustc_span::def_id::{CRATE_DEF_ID, DefId, LOCAL_CRATE, LocalDefId};
use rustc_trait_selection::traits::{Obligation, ObligationCause, ObligationCtxt};

use rusty_unit_core::generic::{Catalog, Instantiation, SCHEMA_VERSION, ScalarArgument, Target};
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
    let structs = crate::generic_struct::definitions_with_skips(tcx, &mut skips);
    let struct_consumers = crate::generic_struct::collect_with_skips(tcx, &mut skips)
        .into_iter()
        .map(|(_, consumer)| consumer)
        .collect::<Vec<_>>();
    let catalog = Catalog {
        schema_version: if structs.is_empty() && struct_consumers.is_empty() {
            1
        } else {
            SCHEMA_VERSION
        },
        name: tcx.crate_name(LOCAL_CRATE).to_string(),
        targets: collect_with_skips(tcx, &mut skips)
            .into_iter()
            .map(|(_, target)| target)
            .collect(),
        structs,
        struct_consumers,
    };
    crate::output::write(
        output,
        serde_json::to_vec_pretty(&catalog).map_err(|error| error.to_string())?,
    )
}

pub fn collect(tcx: TyCtxt<'_>, diagnostics: bool) -> Vec<(LocalDefId, Target)> {
    let mut skips = SkipRecorder {
        diagnostics,
        items: None,
    };
    collect_with_skips(tcx, &mut skips)
}

pub(crate) fn collect_with_skips(
    tcx: TyCtxt<'_>,
    skips: &mut SkipRecorder<'_>,
) -> Vec<(LocalDefId, Target)> {
    let mut targets: Vec<_> = tcx
        .hir_crate_items(())
        .free_items()
        .filter_map(|id| {
            let item = tcx.hir_item(id);
            let id = item.owner_id.def_id;
            if !matches!(item.kind, ItemKind::Fn { .. }) || tcx.generics_of(id).count() == 0 {
                return None;
            }
            match target_with_skips(tcx, item, skips) {
                Ok(target) => Some((id, target)),
                Err(reason) => {
                    skips.record(
                        SkipScope::Api,
                        "generic",
                        "generic",
                        "generic_function",
                        tcx.def_path_str(id),
                        reason,
                    );
                    None
                }
            }
        })
        .collect();
    targets.sort_by(|(_, left), (_, right)| left.path.cmp(&right.path));
    targets
}

pub fn target(tcx: TyCtxt<'_>, item: &Item<'_>, diagnostics: bool) -> Result<Target, String> {
    let mut skips = SkipRecorder {
        diagnostics,
        items: None,
    };
    target_with_skips(tcx, item, &mut skips)
}

fn target_with_skips(
    tcx: TyCtxt<'_>,
    item: &Item<'_>,
    skips: &mut SkipRecorder<'_>,
) -> Result<Target, String> {
    let ItemKind::Fn { sig, .. } = item.kind else {
        return Err("not a free function".into());
    };
    let id = item.owner_id.def_id.to_def_id();
    if tcx.parent(id) != CRATE_DEF_ID.to_def_id()
        || !tcx.visibility(id).is_public()
        || item.span.from_expansion()
        || sig.header.is_unsafe()
        || sig.header.is_async()
    {
        return Err("only public, safe, synchronous crate-root functions are supported".into());
    }
    check_bounds(tcx, id)?;
    let path = tcx.def_path_str(id);
    if !valid_path(&path) || path.contains("::") {
        return Err("unsupported function path".into());
    }
    let original = tcx.fn_sig(id);
    let identity = original.instantiate_identity().skip_binder();
    if identity.abi() != rustc_abi::ExternAbi::Rust || identity.c_variadic() {
        return Err("non-Rust ABIs and variadic functions are not supported".into());
    }
    if !identity
        .inputs()
        .iter()
        .any(|ty| matches!(ty.kind(), TyKind::Param(_)))
    {
        return Err("the type parameter must occur as an input".into());
    }
    let scalar_or_param = |ty| scalar(ty).is_ok() || matches!(ty.kind(), TyKind::Param(_));
    if !identity.inputs().iter().copied().all(scalar_or_param)
        || !(identity.output().is_unit() || scalar_or_param(identity.output()))
    {
        return Err("only scalar or type-parameter signature types are supported".into());
    }
    let src_file_path = crate::hir::source_path(tcx, item.span)?;
    let mut chosen = None;
    for type_argument in ScalarArgument::SUPPORTED {
        let args = scalar_args(tcx, type_argument);
        let result = prove_bounds(tcx, id, args).and_then(|()| {
            let sig = tcx
                .normalize_erasing_regions(
                    ty::TypingEnv::fully_monomorphized(),
                    original.instantiate(tcx, args),
                )
                .skip_binder();
            scalar_signature(sig.inputs(), sig.output())
        });
        match result {
            Ok(signature) if chosen.is_none() => {
                chosen = Some(Instantiation {
                    type_argument,
                    signature,
                });
                if !skips.diagnostics && skips.items.is_none() {
                    break;
                }
            }
            Ok(_) => skips.record(
                SkipScope::Instantiation,
                "generic",
                "generic",
                "generic_function",
                format!("{path}::<{}>", type_argument.rust_name()),
                "only one instantiation per MIR body is selected",
            ),
            Err(reason) => skips.record(
                SkipScope::Instantiation,
                "generic",
                "generic",
                "generic_function",
                format!("{path}::<{}>", type_argument.rust_name()),
                reason,
            ),
        }
    }
    let instantiation = chosen.ok_or("no admissible scalar instantiation")?;
    Ok(Target {
        path,
        src_file_path,
        instantiation,
    })
}

fn scalar_signature(inputs: &[Ty<'_>], output: Ty<'_>) -> Result<Signature, &'static str> {
    Ok(Signature {
        parameters: inputs
            .iter()
            .copied()
            .map(scalar)
            .collect::<Result<_, _>>()?,
        output: if output.is_unit() {
            Output::Unit
        } else {
            Output::Value(scalar(output)?)
        },
    })
}

pub fn scalar(ty: Ty<'_>) -> Result<ValueType, &'static str> {
    match ty.kind() {
        TyKind::Int(ty::IntTy::I32) => Ok(ValueType::I32),
        TyKind::Bool => Ok(ValueType::Bool),
        _ => Err("unsupported concrete signature type"),
    }
}

pub fn scalar_args(tcx: TyCtxt<'_>, argument: ScalarArgument) -> ty::GenericArgs<'_> {
    let concrete = match argument {
        ScalarArgument::I32 => tcx.types.i32,
        ScalarArgument::Bool => tcx.types.bool,
    };
    tcx.mk_args(&[concrete.into()])
}

pub fn check_bounds(tcx: TyCtxt<'_>, id: DefId) -> Result<(), &'static str> {
    let generics = tcx.generics_of(id);
    if generics.parent_count != 0
        || !matches!(generics.own_params.as_slice(), [param] if matches!(param.kind, ty::GenericParamDefKind::Type { synthetic: false, .. }))
        || generics.has_late_bound_regions.is_some()
    {
        return Err(
            "exactly one explicit type parameter and no lifetime or const parameters are supported",
        );
    }
    if tcx.clauses_of(id).parent.is_some() {
        return Err("only standalone generic bounds are supported");
    }
    check_simple_clauses(tcx, id)
}

pub fn check_simple_clauses(tcx: TyCtxt<'_>, id: DefId) -> Result<(), &'static str> {
    if tcx.clauses_of(id).clauses.iter().any(|(clause, _)| {
        let kind = clause.kind();
        !kind.bound_vars().is_empty() || !matches!(kind.skip_binder(), ty::ClauseKind::Trait(predicate)
            if predicate.trait_ref.args.len() == 1 && matches!(predicate.self_ty().kind(), TyKind::Param(_)))
    }) {
        return Err("only simple trait bounds on the type parameter are supported");
    }
    Ok(())
}

pub fn prove_bounds<'tcx>(
    tcx: TyCtxt<'tcx>,
    id: DefId,
    args: ty::GenericArgs<'tcx>,
) -> Result<(), &'static str> {
    let infcx = tcx.infer_ctxt().build(ty::TypingMode::non_body_analysis());
    let ocx = ObligationCtxt::new(&infcx);
    let param_env = ty::ParamEnv::empty();
    let cause = ObligationCause::dummy();
    for (clause, _) in tcx.clauses_of(id).instantiate_own(tcx, args) {
        let clause = ocx.normalize(&cause, param_env, clause);
        ocx.register_obligation(Obligation::new(tcx, cause.clone(), param_env, clause));
    }
    if !ocx.evaluate_obligations_error_on_ambiguity().no_errors() {
        return Err("trait obligations not proven");
    }
    Ok(())
}
