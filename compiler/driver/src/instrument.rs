//! Opt-in block coverage and conservative branch and integer switch instrumentation.

use std::collections::HashMap;
use std::sync::OnceLock;

use rustc_hir::{ItemKind, Node};
use rustc_interface::interface::Config;
use rustc_middle::mir::{
    self, BasicBlock, BasicBlockData, CallSource, CastKind, ConstOperand, Local, LocalDecl,
    Operand, Place, Rvalue, Statement, StatementKind, Terminator, TerminatorKind, UnwindAction,
};
use rustc_middle::ty::{self, Ty, TyCtxt};
use rustc_span::Spanned;
use rustc_span::def_id::{DefId, LOCAL_CRATE, LocalDefId};

type Provider = for<'tcx> fn(TyCtxt<'tcx>, LocalDefId) -> &'tcx mir::Body<'tcx>;
static ORIGINAL: OnceLock<Provider> = OnceLock::new();

pub fn from_env() -> Result<Option<String>, String> {
    match std::env::var("RU_INSTRUMENT") {
        Err(std::env::VarError::NotPresent) => Ok(None),
        Ok(value) if value == "0" => Ok(None),
        Ok(value) if value == "1" => {
            if std::env::var_os("RU_MIR_OUTPUT").is_some() {
                return Err("analyze MIR and instrument in separate builds; RU_MIR_OUTPUT and RU_INSTRUMENT=1 cannot be combined".into());
            }
            Ok(Some(crate::output::crate_name()?))
        }
        _ => Err("RU_INSTRUMENT must be 0 or 1".into()),
    }
}

pub fn configure(config: &mut Config, target: &str) {
    if config.opts.crate_name.as_deref() != Some(target) {
        return;
    }
    // Do not load optimized bodies cached before the instrumentation was enabled.
    config.opts.incremental = None;
    config.override_queries = Some(|_, providers| {
        if ORIGINAL.set(providers.queries.optimized_mir).is_err() {
            panic!("instrumentation provider initialized twice");
        }
        providers.queries.optimized_mir = instrument;
    });
}

fn instrument<'tcx>(tcx: TyCtxt<'tcx>, def: LocalDefId) -> &'tcx mir::Body<'tcx> {
    let original = ORIGINAL.get().expect("missing original MIR provider")(tcx, def);
    let name = tcx.def_path_str(def.to_def_id());
    if name.starts_with("rusty_monitor::") || name.split("::").any(|part| part == "rusty_tests") {
        return original;
    }
    let name = match tcx.hir_node_by_def_id(def) {
        Node::Item(item) if matches!(item.kind, ItemKind::Fn { .. }) => {
            let eligible = if tcx.generics_of(def).count() == 0 {
                crate::hir::function(tcx, item).is_ok()
                    || crate::hir::string_target(tcx, item).is_some()
                    || crate::hir::enum_target(tcx, item).is_some()
                    || crate::generic_struct::consumer(tcx, item)
                        .is_some_and(|target| target.is_ok())
            } else {
                crate::hir::string_target(tcx, item).is_some()
                    || crate::generic::target(tcx, item, false).is_ok()
            };
            if !eligible {
                return original;
            }
            name
        }
        Node::ImplItem(item) => {
            if let Some((name, _, _)) = crate::hir::enum_method_target(tcx, item)
                .or_else(|| crate::hir::repeated_move_target(tcx, item))
            {
                name
            } else {
                let Ok(method) = crate::associated::method(tcx, item, false) else {
                    return original;
                };
                method.path
            }
        }
        _ => return original,
    };
    let block_helper = helper(tcx, "trace_block", &[tcx.types.u64, tcx.types.u64]);
    let branches = crate::branch::collect(tcx, original);
    let mut body = original.clone();
    let span = body.span;
    let destination = body.local_decls.push(LocalDecl::new(tcx.types.unit, span));
    let function_id =
        rusty_unit_core::mir_model::trace_id(tcx.crate_name(LOCAL_CRATE).as_str(), &name);
    // A comparison defined in one block but switched on in another needs its
    // operand snapshots captured in the comparison's own block, before later
    // mutation or StorageDead. The switch block then reads those locals.
    let mut snapshots: HashMap<
        BasicBlock,
        Vec<(usize, Local, Local, Operand<'tcx>, Operand<'tcx>)>,
    > = HashMap::new();
    for branch in &branches {
        if let Some(comparison) = &branch.comparison {
            if comparison.block != branch.block {
                let left = body.local_decls.push(LocalDecl::new(tcx.types.i128, span));
                let right = body.local_decls.push(LocalDecl::new(tcx.types.i128, span));
                snapshots.entry(comparison.block).or_default().push((
                    comparison.statement,
                    left,
                    right,
                    comparison.left.clone(),
                    comparison.right.clone(),
                ));
            }
        }
    }
    let original_blocks: Vec<_> = body.basic_blocks.indices().collect();
    for block in original_blocks {
        // The first milestone measures normal-flow blocks, not unwinding cleanup.
        if body.basic_blocks[block].is_cleanup {
            continue;
        }
        let mut data = body.basic_blocks[block].clone();
        let source_info = data.terminator.source_info;
        // Capture operands for comparisons defined here but switched on later.
        // Insert from the last position backwards so earlier statement indices
        // stay valid while the same block hosts several snapshots.
        if let Some(pending) = snapshots.get(&block) {
            let mut pending = pending.clone();
            pending.sort_by(|left, right| right.0.cmp(&left.0));
            for (statement, left, right, left_operand, right_operand) in pending {
                for (offset, (target, operand)) in [(left, left_operand), (right, right_operand)]
                    .into_iter()
                    .enumerate()
                {
                    data.statements.insert(
                        statement + offset + 1,
                        Statement::new(
                            source_info,
                            StatementKind::Assign(Box::new((
                                Place::from(target),
                                Rvalue::Cast(CastKind::IntToInt, operand.to_copy(), tcx.types.i128),
                            ))),
                        ),
                    );
                }
            }
        }
        if let Some(branch) = branches.iter().find(|branch| branch.block == block) {
            let TerminatorKind::SwitchInt { discr, .. } = &data.terminator.kind else {
                unreachable!();
            };
            let actual = discr.to_copy();
            let mut args = vec![
                unsigned(tcx, function_id, span),
                unsigned(tcx, block.as_usize() as u64, span),
                unsigned(tcx, branch.true_target.as_usize() as u64, span),
                unsigned(tcx, branch.false_target.as_usize() as u64, span),
            ];
            let branch_helper;
            if let Some(comparison) = &branch.comparison {
                // Snapshot *before* evaluating the comparison, while operands
                // are still live. The later switch may occur after mutation or
                // StorageDead of an original operand. A cross-block comparison
                // was already snapshotted in its own block above.
                let (left, right) = if comparison.block == block {
                    let left = body.local_decls.push(LocalDecl::new(tcx.types.i128, span));
                    let right = body.local_decls.push(LocalDecl::new(tcx.types.i128, span));
                    for (offset, (destination, operand)) in
                        [(left, &comparison.left), (right, &comparison.right)]
                            .into_iter()
                            .enumerate()
                    {
                        data.statements.insert(
                            comparison.statement + offset,
                            Statement::new(
                                source_info,
                                StatementKind::Assign(Box::new((
                                    Place::from(destination),
                                    Rvalue::Cast(
                                        CastKind::IntToInt,
                                        operand.to_copy(),
                                        tcx.types.i128,
                                    ),
                                ))),
                            ),
                        );
                    }
                    (left, right)
                } else {
                    snapshots[&comparison.block]
                        .iter()
                        .find(|(statement, _, _, _, _)| *statement == comparison.statement)
                        .map(|(_, left, right, _, _)| (*left, *right))
                        .expect("cross-block snapshot was planned for every switch")
                };
                args.extend([
                    Operand::Copy(Place::from(left)),
                    Operand::Copy(Place::from(right)),
                    unsigned(tcx, comparison.operator as u64, span),
                    Operand::Constant(Box::new(ConstOperand {
                        span,
                        user_ty: None,
                        const_: mir::Const::from_bool(tcx, comparison.negated),
                    })),
                    actual,
                ]);
                branch_helper = helper(
                    tcx,
                    "trace_branch_int",
                    &[
                        tcx.types.u64,
                        tcx.types.u64,
                        tcx.types.u64,
                        tcx.types.u64,
                        tcx.types.i128,
                        tcx.types.i128,
                        tcx.types.u64,
                        tcx.types.bool,
                        tcx.types.bool,
                    ],
                );
            } else {
                args.push(actual);
                branch_helper = helper(
                    tcx,
                    "trace_branch_bool",
                    &[
                        tcx.types.u64,
                        tcx.types.u64,
                        tcx.types.u64,
                        tcx.types.u64,
                        tcx.types.bool,
                    ],
                );
            }
            let switch = body
                .basic_blocks_mut()
                .push(BasicBlockData::new(data.terminator.clone(), false));
            data.terminator = Terminator {
                source_info,
                kind: TerminatorKind::Call {
                    func: Operand::function_handle(tcx, branch_helper, &[], span),
                    args: args
                        .into_iter()
                        .map(|node| Spanned { node, span })
                        .collect(),
                    destination: Place::from(destination),
                    target: Some(switch),
                    unwind: UnwindAction::Continue,
                    call_source: CallSource::Normal,
                    fn_span: span,
                },
            };
        } else if let TerminatorKind::SwitchInt { discr, .. } = &data.terminator.kind {
            let arms = crate::mir::match_arms(tcx, original, block);
            if !arms.is_empty() {
                let actual = discr.to_copy();
                let arm_helper = helper(
                    tcx,
                    "trace_match_arm",
                    &[
                        tcx.types.u64,
                        tcx.types.u64,
                        tcx.types.u64,
                        tcx.types.i32,
                        tcx.types.i32,
                    ],
                );
                // Observe every eligible arm before executing the original switch.
                // Build the call chain backwards, preserving the original arm order.
                for arm in arms.iter().rev() {
                    let target = body
                        .basic_blocks_mut()
                        .push(BasicBlockData::new(data.terminator, false));
                    data.terminator = Terminator {
                        source_info,
                        kind: TerminatorKind::Call {
                            func: Operand::function_handle(tcx, arm_helper, &[], span),
                            args: [
                                unsigned(tcx, function_id, span),
                                unsigned(tcx, arm.block as u64, span),
                                unsigned(tcx, arm.target as u64, span),
                                actual.clone(),
                                Operand::Constant(Box::new(ConstOperand {
                                    span,
                                    user_ty: None,
                                    const_: mir::Const::from_bits(
                                        tcx,
                                        u128::from(arm.value as u32),
                                        ty::TypingEnv::fully_monomorphized(),
                                        tcx.types.i32,
                                    ),
                                })),
                            ]
                            .map(|node| Spanned { node, span })
                            .into(),
                            destination: Place::from(destination),
                            target: Some(target),
                            unwind: UnwindAction::Continue,
                            call_source: CallSource::Normal,
                            fn_span: span,
                        },
                    };
                }
            }
        }
        let target = body.basic_blocks_mut().push(data);
        let argument = |value: u64| Spanned {
            node: Operand::Constant(Box::new(ConstOperand {
                span,
                user_ty: None,
                const_: mir::Const::from_bits(
                    tcx,
                    u128::from(value),
                    ty::TypingEnv::fully_monomorphized(),
                    tcx.types.u64,
                ),
            })),
            span,
        };
        let terminator = Terminator {
            source_info,
            kind: TerminatorKind::Call {
                func: Operand::function_handle(tcx, block_helper, &[], span),
                args: Box::new([argument(function_id), argument(block.as_usize() as u64)]),
                destination: Place::from(destination),
                target: Some(target),
                unwind: UnwindAction::Continue,
                call_source: CallSource::Normal,
                fn_span: span,
            },
        };
        body.basic_blocks_mut()[block] = BasicBlockData::new(terminator, false);
    }
    tcx.arena.alloc(body)
}

fn unsigned<'tcx>(tcx: TyCtxt<'tcx>, value: u64, span: rustc_span::Span) -> Operand<'tcx> {
    Operand::Constant(Box::new(ConstOperand {
        span,
        user_ty: None,
        const_: mir::Const::from_bits(
            tcx,
            u128::from(value),
            ty::TypingEnv::fully_monomorphized(),
            tcx.types.u64,
        ),
    }))
}

fn helper<'tcx>(tcx: TyCtxt<'tcx>, name: &str, inputs: &[Ty<'tcx>]) -> DefId {
    for id in tcx.hir_crate_items(()).free_items() {
        let def = id.owner_id.def_id.to_def_id();
        if tcx.def_path_str(def) != format!("rusty_monitor::{name}") {
            continue;
        }
        let sig = tcx.fn_sig(def).instantiate_identity().skip_binder();
        if crate::hir::function(tcx, tcx.hir_item(id)).is_ok()
            && sig.inputs() == inputs
            && sig.output().is_unit()
        {
            return def;
        }
        tcx.dcx().fatal(format!(
            "rusty_monitor::{name} has an incompatible signature"
        ));
    }
    tcx.dcx().fatal(format!(
        "RU_INSTRUMENT=1 requires the supplied runtime module rusty_monitor with {name}"
    ));
}
