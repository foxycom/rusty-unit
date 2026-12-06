use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use rustc_middle::mir::{BasicBlock, Body, Operand, TerminatorKind, UnwindAction};
use rustc_middle::ty::TyCtxt;
use rustc_span::Pos;
use rustc_span::def_id::LOCAL_CRATE;

use rusty_unit_core::graph::control_dependence;
use rusty_unit_core::mir_model::{self as model, Block, Edge, EdgeKind, MatchArm, SourceLocation};

use crate::hir::StringReturn;

pub struct Options {
    pub output: PathBuf,
    pub crate_name: String,
    comparison_constants: bool,
}

impl Options {
    pub fn from_env() -> Result<Option<Self>, String> {
        let Some(output) = crate::output::optional_path("RU_MIR_OUTPUT")? else {
            return Ok(None);
        };
        Ok(Some(Self {
            output,
            crate_name: crate::output::crate_name()?,
            comparison_constants: std::env::var("RU_MIR_COMPARISON_CONSTANTS").as_deref()
                == Ok("1"),
        }))
    }

    pub fn write(&self, tcx: TyCtxt<'_>) -> Result<(), String> {
        let mut functions = Vec::new();
        let mut ids = BTreeSet::new();
        let mut comparison_constants = BTreeMap::new();
        let mut string_targets = BTreeSet::new();
        let mut result_string_targets = BTreeSet::new();
        let mut duration_result_string_targets = BTreeSet::new();
        let mut cow_str_result_string_targets = BTreeSet::new();
        let mut cow_str_string_targets = BTreeSet::new();
        let mut enum_targets = BTreeMap::new();
        let mut enum_method_targets = BTreeMap::new();
        let mut repeated_move_targets = BTreeMap::new();
        let free = tcx.hir_crate_items(()).free_items().filter_map(|item_id| {
            let item = tcx.hir_item(item_id);
            if let Some((name, source, output)) = crate::hir::string_target(tcx, item) {
                string_targets.insert(name.clone());
                if matches!(
                    output,
                    StringReturn::Result
                        | StringReturn::DurationResult
                        | StringReturn::CowStrResult
                ) {
                    result_string_targets.insert(name.clone());
                }
                if matches!(output, StringReturn::DurationResult) {
                    duration_result_string_targets.insert(name.clone());
                }
                if matches!(output, StringReturn::CowStrResult) {
                    cow_str_result_string_targets.insert(name.clone());
                }
                if matches!(output, StringReturn::CowStr) {
                    cow_str_string_targets.insert(name.clone());
                }
                let global_id = name.replace("::", "__");
                return Some((item.owner_id.def_id, name, global_id, source));
            }
            if let Some((name, source, signature)) = crate::hir::enum_target(tcx, item) {
                let global_id = name.replace("::", "__");
                enum_targets.insert(name.clone(), signature);
                return Some((item.owner_id.def_id, name, global_id, source));
            }
            let function = crate::hir::function(tcx, item).ok()?;
            Some((
                item.owner_id.def_id,
                function.name,
                function.global_id,
                function.src_file_path,
            ))
        });
        let enum_methods = tcx.hir_crate_items(()).impl_items().filter_map(|item_id| {
            let item = tcx.hir_impl_item(item_id);
            let (name, source, signature) = crate::hir::enum_method_target(tcx, item)?;
            let global_id = name.replace("::", "__");
            enum_method_targets.insert(name.clone(), signature);
            Some((item.owner_id.def_id, name, global_id, source))
        });
        let repeated_moves = tcx.hir_crate_items(()).impl_items().filter_map(|item_id| {
            let item = tcx.hir_impl_item(item_id);
            let (name, source, signature) = crate::hir::repeated_move_target(tcx, item)?;
            let global_id = name.replace("::", "__");
            repeated_move_targets.insert(name.clone(), signature);
            Some((item.owner_id.def_id, name, global_id, source))
        });
        let associated = crate::associated::collect(tcx, false)
            .into_iter()
            .map(|(id, method)| {
                let global_id = method.path.replace("::", "__");
                (id, method.path, global_id, method.src_file_path)
            });
        let generic = crate::generic::collect(tcx, false)
            .into_iter()
            .map(|(id, target)| (id, target.path.clone(), target.path, target.src_file_path));
        let struct_consumers = crate::generic_struct::collect(tcx, false)
            .into_iter()
            .map(|(id, target)| (id, target.path.clone(), target.path, target.src_file_path));
        for (def_id, name, global_id, src_file_path) in free
            .chain(enum_methods)
            .chain(repeated_moves)
            .chain(associated)
            .chain(generic)
            .chain(struct_consumers)
        {
            let body = tcx.optimized_mir(def_id);
            let mut edges = Vec::new();
            let mut blocks = Vec::new();
            for (block, data) in body.basic_blocks.iter_enumerated() {
                let terminator = &data.terminator;
                let span = terminator.source_info.span.source_callsite();
                let source = crate::hir::source_path(tcx, span).ok().map(|file| {
                    let location = tcx.sess.source_map().lookup_char_pos(span.lo());
                    SourceLocation {
                        file,
                        line: location.line,
                        column: location.col.to_usize() + 1,
                    }
                });
                blocks.push(Block {
                    id: block.as_usize(),
                    is_cleanup: data.is_cleanup,
                    statements: data
                        .statements
                        .iter()
                        .map(|statement| format!("{:?}", statement.kind))
                        .collect(),
                    terminator_kind: terminator.kind.name().into(),
                    terminator: format!("{:?}", terminator.kind),
                    source,
                });
                edges.extend(block_edges(body, block));
            }
            let mut successors = vec![Vec::new(); blocks.len()];
            for edge in &edges {
                if edge.kind == EdgeKind::Normal && !blocks[edge.to].is_cleanup {
                    successors[edge.from].push(edge.to);
                }
            }
            for next in &mut successors {
                next.sort_unstable();
                next.dedup();
            }
            let trace_id = model::trace_id(&self.crate_name, &name);
            if !ids.insert(trace_id) {
                return Err("trace ID collision".into());
            }
            let branches = crate::branch::collect(tcx, body);
            if self.comparison_constants {
                let values: BTreeSet<_> = branches
                    .iter()
                    .filter_map(|branch| branch.comparison.as_ref())
                    .flat_map(|comparison| [&comparison.left, &comparison.right])
                    .filter_map(|operand| {
                        let Operand::Constant(constant) = operand else {
                            return None;
                        };
                        if constant.const_.ty() != tcx.types.i32 {
                            return None;
                        }
                        constant
                            .const_
                            .try_to_scalar_int()
                            .map(|value| value.to_i32())
                    })
                    .collect();
                if !values.is_empty() {
                    comparison_constants.insert(name.clone(), values.into_iter().collect());
                }
            }
            functions.push(model::Function {
                match_arms: body
                    .basic_blocks
                    .indices()
                    .flat_map(|block| match_arms(tcx, body, block))
                    .collect(),
                branches: branches
                    .into_iter()
                    .map(|branch| model::Branch {
                        block: branch.block.as_usize(),
                        true_target: branch.true_target.as_usize(),
                        false_target: branch.false_target.as_usize(),
                        strategy: if branch.comparison.is_some() {
                            "int_comparison"
                        } else {
                            "boolean_fallback"
                        }
                        .into(),
                        operator: branch
                            .comparison
                            .as_ref()
                            .map(|comparison| comparison.operator.name().into()),
                        negated: branch
                            .comparison
                            .as_ref()
                            .is_some_and(|comparison| comparison.negated),
                    })
                    .collect(),
                name,
                global_id,
                trace_id,
                src_file_path,
                entry: 0,
                blocks,
                edges,
                control_dependence: control_dependence(&successors, 0),
            });
        }
        functions.sort_by(|left, right| left.name.cmp(&right.name));
        let analysis = model::Analysis {
            schema_version: if self.comparison_constants { 2 } else { 1 },
            name: tcx.crate_name(LOCAL_CRATE).to_string(),
            compiler: env!("RUSTY_UNIT_RUSTC_VERSION").into(),
            mir_stage: "optimized_mir".into(),
            functions,
            comparison_constants,
            string_targets,
            result_string_targets,
            duration_result_string_targets,
            cow_str_result_string_targets,
            cow_str_string_targets,
            enum_targets,
            enum_method_targets,
            repeated_move_targets,
        };
        crate::output::write(
            &self.output,
            serde_json::to_vec_pretty(&analysis).map_err(|error| error.to_string())?,
        )
    }
}

/// Use the same original MIR identities and subset for analysis and instrumentation.
pub(crate) fn match_arms<'tcx>(
    tcx: TyCtxt<'tcx>,
    body: &Body<'tcx>,
    block: BasicBlock,
) -> Vec<MatchArm> {
    let data = &body.basic_blocks[block];
    let TerminatorKind::SwitchInt { discr, targets } = &data.terminator.kind else {
        return Vec::new();
    };
    if data.is_cleanup || discr.ty(&body.local_decls, tcx) != tcx.types.i32 {
        return Vec::new();
    }

    let mut target_counts = BTreeMap::new();
    for (_, target) in targets.iter() {
        *target_counts.entry(target).or_insert(0_usize) += 1;
    }
    targets
        .iter()
        .filter(|&(_, target)| {
            target != targets.otherwise()
                && target_counts[&target] == 1
                && !body.basic_blocks[target].is_cleanup
        })
        .map(|(bits, target)| MatchArm {
            block: block.as_usize(),
            target: target.as_usize(),
            // SwitchInt stores the discriminant's bit pattern, not a signed value.
            value: bits as i32,
        })
        .collect()
}

fn block_edges(body: &Body<'_>, block: rustc_middle::mir::BasicBlock) -> Vec<Edge> {
    let terminator = &body.basic_blocks[block].terminator;
    let from = block.as_usize();
    if let TerminatorKind::SwitchInt { targets, .. } = &terminator.kind {
        let mut edges: Vec<_> = targets
            .iter()
            .map(|(value, target)| Edge {
                from,
                to: target.as_usize(),
                kind: EdgeKind::Normal,
                label: value.to_string(),
            })
            .collect();
        edges.push(Edge {
            from,
            to: targets.otherwise().as_usize(),
            kind: EdgeKind::Normal,
            label: "otherwise".into(),
        });
        return edges;
    }
    let cleanup = match terminator.unwind() {
        Some(UnwindAction::Cleanup(target)) => Some(*target),
        _ => None,
    };
    terminator.successors().map(|target| {
        let kind = if matches!(terminator.kind, TerminatorKind::FalseEdge { imaginary_target, .. } if imaginary_target == target) {
            EdgeKind::Imaginary
        } else if Some(target) == cleanup { EdgeKind::Unwind } else { EdgeKind::Normal };
        Edge { from, to: target.as_usize(), label: match kind {
            EdgeKind::Unwind => "unwind", EdgeKind::Imaginary => "imaginary", EdgeKind::Normal => "continue",
        }.into(), kind }
    }).collect()
}
