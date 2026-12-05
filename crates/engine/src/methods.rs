use rusty_unit_core::associated::{MethodSignatures, ReceiverMode};
use rusty_unit_core::test_case::{Literal, Output, Statement, TestCase, ValueId, ValueType};

/// One small, stable plan per owner; do not enumerate arbitrary sequences yet.
pub fn plan(owner: &str, methods: &MethodSignatures) -> Option<Vec<String>> {
    let find = |receiver, accepts: &dyn Fn(&[ValueType], &Output) -> bool| {
        methods.iter().find_map(|(path, method)| {
            (method.owner == owner
                && method.receiver == receiver
                && accepts(&method.signature.parameters, &method.signature.output))
            .then(|| path.clone())
        })
    };
    let scalars = |parameters: &[ValueType]| {
        parameters
            .iter()
            .all(|ty| matches!(ty, ValueType::I32 | ValueType::Bool))
    };
    let construct = find(ReceiverMode::Static, &|parameters, result| {
        scalars(parameters)
            && matches!(result, Output::Value(ty) if ty.owned_struct_key().as_deref() == Some(owner))
    })?;
    let scalar_result =
        |result: &Output| matches!(result, Output::Value(ValueType::I32 | ValueType::Bool));
    let reference_read = find(ReceiverMode::Shared, &|parameters, result| {
        matches!(parameters, [ValueType::Reference { owner: name, mutable: false }] if name == owner)
            && scalar_result(result)
    });
    let reference_update = find(ReceiverMode::Mutable, &|parameters, result| {
        matches!(parameters, [ValueType::Reference { owner: name, .. }] if name == owner)
            && *result == Output::Unit
    });
    let uses_references = reference_read.is_some() || reference_update.is_some();
    let read = reference_read.or_else(|| {
        find(ReceiverMode::Shared, &|parameters, result| {
            parameters.is_empty() && scalar_result(result)
        })
    })?;
    let update = reference_update.or_else(|| {
        find(ReceiverMode::Mutable, &|parameters, result| {
            scalars(parameters) && *result == Output::Unit
        })
    })?;
    let mut chain = vec![construct.clone()];
    if uses_references {
        chain.extend([construct, read.clone()]);
    }
    chain.extend([read.clone(), update, read]);
    if let Some(finish) = find(ReceiverMode::Owned, &|parameters, _| parameters.is_empty()) {
        chain.push(finish);
    }
    Some(chain)
}

pub fn program(
    chain: &[String],
    arguments: &[i32],
    methods: &MethodSignatures,
) -> Result<TestCase, String> {
    let mut inputs = arguments.iter();
    let mut statements = Vec::new();
    let owner = ValueId(0);
    let donor = ValueId(1);
    let uses_references = chain
        .iter()
        .any(|name| reference_mode(methods, name).is_some());
    let reserved = if uses_references { 2 } else { 1 };
    let mut calls = chain.iter().enumerate().peekable();
    while let Some((index, function)) = calls.next() {
        let method = &methods[function];
        let receiver = (method.receiver != ReceiverMode::Static).then_some(owner);
        let result = match index {
            0 => Some(owner),
            1 if uses_references => Some(donor),
            _ => None,
        };
        let call = |arguments| {
            if let Some(owner) = &method.generic_owner {
                let name = function
                    .rsplit_once("::")
                    .map_or(function.as_str(), |(_, name)| name);
                Statement::GenericAssociatedCall {
                    owner: owner.clone(),
                    function: name.into(),
                    receiver,
                    arguments,
                    result,
                }
            } else {
                Statement::AssociatedCall {
                    function: function.clone(),
                    receiver,
                    arguments,
                    result,
                }
            }
        };
        if let Some(mutable) = reference_mode(methods, function) {
            statements.push(Statement::BeginScope);
            let loan = borrow(&mut statements, donor, mutable);
            let repeated = calls.peek().is_some_and(|(_, next)| *next == function);
            if repeated {
                // Keep the shared loan across both calls and use a shorter reborrow
                // in the nested scope for the second call.
                statements.push(call(vec![loan]));
                calls.next();
            }
            if repeated || mutable {
                statements.push(Statement::BeginScope);
                let reborrow = borrow(&mut statements, loan, mutable);
                statements.push(call(vec![reborrow]));
                statements.push(Statement::EndScope);
            } else {
                statements.push(call(vec![loan]));
            }
            statements.push(Statement::EndScope);
        } else {
            let mut arguments = Vec::new();
            for ty in &method.signature.parameters {
                let value = *inputs.next().ok_or("missing method input slot")?;
                let value = match ty {
                    ValueType::I32 => Literal::I32(value),
                    ValueType::Bool => Literal::Bool(value != 0),
                    _ => return Err("unsupported method input type".into()),
                };
                let id = ValueId(statements.len() as u32 + reserved);
                statements.push(Statement::Literal { result: id, value });
                arguments.push(id);
            }
            statements.push(call(arguments));
        }
    }
    if inputs.next().is_some() {
        return Err("extra method input slots".into());
    }
    Ok(TestCase {
        schema_version: if chain
            .iter()
            .any(|name| methods[name].generic_owner.is_some())
        {
            7
        } else if uses_references {
            4
        } else {
            3
        },
        statements,
    })
}

fn reference_mode(methods: &MethodSignatures, call: &str) -> Option<bool> {
    match methods[call].signature.parameters.as_slice() {
        [ValueType::Reference { mutable, .. }] => Some(*mutable),
        _ => None,
    }
}

fn borrow(statements: &mut Vec<Statement>, source: ValueId, mutable: bool) -> ValueId {
    let result = ValueId(statements.len() as u32 + 2);
    statements.push(Statement::Borrow {
        result,
        source,
        mutable,
    });
    result
}
