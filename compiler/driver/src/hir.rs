use std::collections::BTreeMap;
use std::path::PathBuf;

use rustc_hir::def::{CtorKind, DefKind};
use rustc_hir::{ImplItem, ImplItemImplKind, ImplItemKind, Item, ItemKind, VariantData};
use rustc_middle::ty::{self, Ty, TyCtxt, TyKind};
use rustc_span::def_id::{DefId, LOCAL_CRATE};
use rustc_span::{FileName, Span, Symbol};

use rusty_unit_core::report::{SKIP_REPORT_SCHEMA_VERSION, SkipReport, SkipScope, SkippedItem};
use rusty_unit_core::test_case::{Output, Signature, UnitEnum, ValueType, valid_path};

use crate::model::{Analysis, Callable, Function, Param, Primitive, Struct, StructInit, Type};

pub(crate) struct SkipRecorder<'a> {
    pub(crate) diagnostics: bool,
    pub(crate) items: Option<&'a mut Vec<SkippedItem>>,
}

impl SkipRecorder<'_> {
    pub(crate) fn record(
        &mut self,
        scope: SkipScope,
        stage: &str,
        prefix: &str,
        kind: &str,
        path: impl Into<String>,
        reason: impl Into<String>,
    ) {
        let path = path.into();
        let reason = reason.into();
        if self.diagnostics {
            eprintln!("rusty-unit-driver: {prefix}: skipping {path}: {reason}");
        }
        if let Some(items) = self.items.as_deref_mut() {
            items.push(SkippedItem {
                scope,
                stage: stage.into(),
                kind: kind.into(),
                path,
                reason,
            });
        }
    }
}

pub struct Options {
    pub output: Option<PathBuf>,
    pub report: Option<PathBuf>,
    pub methods: Option<PathBuf>,
    pub generics: Option<PathBuf>,
    pub skipped: Option<PathBuf>,
    pub crate_name: String,
}

impl Options {
    pub fn from_env() -> Result<Option<Self>, String> {
        let output = crate::output::optional_path("RU_HIR_OUTPUT")?;
        let report = crate::output::optional_path("RU_HIR_REPORT")?;
        let methods = crate::output::optional_path("RU_ASSOCIATED_OUTPUT")?;
        let generics = crate::output::optional_path("RU_GENERIC_OUTPUT")?;
        let skipped = crate::output::optional_path("RU_SKIPPED_OUTPUT")?;
        if output.is_none()
            && report.is_none()
            && methods.is_none()
            && generics.is_none()
            && skipped.is_none()
        {
            return Ok(None);
        }
        let crate_name = crate::output::crate_name()?;
        Ok(Some(Self {
            output,
            report,
            methods,
            generics,
            skipped,
            crate_name,
        }))
    }

    pub fn write(&self, tcx: TyCtxt<'_>) -> Result<(), String> {
        let mut skipped_items = self.skipped.as_ref().map(|_| Vec::new());
        if let Some(path) = &self.methods {
            crate::associated::write(tcx, path, skipped_items.as_mut())?;
        } else if let Some(items) = skipped_items.as_mut() {
            let mut skips = SkipRecorder {
                diagnostics: false,
                items: Some(items),
            };
            let _ = crate::associated::collect_with_skips(tcx, &mut skips);
        }
        if let Some(path) = &self.generics {
            crate::generic::write(tcx, path, skipped_items.as_mut())?;
        } else if let Some(items) = skipped_items.as_mut() {
            let mut skips = SkipRecorder {
                diagnostics: false,
                items: Some(items),
            };
            let _ = crate::generic_struct::definitions_with_skips(tcx, &mut skips);
            let _ = crate::generic_struct::collect_with_skips(tcx, &mut skips);
            let _ = crate::generic::collect_with_skips(tcx, &mut skips);
        }
        let write_hir = self.output.is_some() || self.report.is_some();
        if write_hir || skipped_items.is_some() {
            let mut skips = SkipRecorder {
                diagnostics: write_hir,
                items: skipped_items.as_mut(),
            };
            let analysis = analyze(tcx, &mut skips);
            if let Some(path) = &self.output {
                let bytes =
                    serde_json::to_vec_pretty(&analysis).map_err(|error| error.to_string())?;
                crate::output::write(path, bytes)?;
            }
            if let Some(path) = &self.report {
                crate::output::write(path, crate::report::hir(&analysis))?;
            }
        }
        if let (Some(path), Some(mut items)) = (&self.skipped, skipped_items) {
            items.sort();
            items.dedup();
            let report = SkipReport {
                schema_version: SKIP_REPORT_SCHEMA_VERSION,
                name: tcx.crate_name(LOCAL_CRATE).to_string(),
                driver_report_available: true,
                items,
            };
            let bytes = serde_json::to_vec_pretty(&report).map_err(|error| error.to_string())?;
            crate::output::write(path, bytes)?;
        }
        Ok(())
    }
}

fn analyze(tcx: TyCtxt<'_>, skips: &mut SkipRecorder<'_>) -> Analysis {
    let mut callables = Vec::new();
    for item_id in tcx.hir_crate_items(()).free_items() {
        let item = tcx.hir_item(item_id);
        let def_id = item.owner_id.def_id.to_def_id();
        let (kind, result) = match item.kind {
            ItemKind::Fn { .. } => ("function", function(tcx, item).map(Callable::Function)),
            ItemKind::Struct(_, _, VariantData::Struct { fields, .. }) => (
                "struct",
                struct_init(tcx, item, fields).map(Callable::StructInit),
            ),
            ItemKind::Struct(..) => (
                "struct",
                Err("tuple and unit structs are not supported yet".into()),
            ),
            ItemKind::Enum(..) => {
                if tcx.visibility(def_id).is_public()
                    && unit_enum(tcx, def_id).is_none()
                    && let Some(items) = skips.items.as_deref_mut()
                {
                    items.push(SkippedItem {
                        scope: SkipScope::Api,
                        stage: "hir".into(),
                        kind: "enum".into(),
                        path: tcx.def_path_str(def_id),
                        reason:
                            "only accessible local enums with 1..=32 unit variants are supported"
                                .into(),
                    });
                }
                continue;
            }
            ItemKind::Trait { .. } => {
                if tcx.visibility(def_id).is_public()
                    && let Some(items) = skips.items.as_deref_mut()
                {
                    items.push(SkippedItem {
                        scope: SkipScope::Api,
                        stage: "hir".into(),
                        kind: "trait".into(),
                        path: tcx.def_path_str(def_id),
                        reason: "traits are not supported yet".into(),
                    });
                }
                continue;
            }
            // Modules are traversed via hir_crate_items. Constants and other
            // non-callable items are outside this milestone.
            _ => continue,
        };
        match result {
            Ok(callable) => callables.push(callable),
            Err(reason) => {
                skips.record(
                    SkipScope::Api,
                    "hir",
                    "HIR",
                    kind,
                    tcx.def_path_str(def_id),
                    reason,
                );
            }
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
    check_module_parents(tcx, def_id)?;
    Ok(def_id)
}

fn check_module_parents(tcx: TyCtxt<'_>, def_id: DefId) -> Result<(), String> {
    let mut parent = tcx.opt_parent(def_id);
    while let Some(def_id) = parent {
        if tcx.def_kind(def_id) != DefKind::Mod {
            return Err(
                "items nested inside functions are not callable from generated tests".into(),
            );
        }
        parent = tcx.opt_parent(def_id);
    }
    Ok(())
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
    CowStrResult,
    CowStr,
}

/// Native parser discovery does not need to represent a discarded return type
/// in the legacy HIR wire format.
pub(crate) fn string_target(
    tcx: TyCtxt<'_>,
    item: &Item<'_>,
) -> Option<(String, String, StringReturn)> {
    let Ok((def_id, sig)) = checked_function(tcx, item) else {
        return inferred_cow_string_target(tcx, item);
    };
    let [argument] = sig.inputs() else {
        return None;
    };
    if !matches!(argument.kind(), TyKind::Ref(_, inner, mutability)
        if matches!(inner.kind(), TyKind::Str) && !mutability.is_mut())
        || !tcx.visibility(def_id).is_public()
    {
        return None;
    }

    if !accessible_from_root(tcx, def_id) {
        return None;
    }
    let output = match sig.output().kind() {
        TyKind::Adt(def, args) if tcx.is_diagnostic_item(rustc_span::sym::Result, def.did()) => {
            if matches!(args.type_at(0).kind(), TyKind::Adt(payload, _)
                if tcx.is_diagnostic_item(Symbol::intern("Duration"), payload.did()))
            {
                StringReturn::DurationResult
            } else if cow_str(tcx, args.type_at(0)) {
                StringReturn::CowStrResult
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

fn cow_str<'tcx>(tcx: TyCtxt<'tcx>, ty: Ty<'tcx>) -> bool {
    matches!(ty.kind(), TyKind::Adt(def, args)
        if tcx.is_diagnostic_item(Symbol::intern("Cow"), def.did())
            && args.type_at(1) == tcx.types.str_)
}

/// Check the one literal-backed instantiation of `fn<'a>(impl Into<Cow<'a, str>>) -> Cow<'a, str>`.
fn inferred_cow_string_target(
    tcx: TyCtxt<'_>,
    item: &Item<'_>,
) -> Option<(String, String, StringReturn)> {
    let ItemKind::Fn { sig, .. } = item.kind else {
        return None;
    };
    let id = item.owner_id.def_id.to_def_id();
    if item.span.from_expansion()
        || sig.header.is_unsafe()
        || sig.header.is_async()
        || !tcx.visibility(id).is_public()
        || check_module_parents(tcx, id).is_err()
        || !accessible_from_root(tcx, id)
    {
        return None;
    }
    let generics = tcx.generics_of(id);
    let [lifetime, parameter] = generics.own_params.as_slice() else {
        return None;
    };
    if generics.parent_count != 0
        || !matches!(lifetime.kind, ty::GenericParamDefKind::Lifetime)
        || !matches!(
            parameter.kind,
            ty::GenericParamDefKind::Type {
                synthetic: true,
                ..
            }
        )
    {
        return None;
    }
    let sig = tcx.fn_sig(id).instantiate_identity().skip_binder();
    let [input] = sig.inputs() else { return None };
    let output = sig.output();
    if sig.abi() != rustc_abi::ExternAbi::Rust
        || sig.c_variadic()
        || !matches!(input.kind(), TyKind::Param(param) if param.index == parameter.index)
        || !cow_str(tcx, output)
        || !tcx.clauses_of(id).clauses.iter().any(|(clause, _)| {
            matches!(clause.kind().skip_binder(), ty::ClauseKind::Trait(pred)
                if tcx.is_diagnostic_item(Symbol::intern("Into"), pred.trait_ref.def_id)
                    && pred.self_ty() == *input && pred.trait_ref.args.type_at(1) == output)
        })
    {
        return None;
    }
    let region = tcx.lifetimes.re_static;
    let literal = Ty::new_imm_ref(tcx, region, tcx.types.str_);
    let args = tcx.mk_args(&[region.into(), literal.into()]);
    crate::generic::prove_bounds(tcx, id, args).ok()?;
    Some((
        tcx.def_path_str(id),
        source_path(tcx, item.span).ok()?,
        StringReturn::CowStr,
    ))
}

/// One local unit enum and one i32, in either order. The return is discarded.
pub(crate) fn enum_target(tcx: TyCtxt<'_>, item: &Item<'_>) -> Option<(String, String, Signature)> {
    let (def_id, sig) = checked_function(tcx, item).ok()?;
    if !tcx.visibility(def_id).is_public() || !accessible_from_root(tcx, def_id) {
        return None;
    }
    let [first, second] = sig.inputs() else {
        return None;
    };
    let (enum_ty, enum_first) = match (*first == tcx.types.i32, *second == tcx.types.i32) {
        (true, false) => (*second, false),
        (false, true) => (*first, true),
        _ => return None,
    };
    let TyKind::Adt(def, args) = enum_ty.kind() else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    let enum_ty = ValueType::UnitEnum(unit_enum(tcx, def.did())?);
    let name = tcx.def_path_str(def_id);
    if !valid_path(&name) {
        return None;
    }
    let parameters = if enum_first {
        vec![enum_ty, ValueType::I32]
    } else {
        vec![ValueType::I32, enum_ty]
    };
    let output = if sig.output().is_unit() {
        Output::Unit
    } else {
        Output::DiscardOnly
    };
    Some((
        name,
        source_path(tcx, item.span).ok()?,
        Signature { parameters, output },
    ))
}

fn unit_enum(tcx: TyCtxt<'_>, id: DefId) -> Option<UnitEnum> {
    id.as_local()?;
    if !accessible_from_root(tcx, id) {
        return None;
    }
    unit_enum_at(tcx, id, tcx.def_path_str(id))
}

fn unit_enum_at(tcx: TyCtxt<'_>, id: DefId, path: String) -> Option<UnitEnum> {
    let local = id.as_local()?;
    if tcx.def_kind(id) != DefKind::Enum
        || tcx.generics_of(id).count() != 0
        || tcx.def_span(local).from_expansion()
    {
        return None;
    }
    if !valid_path(&path) {
        return None;
    }
    let def = tcx.adt_def(id);
    let variants = def.variants();
    if !(1..=32).contains(&variants.len()) {
        return None;
    }
    let variants = variants
        .iter()
        .map(|variant| {
            let name = variant.name.to_string();
            (variant.ctor_kind() == Some(CtorKind::Const) && valid_path(&name)).then_some(name)
        })
        .collect::<Option<Vec<_>>>()?;
    Some(UnitEnum { path, variants })
}

/// Public inherent methods for the bounded board test protocols.
pub(crate) fn repeated_move_target(
    tcx: TyCtxt<'_>,
    item: &ImplItem<'_>,
) -> Option<(String, String, Signature)> {
    let ImplItemKind::Fn(header, _) = item.kind else {
        return None;
    };
    let id = item.owner_id.def_id.to_def_id();
    if !matches!(item.impl_kind, ImplItemImplKind::Inherent { .. })
        || !tcx.visibility(id).is_public()
        || item.span.from_expansion()
        || header.header.is_unsafe()
        || header.header.is_async()
        || tcx.generics_of(id).count() != 0
    {
        return None;
    }
    let env = ty::TypingEnv::non_body_analysis(tcx, id);
    let owner =
        tcx.normalize_erasing_regions(env, tcx.type_of(tcx.parent(id)).instantiate_identity());
    let TyKind::Adt(owner_def, generics) = owner.kind() else {
        return None;
    };
    if !owner_def.is_struct() || !generics.is_empty() || !owner_def.did().is_local() {
        return None;
    }
    let sig = tcx
        .normalize_erasing_regions(env, tcx.fn_sig(id).instantiate_identity())
        .skip_binder();
    let TyKind::Adt(result, args) = sig.output().kind() else {
        return None;
    };
    if sig.abi() != rustc_abi::ExternAbi::Rust || sig.c_variadic() {
        return None;
    }
    let is_result = tcx.is_diagnostic_item(rustc_span::sym::Result, result.did());
    let is_option = tcx.is_diagnostic_item(rustc_span::sym::Option, result.did());
    let owner_path = callable_type_path(tcx, owner_def.did())?;
    let has_self = matches!(
        tcx.associated_item(id).kind,
        ty::AssocKind::Fn { has_self: true, .. }
    );
    let output = match sig.inputs() {
        [] if is_result
            && !has_self
            && args.type_at(0) == owner
            && (args.type_at(1).is_never()
                || matches!(args.type_at(1).kind(), TyKind::Adt(error, error_args)
                    if error_args.is_empty() && error.is_enum() && error.variants().is_empty())) =>
        {
            Output::MoveConstructor {
                owner: owner_path.clone(),
            }
        }
        [receiver, row, column]
            if is_result
                && has_self
                && *row == tcx.types.usize
                && *column == tcx.types.usize
                && args.type_at(0).is_unit()
                && matches!(receiver.kind(), TyKind::Ref(_, inner, mutability)
                if *inner == owner && mutability.is_mut()) =>
        {
            let TyKind::Adt(error, error_args) = args.type_at(1).kind() else {
                return None;
            };
            if !error_args.is_empty() {
                return None;
            }
            let error = unit_enum_at(tcx, error.did(), callable_type_path(tcx, error.did())?)?;
            Output::MoveMethod {
                owner: owner_path.clone(),
                error,
            }
        }
        [receiver, row, column]
            if is_option
                && has_self
                && *row == tcx.types.usize
                && *column == tcx.types.usize
                && matches!(receiver.kind(), TyKind::Ref(_, inner, mutability)
                    if *inner == owner && !mutability.is_mut()) =>
        {
            let TyKind::Adt(player, player_args) = args.type_at(0).kind() else {
                return None;
            };
            if !player_args.is_empty() {
                return None;
            }
            let player = unit_enum_at(tcx, player.did(), callable_type_path(tcx, player.did())?)?;
            Output::BoardRead {
                owner: owner_path.clone(),
                player: Some(player),
            }
        }
        [receiver]
            if has_self
                && args.is_empty()
                && matches!(receiver.kind(),
            TyKind::Ref(_, inner, mutability) if *inner == owner && !mutability.is_mut()) =>
        {
            let player = unit_enum_at(tcx, result.did(), callable_type_path(tcx, result.did())?)?;
            Output::BoardPlayer {
                owner: owner_path.clone(),
                player,
            }
        }
        _ => return None,
    };
    let name = format!("{owner_path}::{}", item.ident.name);
    if !valid_path(&name) {
        return None;
    }
    Some((
        name,
        source_path(tcx, item.span).ok()?,
        Signature {
            parameters: Vec::new(),
            output,
        },
    ))
}

/// Use a compiler-resolved public alias if the definition is in a hidden child module.
fn callable_type_path(tcx: TyCtxt<'_>, id: DefId) -> Option<String> {
    if !id.is_local() || !tcx.visibility(id).is_public() {
        return None;
    }
    if accessible_from_root(tcx, id) {
        return Some(tcx.def_path_str(id));
    }
    let parent = tcx.opt_parent(tcx.opt_parent(id)?)?;
    if tcx.def_kind(parent) != DefKind::Mod || !accessible_from_root(tcx, parent) {
        return None;
    }
    let export = tcx
        .module_children_local(parent.expect_local())
        .iter()
        .filter(|child| child.vis.is_public() && child.res.opt_def_id() == Some(id))
        .min_by_key(|child| child.ident.name.as_str())?;
    let name = export.ident.name;
    Some(if parent.is_crate_root() {
        name.to_string()
    } else {
        format!("{}::{name}", tcx.def_path_str(parent))
    })
}

/// Public inherent `fn(self, i32) -> u8` or `fn(self) -> Self` on a local unit enum.
pub(crate) fn enum_method_target(
    tcx: TyCtxt<'_>,
    item: &ImplItem<'_>,
) -> Option<(String, String, Signature)> {
    let ImplItemKind::Fn(header, _) = item.kind else {
        return None;
    };
    let id = item.owner_id.def_id.to_def_id();
    if !matches!(item.impl_kind, ImplItemImplKind::Inherent { .. })
        || !matches!(
            tcx.associated_item(id).kind,
            ty::AssocKind::Fn { has_self: true, .. }
        )
        || !tcx.visibility(id).is_public()
        || item.span.from_expansion()
        || header.header.is_unsafe()
        || header.header.is_async()
        || tcx.generics_of(id).count() != 0
    {
        return None;
    }
    let env = ty::TypingEnv::non_body_analysis(tcx, id);
    let owner =
        tcx.normalize_erasing_regions(env, tcx.type_of(tcx.parent(id)).instantiate_identity());
    let TyKind::Adt(def, args) = owner.kind() else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    let sig = tcx
        .normalize_erasing_regions(env, tcx.fn_sig(id).instantiate_identity())
        .skip_binder();
    if sig.abi() != rustc_abi::ExternAbi::Rust || sig.c_variadic() {
        return None;
    }
    let output = if sig.inputs() == [owner, tcx.types.i32] && sig.output() == tcx.types.u8 {
        Output::CheckableU8
    } else if sig.inputs() == [owner] && sig.output() == owner {
        Output::CheckableEnum
    } else {
        return None;
    };
    let ty = unit_enum(tcx, def.did())?;
    let method = item.ident.name.as_str();
    if !valid_path(method) {
        return None;
    }
    let name = format!("{}::{method}", ty.path);
    let mut parameters = vec![ValueType::UnitEnum(ty)];
    if output == Output::CheckableU8 {
        parameters.push(ValueType::I32);
    }
    let signature = Signature { parameters, output };
    Some((name, source_path(tcx, item.span).ok()?, signature))
}

/// Use the definition's crate-relative path, not an inferred re-export.
fn accessible_from_root(tcx: TyCtxt<'_>, mut id: DefId) -> bool {
    let root = LOCAL_CRATE.as_def_id();
    while id != root {
        if !tcx.visibility(id).is_accessible_from(root, tcx) {
            return false;
        }
        let Some(parent) = tcx.opt_parent(id) else {
            return false;
        };
        id = parent;
    }
    true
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
