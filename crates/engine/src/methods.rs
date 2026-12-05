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
    let construct = find(
        ReceiverMode::Static,
        &|_, result| matches!(result, Output::Value(ValueType::Struct(name)) if name == owner),
    )?;
    let read = find(ReceiverMode::Shared, &|parameters, result| {
        parameters.is_empty() && matches!(result, Output::Value(ValueType::I32 | ValueType::Bool))
    })?;
    let update = find(ReceiverMode::Mutable, &|_, result| *result == Output::Unit)?;
    let mut chain = vec![construct, read.clone(), update, read];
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
    for (index, function) in chain.iter().enumerate() {
        let method = &methods[function];
        let mut arguments = Vec::new();
        for ty in &method.signature.parameters {
            let value = *inputs.next().ok_or("missing method input slot")?;
            let value = match ty {
                ValueType::I32 => Literal::I32(value),
                ValueType::Bool => Literal::Bool(value != 0),
                ValueType::Struct(_) => return Err("unsupported method input type".into()),
            };
            let id = ValueId(statements.len() as u32 + 1);
            statements.push(Statement::Literal { result: id, value });
            arguments.push(id);
        }
        statements.push(Statement::AssociatedCall {
            function: function.clone(),
            receiver: (method.receiver != ReceiverMode::Static).then_some(owner),
            arguments,
            result: (index == 0).then_some(owner),
        });
    }
    if inputs.next().is_some() {
        return Err("extra method input slots".into());
    }
    Ok(TestCase {
        schema_version: 3,
        statements,
    })
}
