use std::collections::{BTreeMap, BTreeSet};

use super::{Structs, ValueId, ValueType};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Access {
    Shared,
    Mutable,
    Move,
}

struct Value {
    ty: ValueType,
    moved: bool,
    shared: usize,
    exclusive: bool,
    source: Option<ValueId>,
}

pub(super) struct Ownership {
    live: BTreeMap<ValueId, Value>,
    defined: BTreeSet<ValueId>,
    scopes: Vec<Vec<ValueId>>,
}

impl Ownership {
    pub(super) fn new() -> Self {
        Self {
            live: BTreeMap::new(),
            defined: BTreeSet::new(),
            scopes: vec![Vec::new()],
        }
    }

    pub(super) fn define(
        &mut self,
        id: ValueId,
        ty: ValueType,
        source: Option<ValueId>,
        index: usize,
    ) -> Result<(), String> {
        if !self.defined.insert(id) {
            return Err(format!("statement {index}: duplicate value {}", id.0));
        }
        self.scopes.last_mut().unwrap().push(id);
        self.live.insert(
            id,
            Value {
                ty,
                moved: false,
                shared: 0,
                exclusive: false,
                source,
            },
        );
        Ok(())
    }

    pub(super) fn begin_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    pub(super) fn end_scope(&mut self, index: usize) -> Result<(), String> {
        if self.scopes.len() == 1 {
            return Err(format!("statement {index}: no scope to end"));
        }
        // A loan can only refer to an earlier binding. Release children first.
        for id in self.scopes.pop().unwrap().into_iter().rev() {
            let value = self.live.remove(&id).unwrap();
            if let Some(source) = value.source {
                let source = self.live.get_mut(&source).unwrap();
                if matches!(value.ty, ValueType::Reference { mutable: true, .. }) {
                    source.exclusive = false;
                } else {
                    source.shared -= 1;
                }
            }
        }
        Ok(())
    }

    pub(super) fn finish(&self) -> Result<(), String> {
        if self.scopes.len() != 1 {
            return Err("unclosed borrow scope".into());
        }
        Ok(())
    }

    pub(super) fn borrow(
        &mut self,
        id: ValueId,
        source: ValueId,
        mutable: bool,
        structs: &Structs,
        index: usize,
    ) -> Result<(), String> {
        let access = if mutable {
            Access::Mutable
        } else {
            Access::Shared
        };
        let value = self.available(source, access, index)?;
        let owner = match &value.ty {
            ValueType::Struct(owner) => owner,
            ValueType::Reference {
                owner,
                mutable: source_mutable,
            } if !mutable || *source_mutable => owner,
            _ => {
                return Err(format!(
                    "statement {index}: unsupported borrow source or mode"
                ));
            }
        };
        if !structs.contains_key(owner) {
            return Err(format!("statement {index}: unknown struct type"));
        }
        let ty = ValueType::Reference {
            owner: owner.clone(),
            mutable,
        };
        self.define(id, ty, Some(source), index)?;
        let source = self.live.get_mut(&source).unwrap();
        if mutable {
            source.exclusive = true;
        } else {
            source.shared += 1;
        }
        Ok(())
    }

    pub(super) fn check(
        &self,
        id: ValueId,
        expected: &ValueType,
        access: Access,
        index: usize,
    ) -> Result<(), String> {
        if &self.available(id, access, index)?.ty != expected {
            return Err(format!("statement {index}: argument type mismatch"));
        }
        Ok(())
    }

    pub(super) fn take(
        &mut self,
        id: ValueId,
        expected: &ValueType,
        structs: &Structs,
        index: usize,
    ) -> Result<(), String> {
        if matches!(expected, ValueType::Reference { .. }) {
            return Err(format!(
                "statement {index}: references are only supported as call arguments"
            ));
        }
        self.check(id, expected, Access::Move, index)?;
        let named_struct = expected.owned_struct_key();
        if named_struct
            .as_ref()
            .is_some_and(|name| !structs.contains_key(name.as_ref()))
        {
            return Err(format!("statement {index}: unknown struct type"));
        }
        // Do not assume that a named struct or enum implements Copy.
        if named_struct.is_some() || matches!(expected, ValueType::UnitEnum(_)) {
            self.live.get_mut(&id).unwrap().moved = true;
        }
        Ok(())
    }

    fn available(&self, id: ValueId, access: Access, index: usize) -> Result<&Value, String> {
        let value = self.live.get(&id).ok_or_else(|| {
            if self.defined.contains(&id) {
                format!("statement {index}: value {} is out of scope", id.0)
            } else {
                format!("statement {index}: undefined value {}", id.0)
            }
        })?;
        if value.moved {
            return Err(format!(
                "statement {index}: use after move of value {}",
                id.0
            ));
        }
        if value.exclusive || (value.shared != 0 && access != Access::Shared) {
            return Err(format!(
                "statement {index}: conflicting borrow of value {}",
                id.0
            ));
        }
        Ok(value)
    }
}
