//! Conservative, cross-block provenance for boolean SwitchInt conditions.

use std::collections::HashMap;

use rustc_middle::mir::{
    BasicBlock, BasicBlockData, BinOp, Body, Local, Operand, Rvalue, StatementKind, TerminatorKind,
    UnOp,
};
use rustc_middle::ty::{self, TyCtxt};
use rusty_unit_core::distance::Operator;

#[derive(Clone)]
pub struct Comparison<'tcx> {
    /// Block whose statements contain the defining comparison.
    pub block: BasicBlock,
    pub statement: usize,
    pub operator: Operator,
    pub left: Operand<'tcx>,
    pub right: Operand<'tcx>,
    pub negated: bool,
}

impl Comparison<'_> {
    /// Provenance equality for merging across predecessor blocks. The defining
    /// statement position is block-local and must not participate.
    fn same_provenance(&self, other: &Self) -> bool {
        self.operator == other.operator
            && self.left == other.left
            && self.right == other.right
            && self.negated == other.negated
    }
}

pub struct Branch<'tcx> {
    pub block: BasicBlock,
    pub true_target: BasicBlock,
    pub false_target: BasicBlock,
    pub comparison: Option<Comparison<'tcx>>,
}

type Provenance<'tcx> = HashMap<Local, Comparison<'tcx>>;

pub fn collect<'tcx>(tcx: TyCtxt<'tcx>, body: &Body<'tcx>) -> Vec<Branch<'tcx>> {
    let definitions = merged_provenance(tcx, body);
    let mut branches = Vec::new();
    for (block, data) in body.basic_blocks.iter_enumerated() {
        if data.is_cleanup {
            continue;
        }
        let TerminatorKind::SwitchInt { discr, targets } = &data.terminator.kind else {
            continue;
        };
        if discr.ty(&body.local_decls, tcx) != tcx.types.bool {
            continue;
        }
        let true_target = targets.target_for_value(1);
        let false_target = targets.target_for_value(0);
        if true_target == false_target {
            continue;
        }
        let comparison =
            local(discr).and_then(|id| definitions[block.as_usize()].get(&id).cloned());
        branches.push(Branch {
            block,
            true_target,
            false_target,
            comparison,
        });
    }
    branches
}

/// Fixpoint over the normal-flow CFG: every block's exit provenance is the
/// statement walk of that block, seeded with the merged exit provenance of all
/// its predecessors. A local survives the merge only when every predecessor
/// agrees on its comparison; anything ambiguous is dropped, so the result is
/// never more specific than the statements prove.
fn merged_provenance<'tcx>(tcx: TyCtxt<'tcx>, body: &Body<'tcx>) -> Vec<Provenance<'tcx>> {
    let count = body.basic_blocks.len();
    let mut predecessors: Vec<Vec<BasicBlock>> = vec![Vec::new(); count];
    for (block, data) in body.basic_blocks.iter_enumerated() {
        if data.is_cleanup {
            continue;
        }
        for target in data.terminator.successors() {
            // Imaginary self-edges and cleanup flow carry no normal-flow values.
            if target == block || body.basic_blocks[target].is_cleanup {
                continue;
            }
            if !predecessors[target.as_usize()].contains(&block) {
                predecessors[target.as_usize()].push(block);
            }
        }
    }
    let mut exits: Vec<Provenance<'tcx>> = vec![HashMap::new(); count];
    for _ in 0..=count {
        let mut next: Vec<Provenance<'tcx>> = vec![HashMap::new(); count];
        let mut changed = false;
        for (block, data) in body.basic_blocks.iter_enumerated() {
            if data.is_cleanup {
                continue;
            }
            let mut definitions = match predecessors[block.as_usize()].as_slice() {
                [] => HashMap::new(),
                preds => {
                    // Keep only locals present with equal provenance in every
                    // predecessor exit; anything ambiguous is dropped.
                    let mut entry = HashMap::new();
                    for (id, provenance) in &exits[preds[0].as_usize()] {
                        if preds.iter().skip(1).all(|pred| {
                            exits[pred.as_usize()]
                                .get(id)
                                .is_some_and(|old| old.same_provenance(provenance))
                        }) {
                            entry.insert(*id, provenance.clone());
                        }
                    }
                    entry
                }
            };
            walk(tcx, body, block, data, &mut definitions);
            let stable = definitions.len() == exits[block.as_usize()].len()
                && definitions.iter().all(|(id, provenance)| {
                    exits[block.as_usize()]
                        .get(id)
                        .is_some_and(|old| old.same_provenance(provenance))
                });
            if !stable {
                changed = true;
            }
            next[block.as_usize()] = definitions;
        }
        exits = next;
        if !changed {
            return exits;
        }
    }
    // The merge did not stabilize within the bound; fall back to the strictly
    // intra-block result, which is always conservative.
    let mut exits: Vec<Provenance<'tcx>> = vec![HashMap::new(); count];
    for (block, data) in body.basic_blocks.iter_enumerated() {
        if data.is_cleanup {
            continue;
        }
        let mut definitions = HashMap::new();
        walk(tcx, body, block, data, &mut definitions);
        exits[block.as_usize()] = definitions;
    }
    exits
}

fn walk<'tcx>(
    tcx: TyCtxt<'tcx>,
    body: &Body<'tcx>,
    block: BasicBlock,
    data: &BasicBlockData<'tcx>,
    definitions: &mut Provenance<'tcx>,
) {
    for (statement, value) in data.statements.iter().enumerate() {
        match &value.kind {
            StatementKind::Assign(assignment) => {
                let (destination, rvalue) = &**assignment;
                if !destination.projection.is_empty() {
                    // An indirect write can invalidate a previously computed
                    // condition through an alias; abandon provenance.
                    definitions.clear();
                    continue;
                }
                let provenance = match rvalue {
                    Rvalue::BinaryOp(op, operands)
                        if plain_int(tcx, body, &operands.0)
                            && plain_int(tcx, body, &operands.1) =>
                    {
                        operator(*op).map(|operator| Comparison {
                            block,
                            statement,
                            operator,
                            left: operands.0.to_copy(),
                            right: operands.1.to_copy(),
                            negated: false,
                        })
                    }
                    Rvalue::Use(operand, _) => {
                        local(operand).and_then(|id| definitions.get(&id).cloned())
                    }
                    Rvalue::UnaryOp(UnOp::Not, operand) => local(operand)
                        .and_then(|id| definitions.get(&id).cloned())
                        .map(|mut comparison| {
                            comparison.negated = !comparison.negated;
                            comparison
                        }),
                    _ => None,
                };
                definitions.remove(&destination.local);
                if let Some(provenance) = provenance {
                    definitions.insert(destination.local, provenance);
                }
            }
            StatementKind::StorageDead(id) | StatementKind::StorageLive(id) => {
                definitions.remove(id);
            }
            _ => {
                definitions.clear();
            }
        }
    }
}

fn local(operand: &Operand<'_>) -> Option<Local> {
    match operand {
        Operand::Copy(place) | Operand::Move(place) if place.projection.is_empty() => {
            Some(place.local)
        }
        _ => None,
    }
}

/// Integer operand types that convert losslessly into the monitor's `i128`
/// operands. `u128` is excluded because its values can exceed `i128::MAX`.
fn plain_int<'tcx>(tcx: TyCtxt<'tcx>, body: &Body<'tcx>, operand: &Operand<'tcx>) -> bool {
    if !(local(operand).is_some() || matches!(operand, Operand::Constant(_))) {
        return false;
    }
    matches!(operand.ty(&body.local_decls, tcx).kind(), ty::Int(_))
        || matches!(
            operand.ty(&body.local_decls, tcx).kind(),
            ty::Uint(
                ty::UintTy::U8
                    | ty::UintTy::U16
                    | ty::UintTy::U32
                    | ty::UintTy::U64
                    | ty::UintTy::Usize
            )
        )
}

fn operator(op: BinOp) -> Option<Operator> {
    Some(match op {
        BinOp::Eq => Operator::Eq,
        BinOp::Ne => Operator::Ne,
        BinOp::Lt => Operator::Lt,
        BinOp::Le => Operator::Le,
        BinOp::Gt => Operator::Gt,
        BinOp::Ge => Operator::Ge,
        _ => return None,
    })
}
