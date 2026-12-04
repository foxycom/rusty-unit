//! Minimal opt-in block coverage instrumentation, not branch-distance tracing.

use std::sync::OnceLock;

use rustc_hir::{ItemKind, Node};
use rustc_interface::interface::Config;
use rustc_middle::mir::{
    self, BasicBlockData, CallSource, ConstOperand, LocalDecl, Operand, Place, Terminator,
    TerminatorKind, UnwindAction,
};
use rustc_middle::ty::{self, TyCtxt};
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
    if name.starts_with("rusty_monitor::") || name.starts_with("rusty_tests::") {
        return original;
    }
    let Node::Item(item) = tcx.hir_node_by_def_id(def) else {
        return original;
    };
    if !matches!(item.kind, ItemKind::Fn { .. }) || crate::hir::function(tcx, item).is_err() {
        return original;
    }
    let helper = helper(tcx);
    let mut body = original.clone();
    let span = body.span;
    let destination = body.local_decls.push(LocalDecl::new(tcx.types.unit, span));
    let function_id =
        rusty_unit_driver::mir_model::trace_id(tcx.crate_name(LOCAL_CRATE).as_str(), &name);
    let original_blocks: Vec<_> = body.basic_blocks.indices().collect();
    for block in original_blocks {
        // The first milestone measures normal-flow blocks, not unwinding cleanup.
        if body.basic_blocks[block].is_cleanup {
            continue;
        }
        let data = body.basic_blocks[block].clone();
        let source_info = data.terminator.source_info;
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
                func: Operand::function_handle(tcx, helper, &[], span),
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

fn helper(tcx: TyCtxt<'_>) -> DefId {
    for id in tcx.hir_crate_items(()).free_items() {
        let def = id.owner_id.def_id.to_def_id();
        if tcx.def_path_str(def) != "rusty_monitor::trace_block" {
            continue;
        }
        let sig = tcx.fn_sig(def).instantiate_identity().skip_binder();
        if crate::hir::function(tcx, tcx.hir_item(id)).is_ok()
            && sig.inputs() == [tcx.types.u64, tcx.types.u64]
            && sig.output().is_unit()
        {
            return def;
        }
        tcx.dcx()
            .fatal("rusty_monitor::trace_block must have signature fn(u64, u64)");
    }
    tcx.dcx().fatal("RU_INSTRUMENT=1 requires the supplied runtime module rusty_monitor with trace_block(u64, u64)");
}
