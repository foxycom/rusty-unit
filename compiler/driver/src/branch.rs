//! Conservative, intra-block provenance for boolean SwitchInt conditions.

use std::collections::HashMap;

use rustc_middle::mir::{
    BasicBlock, BinOp, Body, Local, Operand, Rvalue, StatementKind, TerminatorKind, UnOp,
};
use rustc_middle::ty::TyCtxt;
use rusty_unit_driver::distance::Operator;

#[derive(Clone)]
pub struct Comparison<'tcx> {
    pub statement: usize,
    pub operator: Operator,
    pub left: Operand<'tcx>,
    pub right: Operand<'tcx>,
    pub negated: bool,
}

pub struct Branch<'tcx> {
    pub block: BasicBlock,
    pub true_target: BasicBlock,
    pub false_target: BasicBlock,
    pub comparison: Option<Comparison<'tcx>>,
}

pub fn collect<'tcx>(tcx: TyCtxt<'tcx>, body: &Body<'tcx>) -> Vec<Branch<'tcx>> {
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
        let mut definitions: HashMap<Local, Comparison<'tcx>> = HashMap::new();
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
                            if plain_i32(tcx, body, &operands.0)
                                && plain_i32(tcx, body, &operands.1) =>
                        {
                            operator(*op).map(|operator| Comparison {
                                statement,
                                operator,
                                left: operands.0.to_copy(),
                                right: operands.1.to_copy(),
                                negated: false,
                            })
                        }
                        Rvalue::Use(operand, _) => {
                            local(operand).and_then(|id| definitions.get(&id)).cloned()
                        }
                        Rvalue::UnaryOp(UnOp::Not, operand) => local(operand)
                            .and_then(|id| definitions.get(&id))
                            .cloned()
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
        let comparison = local(discr).and_then(|id| definitions.remove(&id));
        branches.push(Branch {
            block,
            true_target,
            false_target,
            comparison,
        });
    }
    branches
}

fn local(operand: &Operand<'_>) -> Option<Local> {
    match operand {
        Operand::Copy(place) | Operand::Move(place) if place.projection.is_empty() => {
            Some(place.local)
        }
        _ => None,
    }
}

fn plain_i32<'tcx>(tcx: TyCtxt<'tcx>, body: &Body<'tcx>, operand: &Operand<'tcx>) -> bool {
    operand.ty(&body.local_decls, tcx) == tcx.types.i32
        && (local(operand).is_some() || matches!(operand, Operand::Constant(_)))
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
