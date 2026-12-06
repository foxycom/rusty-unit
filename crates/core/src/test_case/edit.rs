use std::borrow::Cow;
use std::collections::BTreeSet;

use super::{Statement, TestCase, ValueId};

impl TestCase {
    /// Keep a nonempty prefix and append a nonempty suffix of another valid
    /// parent. Neither fragment can split a scope or depend on omitted values.
    /// Revalidate the combined program against the callable catalogs before use.
    pub fn crossover_at(
        &self,
        prefix_end: usize,
        donor: &Self,
        suffix_start: usize,
        statement_limit: usize,
    ) -> Option<Self> {
        let prefix = self.statements.get(..prefix_end)?;
        let suffix = donor.statements.get(suffix_start..)?;
        if prefix.is_empty()
            || suffix.is_empty()
            || prefix.len().checked_add(suffix.len())? > statement_limit
            || !balanced_scopes(prefix)
            || !balanced_scopes(suffix)
        {
            return None;
        }
        let omitted: BTreeSet<_> = donor.statements[..suffix_start]
            .iter()
            .filter_map(Statement::result)
            .collect();
        if suffix.iter().any(|statement| statement.uses_any(&omitted)) {
            return None;
        }
        let prefix = Self {
            schema_version: self.schema_version,
            statements: prefix.to_vec(),
        };
        let suffix = Self {
            schema_version: donor.schema_version,
            statements: suffix.to_vec(),
        };
        prefix.insert_independent(prefix_end, &suffix, statement_limit)
    }

    /// Insert a self-contained fragment with fresh value IDs. The caller must
    /// still validate the combined program.
    pub fn insert_independent(
        &self,
        index: usize,
        fragment: &Self,
        statement_limit: usize,
    ) -> Option<Self> {
        if index > self.statements.len()
            || self
                .statements
                .len()
                .checked_add(fragment.statements.len())?
                > statement_limit
        {
            return None;
        }
        let offset = match self.statements.iter().filter_map(Statement::result).max() {
            Some(id) => id.0.checked_add(1)?,
            None => 0,
        };
        let mut inserted = Vec::with_capacity(fragment.statements.len());
        for mut statement in fragment.statements.iter().cloned() {
            statement.offset_ids(offset)?;
            inserted.push(statement);
        }
        let mut statements = self.statements.clone();
        statements.splice(index..index, inserted);
        Some(Self {
            schema_version: self.schema_version.max(fragment.schema_version),
            statements,
        })
    }

    /// Delete one statement and transitively discard users of removed values.
    /// Scope markers are not independently removable. Revalidate before use.
    pub fn remove_with_dependents(&self, index: usize) -> Option<Self> {
        let target = self.statements.get(index)?;
        if matches!(target, Statement::BeginScope | Statement::EndScope) {
            return None;
        }
        let mut removed = BTreeSet::new();
        let mut statements = Vec::with_capacity(self.statements.len() - 1);
        for (position, statement) in self.statements.iter().enumerate() {
            if position == index || statement.uses_any(&removed) {
                removed.extend(statement.result());
            } else {
                statements.push(statement.clone());
            }
        }
        Some(Self {
            schema_version: self.schema_version,
            statements,
        })
    }
}

fn balanced_scopes(statements: &[Statement]) -> bool {
    let mut depth = 0usize;
    for statement in statements {
        match statement {
            Statement::BeginScope => depth += 1,
            Statement::EndScope if depth == 0 => return false,
            Statement::EndScope => depth -= 1,
            _ => {}
        }
    }
    depth == 0
}

impl Statement {
    /// The catalog/MIR path for a call, as opposed to a source-code expression.
    pub fn call_path(&self) -> Option<Cow<'_, str>> {
        match self {
            Self::Call { function, .. }
            | Self::AssertResult { function, .. }
            | Self::AssertText { function, .. }
            | Self::AssertU8 { function, .. }
            | Self::AssertEnum { function, .. }
            | Self::GenericCall { function, .. }
            | Self::AssociatedCall { function, .. } => Some(Cow::Borrowed(function)),
            Self::AssertTextRoundTrip { encode, .. } => Some(Cow::Borrowed(encode)),
            Self::AssertRepeatedMove { method, .. } => Some(Cow::Borrowed(method)),
            Self::AssertBoardSequence { put, .. } => Some(Cow::Borrowed(put)),
            Self::GenericAssociatedCall {
                owner, function, ..
            } => Some(Cow::Owned(owner.method_path(function))),
            _ => None,
        }
    }

    fn result(&self) -> Option<ValueId> {
        match self {
            Self::Literal { result, .. }
            | Self::StringLiteral { result, .. }
            | Self::EnumVariant { result, .. }
            | Self::Construct { result, .. }
            | Self::ConstructGeneric { result, .. }
            | Self::Borrow { result, .. } => Some(*result),
            Self::Call { result, .. }
            | Self::GenericCall { result, .. }
            | Self::AssociatedCall { result, .. }
            | Self::GenericAssociatedCall { result, .. } => *result,
            Self::BeginScope
            | Self::EndScope
            | Self::AssertResult { .. }
            | Self::AssertText { .. }
            | Self::AssertTextRoundTrip { .. }
            | Self::AssertRepeatedMove { .. }
            | Self::AssertBoardSequence { .. }
            | Self::AssertU8 { .. }
            | Self::AssertEnum { .. } => None,
        }
    }

    fn uses_any(&self, values: &BTreeSet<ValueId>) -> bool {
        match self {
            Self::Construct { fields, .. } | Self::ConstructGeneric { fields, .. } => {
                fields.iter().any(|field| values.contains(&field.value))
            }
            Self::AssociatedCall {
                receiver,
                arguments,
                ..
            }
            | Self::GenericAssociatedCall {
                receiver,
                arguments,
                ..
            } => {
                receiver.is_some_and(|id| values.contains(&id))
                    || arguments.iter().any(|id| values.contains(id))
            }
            Self::Call { arguments, .. }
            | Self::GenericCall { arguments, .. }
            | Self::AssertU8 { arguments, .. }
            | Self::AssertEnum { arguments, .. } => arguments.iter().any(|id| values.contains(id)),
            Self::Borrow { source, .. } => values.contains(source),
            Self::AssertResult { argument, .. }
            | Self::AssertText { argument, .. }
            | Self::AssertTextRoundTrip { argument, .. } => values.contains(argument),
            Self::BeginScope
            | Self::EndScope
            | Self::Literal { .. }
            | Self::EnumVariant { .. }
            | Self::AssertRepeatedMove { .. }
            | Self::AssertBoardSequence { .. }
            | Self::StringLiteral { .. } => false,
        }
    }

    fn offset_ids(&mut self, offset: u32) -> Option<()> {
        let shift = |id: &mut ValueId| {
            id.0 = id.0.checked_add(offset)?;
            Some(())
        };
        match self {
            Self::Literal { result, .. }
            | Self::StringLiteral { result, .. }
            | Self::EnumVariant { result, .. } => shift(result)?,
            Self::AssertResult { argument, .. }
            | Self::AssertText { argument, .. }
            | Self::AssertTextRoundTrip { argument, .. } => shift(argument)?,
            Self::AssertU8 { arguments, .. } | Self::AssertEnum { arguments, .. } => {
                for id in arguments {
                    shift(id)?;
                }
            }
            Self::Borrow { result, source, .. } => {
                shift(result)?;
                shift(source)?;
            }
            Self::Construct { result, fields, .. }
            | Self::ConstructGeneric { result, fields, .. } => {
                shift(result)?;
                for field in fields {
                    shift(&mut field.value)?;
                }
            }
            Self::Call {
                arguments, result, ..
            }
            | Self::GenericCall {
                arguments, result, ..
            }
            | Self::AssociatedCall {
                arguments, result, ..
            }
            | Self::GenericAssociatedCall {
                arguments, result, ..
            } => {
                for id in arguments.iter_mut().chain(result.iter_mut()) {
                    shift(id)?;
                }
                if let Self::AssociatedCall {
                    receiver: Some(id), ..
                }
                | Self::GenericAssociatedCall {
                    receiver: Some(id), ..
                } = self
                {
                    shift(id)?;
                }
            }
            Self::BeginScope
            | Self::EndScope
            | Self::AssertRepeatedMove { .. }
            | Self::AssertBoardSequence { .. } => {}
        }
        Some(())
    }
}
