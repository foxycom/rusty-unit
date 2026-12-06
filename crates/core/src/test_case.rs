//! Typed test-case IR. No source snippets are accepted.

use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use crate::associated::{MethodSignature, MethodSignatures, ReceiverMode};
use crate::generic::{GenericSignatures, GenericStructType, ScalarArgument};

mod edit;
mod ownership;
use ownership::{Access, Ownership};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ValueId(pub u32);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    I32,
    Bool,
    Str,
    UnitEnum(UnitEnum),
    Struct(String),
    GenericStruct(GenericStructType),
    Reference { owner: String, mutable: bool },
}

impl ValueType {
    pub fn owned_struct_key(&self) -> Option<Cow<'_, str>> {
        match self {
            Self::Struct(name) => Some(Cow::Borrowed(name)),
            Self::GenericStruct(ty) => Some(Cow::Owned(ty.rust_path())),
            _ => None,
        }
    }

    fn construction_version(&self) -> u32 {
        match self {
            Self::Struct(_) => 2,
            Self::GenericStruct(_) => 6,
            Self::UnitEnum(_) => 11,
            _ => 1,
        }
    }
}

/// Compiler-approved, fieldless variants in declaration order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitEnum {
    pub path: String,
    pub variants: Vec<String>,
}

/// Compatibility name for the initial scalar IR API. New code uses ValueType.
pub type ScalarType = ValueType;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    pub ty: ValueType,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructDefinition {
    pub fields: Vec<Field>,
}
pub type Structs = BTreeMap<String, StructDefinition>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldValue {
    pub name: String,
    pub value: ValueId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Literal {
    I32(i32),
    Bool(bool),
}
impl Literal {
    fn ty(self) -> ValueType {
        match self {
            Self::I32(_) => ValueType::I32,
            Self::Bool(_) => ValueType::Bool,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "type", rename_all = "snake_case")]
pub enum Output {
    Unit,
    Value(ValueType),
    /// A known callable whose return type is outside this first IR subset.
    /// It may be invoked, but the result cannot be bound or used as an argument.
    DiscardOnly,
    /// The compiler proved this is a standard Result, whose payload is opaque.
    ResultStatus,
    /// The compiler proved the success payload is the standard Duration.
    ResultDuration,
    /// The compiler proved the success payload is the standard Cow<str>.
    ResultCowStr,
    /// String-literal instantiation returning a standard Cow<str>.
    CowStr,
    /// A compiler-verified u8 result that may be discarded or asserted, not bound.
    CheckableU8,
    /// Same unit enum as the single by-value receiver; may be asserted, not bound.
    CheckableEnum,
    /// An infallible constructor used only by the repeated-move scenario.
    MoveConstructor {
        owner: String,
    },
    /// A checked mutable receiver with two usize coordinates and a local enum error.
    MoveMethod {
        owner: String,
        error: UnitEnum,
    },
    BoardRead {
        owner: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        player: Option<UnitEnum>,
    },
    BoardPlayer {
        owner: String,
        player: UnitEnum,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultExpectation {
    Ok,
    Err,
    Duration { seconds: u64, nanoseconds: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signature {
    pub parameters: Vec<ValueType>,
    pub output: Output,
}
pub type Signatures = BTreeMap<String, Signature>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepeatedMove {
    pub row: u8,
    pub column: u8,
    pub error_variant: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BoardStep {
    Put {
        row: u8,
        column: u8,
    },
    Read {
        row: u8,
        column: u8,
        occupied: bool,
    },
    CapturePlayer {
        bind: ValueId,
    },
    ReadPlayer {
        row: u8,
        column: u8,
        player: ValueId,
    },
    CheckPlayers {
        first: ValueId,
        second: ValueId,
        different: bool,
    },
    CheckTurn {
        player: ValueId,
    },
}

impl BoardStep {
    pub fn position(&self) -> Option<(u8, u8)> {
        match *self {
            Self::Put { row, column }
            | Self::Read { row, column, .. }
            | Self::ReadPlayer { row, column, .. } => Some((row, column)),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Statement {
    Literal {
        result: ValueId,
        value: Literal,
    },
    StringLiteral {
        result: ValueId,
        value: String,
    },
    EnumVariant {
        result: ValueId,
        ty: UnitEnum,
        variant: usize,
    },
    Construct {
        result: ValueId,
        name: String,
        fields: Vec<FieldValue>,
    },
    ConstructGeneric {
        result: ValueId,
        ty: GenericStructType,
        fields: Vec<FieldValue>,
    },
    Call {
        function: String,
        arguments: Vec<ValueId>,
        result: Option<ValueId>,
    },
    AssertResult {
        function: String,
        argument: ValueId,
        expected: ResultExpectation,
    },
    AssertText {
        function: String,
        argument: ValueId,
        expected: String,
    },
    AssertTextRoundTrip {
        encode: String,
        decode: String,
        argument: ValueId,
    },
    AssertRepeatedMove {
        constructor: String,
        method: String,
        check: RepeatedMove,
    },
    AssertBoardSequence {
        constructor: String,
        put: String,
        get: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next_player: Option<String>,
        steps: Vec<BoardStep>,
    },
    AssertU8 {
        function: String,
        arguments: Vec<ValueId>,
        expected: u8,
    },
    AssertEnum {
        function: String,
        arguments: Vec<ValueId>,
        expected: String,
    },
    AssociatedCall {
        function: String,
        receiver: Option<ValueId>,
        arguments: Vec<ValueId>,
        result: Option<ValueId>,
    },
    GenericAssociatedCall {
        owner: GenericStructType,
        function: String,
        receiver: Option<ValueId>,
        arguments: Vec<ValueId>,
        result: Option<ValueId>,
    },
    GenericCall {
        function: String,
        type_argument: ScalarArgument,
        arguments: Vec<ValueId>,
        result: Option<ValueId>,
    },
    BeginScope,
    EndScope,
    Borrow {
        result: ValueId,
        source: ValueId,
        mutable: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestCase {
    pub schema_version: u32,
    pub statements: Vec<Statement>,
}

#[derive(Clone, Copy)]
pub struct FactoryInput<'a> {
    pub parameter: usize,
    pub path: &'a str,
}

enum EnumAssertion<'a> {
    U8(u8),
    Variant(&'a str),
}

impl TestCase {
    pub fn from_board_sequence(
        constructor: &str,
        put: &str,
        get: &str,
        steps: Vec<BoardStep>,
        signatures: &Signatures,
    ) -> Result<Self, String> {
        Self::from_board_sequence_with_players(constructor, put, get, None, steps, signatures)
    }

    pub fn from_board_sequence_with_players(
        constructor: &str,
        put: &str,
        get: &str,
        next_player: Option<&str>,
        steps: Vec<BoardStep>,
        signatures: &Signatures,
    ) -> Result<Self, String> {
        let program = Self {
            schema_version: if next_player.is_some() { 17 } else { 16 },
            statements: vec![Statement::AssertBoardSequence {
                constructor: constructor.into(),
                put: put.into(),
                get: get.into(),
                next_player: next_player.map(str::to_owned),
                steps,
            }],
        };
        program.validate(signatures)?;
        Ok(program)
    }

    pub fn from_repeated_move(
        constructor: &str,
        method: &str,
        check: RepeatedMove,
        signatures: &Signatures,
    ) -> Result<Self, String> {
        let program = Self {
            schema_version: 15,
            statements: vec![Statement::AssertRepeatedMove {
                constructor: constructor.into(),
                method: method.into(),
                check,
            }],
        };
        program.validate(signatures)?;
        Ok(program)
    }

    pub fn from_string_input(
        function: &str,
        input: String,
        signatures: &Signatures,
    ) -> Result<Self, String> {
        Self::string_program(
            input,
            Statement::Call {
                function: function.into(),
                arguments: vec![ValueId(0)],
                result: None,
            },
            string_schema_version(function, signatures, 8),
            signatures,
        )
    }

    pub fn from_checked_string_input(
        function: &str,
        input: String,
        expected: ResultExpectation,
        signatures: &Signatures,
    ) -> Result<Self, String> {
        Self::string_program(
            input,
            Statement::AssertResult {
                function: function.into(),
                argument: ValueId(0),
                expected,
            },
            if matches!(expected, ResultExpectation::Duration { .. }) {
                10
            } else {
                string_schema_version(function, signatures, 9)
            },
            signatures,
        )
    }

    pub fn from_checked_text_input(
        function: &str,
        input: String,
        expected: String,
        signatures: &Signatures,
    ) -> Result<Self, String> {
        Self::string_program(
            input,
            Statement::AssertText {
                function: function.into(),
                argument: ValueId(0),
                expected,
            },
            13,
            signatures,
        )
    }

    pub fn from_text_round_trip(
        encode: &str,
        decode: &str,
        input: String,
        signatures: &Signatures,
    ) -> Result<Self, String> {
        Self::string_program(
            input,
            Statement::AssertTextRoundTrip {
                encode: encode.into(),
                decode: decode.into(),
                argument: ValueId(0),
            },
            14,
            signatures,
        )
    }

    fn string_program(
        input: String,
        call: Statement,
        schema_version: u32,
        signatures: &Signatures,
    ) -> Result<Self, String> {
        let program = Self {
            schema_version,
            statements: vec![
                Statement::StringLiteral {
                    result: ValueId(0),
                    value: input,
                },
                call,
            ],
        };
        program.validate_with_structs(signatures, &Structs::new())?;
        Ok(program)
    }

    /// Scalar slots follow parameter order, then field declaration order.
    pub fn from_inputs(
        function: &str,
        inputs: &[i32],
        signatures: &Signatures,
        structs: &Structs,
    ) -> Result<Self, String> {
        Self::input_program(function, inputs, signatures, structs, None)
    }

    pub fn from_checked_enum_method(
        function: &str,
        inputs: &[i32],
        expected: u8,
        signatures: &Signatures,
    ) -> Result<Self, String> {
        Self::input_program(
            function,
            inputs,
            signatures,
            &Structs::new(),
            Some(EnumAssertion::U8(expected)),
        )
    }

    pub fn from_checked_enum_transition(
        function: &str,
        inputs: &[i32],
        variant: &str,
        signatures: &Signatures,
    ) -> Result<Self, String> {
        Self::input_program(
            function,
            inputs,
            signatures,
            &Structs::new(),
            Some(EnumAssertion::Variant(variant)),
        )
    }

    fn input_program(
        function: &str,
        inputs: &[i32],
        signatures: &Signatures,
        structs: &Structs,
        expected: Option<EnumAssertion<'_>>,
    ) -> Result<Self, String> {
        let signature = signatures.get(function).ok_or("unknown function")?;
        let (mut statements, arguments) =
            Self::lower_inputs(&signature.parameters, inputs, structs, None)?;
        statements.push(match expected {
            Some(EnumAssertion::U8(expected)) => Statement::AssertU8 {
                function: function.into(),
                arguments,
                expected,
            },
            Some(EnumAssertion::Variant(expected)) => Statement::AssertEnum {
                function: function.into(),
                arguments,
                expected: expected.into(),
            },
            None => Statement::Call {
                function: function.into(),
                arguments,
                result: None,
            },
        });
        let schema_version = match signature.output {
            Output::CheckableU8 => 12,
            Output::CheckableEnum => 13,
            _ => signature
                .parameters
                .iter()
                .map(ValueType::construction_version)
                .max()
                .unwrap_or(1),
        };
        let program = Self {
            schema_version,
            statements,
        };
        program.validate_with_structs(signatures, structs)?;
        Ok(program)
    }

    /// Replace one struct argument's field slots with the scalar inputs of a
    /// static factory, then pass the bound result to the original callable.
    pub fn from_factory_inputs(
        function: &str,
        inputs: &[i32],
        signatures: &Signatures,
        structs: &Structs,
        methods: &MethodSignatures,
        factory: FactoryInput<'_>,
    ) -> Result<Self, String> {
        let signature = signatures.get(function).ok_or("unknown function")?;
        let method = methods.get(factory.path).ok_or("unknown factory")?;
        if !signature
            .parameters
            .get(factory.parameter)
            .is_some_and(|ty| method.constructs(ty))
        {
            return Err("factory does not construct the selected argument type".into());
        }
        let (mut statements, arguments) = Self::lower_inputs(
            &signature.parameters,
            inputs,
            structs,
            Some((factory, method)),
        )?;
        statements.push(Statement::Call {
            function: function.into(),
            arguments,
            result: None,
        });
        let mut schema_version = if method.generic_owner.is_some() { 7 } else { 3 };
        for ty in &signature.parameters {
            schema_version = schema_version.max(ty.construction_version());
        }
        let program = Self {
            schema_version,
            statements,
        };
        program.validate_with_methods(signatures, structs, methods)?;
        Ok(program)
    }

    pub fn from_generic_inputs(
        function: &str,
        inputs: &[i32],
        generics: &GenericSignatures,
    ) -> Result<Self, String> {
        let target = generics.get(function).ok_or("unknown generic function")?;
        let structs = Structs::new();
        let (mut statements, arguments) =
            Self::lower_inputs(&target.signature.parameters, inputs, &structs, None)?;
        statements.push(Statement::GenericCall {
            function: function.into(),
            type_argument: target.type_argument,
            arguments,
            result: None,
        });
        let program = Self {
            schema_version: 5,
            statements,
        };
        program.validate_with_catalogs(
            &Signatures::new(),
            &structs,
            &MethodSignatures::new(),
            generics,
        )?;
        Ok(program)
    }

    fn lower_inputs(
        parameters: &[ValueType],
        inputs: &[i32],
        structs: &Structs,
        factory: Option<(FactoryInput<'_>, &MethodSignature)>,
    ) -> Result<(Vec<Statement>, Vec<ValueId>), String> {
        if inputs.len() > 10000 {
            return Err("test case has too many inputs".into());
        }
        let mut statements = Vec::new();
        let mut arguments = Vec::new();
        let mut position = 0;
        fn emit(
            ty: &ValueType,
            inputs: &[i32],
            position: &mut usize,
            statements: &mut Vec<Statement>,
        ) -> Result<ValueId, String> {
            let input = *inputs
                .get(*position)
                .ok_or("not enough scalar input slots")?;
            *position += 1;
            let id = ValueId(statements.len() as u32);
            if let ValueType::UnitEnum(ty) = ty {
                let variant = usize::try_from(input).map_err(|_| "invalid enum input slot")?;
                statements.push(Statement::EnumVariant {
                    result: id,
                    ty: ty.clone(),
                    variant,
                });
                return Ok(id);
            }
            let value = match ty {
                ValueType::I32 => Literal::I32(input),
                ValueType::Bool => Literal::Bool(input != 0),
                ValueType::Str => return Err("string literals require a string input".into()),
                ValueType::Struct(_) | ValueType::GenericStruct(_) => {
                    return Err("nested struct generation is not supported yet".into());
                }
                ValueType::Reference { .. } => {
                    return Err("references require explicit borrow statements".into());
                }
                ValueType::UnitEnum(_) => unreachable!(),
            };
            statements.push(Statement::Literal { result: id, value });
            Ok(id)
        }
        for (index, parameter) in parameters.iter().enumerate() {
            if let Some((factory, method)) = factory.filter(|(seed, _)| seed.parameter == index) {
                let parameters = &method.signature.parameters;
                let mut factory_arguments = Vec::with_capacity(parameters.len());
                for ty in parameters {
                    factory_arguments.push(emit(ty, inputs, &mut position, &mut statements)?);
                }
                let result = ValueId(statements.len() as u32);
                statements.push(method.call(factory.path, None, factory_arguments, Some(result)));
                arguments.push(result);
            } else if let Some(name) = parameter.owned_struct_key() {
                let definition = structs.get(name.as_ref()).ok_or("unknown struct")?;
                let mut fields = Vec::new();
                for field in &definition.fields {
                    fields.push(FieldValue {
                        name: field.name.clone(),
                        value: emit(&field.ty, inputs, &mut position, &mut statements)?,
                    });
                }
                let result = ValueId(statements.len() as u32);
                statements.push(match parameter {
                    ValueType::GenericStruct(ty) => Statement::ConstructGeneric {
                        result,
                        ty: ty.clone(),
                        fields,
                    },
                    _ => Statement::Construct {
                        result,
                        name: name.into_owned(),
                        fields,
                    },
                });
                arguments.push(result);
            } else {
                arguments.push(emit(parameter, inputs, &mut position, &mut statements)?);
            }
        }
        if position != inputs.len() {
            return Err("too many scalar input slots".into());
        }
        Ok((statements, arguments))
    }

    pub fn i32_call(function: &str, arguments: &[i32]) -> Result<Self, String> {
        if arguments.len() > 10000 {
            return Err("test case has too many arguments".into());
        }
        let mut statements: Vec<_> = arguments
            .iter()
            .enumerate()
            .map(|(index, value)| Statement::Literal {
                result: ValueId(index as u32),
                value: Literal::I32(*value),
            })
            .collect();
        statements.push(Statement::Call {
            function: function.into(),
            arguments: (0..arguments.len())
                .map(|index| ValueId(index as u32))
                .collect(),
            result: None,
        });
        Ok(Self {
            schema_version: 1,
            statements,
        })
    }

    pub fn validate(&self, signatures: &Signatures) -> Result<(), String> {
        self.validate_with_structs(signatures, &Structs::new())
    }

    pub fn validate_with_structs(
        &self,
        signatures: &Signatures,
        structs: &Structs,
    ) -> Result<(), String> {
        self.validate_with_methods(signatures, structs, &MethodSignatures::new())
    }

    pub fn validate_with_methods(
        &self,
        signatures: &Signatures,
        structs: &Structs,
        methods: &MethodSignatures,
    ) -> Result<(), String> {
        self.validate_with_catalogs(signatures, structs, methods, &GenericSignatures::new())
    }

    pub fn validate_with_catalogs(
        &self,
        signatures: &Signatures,
        structs: &Structs,
        methods: &MethodSignatures,
        generics: &GenericSignatures,
    ) -> Result<(), String> {
        if !matches!(self.schema_version, 1..=17) {
            return Err("unsupported test-case schema version".into());
        }
        if self.statements.is_empty() || self.statements.len() > 10001 {
            return Err("test case must contain 1..10001 statements".into());
        }
        let mut ownership = Ownership::new();
        for (index, statement) in self.statements.iter().enumerate() {
            let define = match statement {
                Statement::Literal { result, value } => Some((*result, value.ty())),
                Statement::StringLiteral { result, .. } => {
                    if self.schema_version < 8 {
                        return Err(format!("statement {index}: string literals require IR v8"));
                    }
                    Some((*result, ValueType::Str))
                }
                Statement::EnumVariant {
                    result,
                    ty,
                    variant,
                } => {
                    let value_type = ValueType::UnitEnum(ty.clone());
                    let valid_variant = ty
                        .variants
                        .get(*variant)
                        .is_some_and(|name| !name.contains("::") && valid_path(name));
                    if self.schema_version < 11
                        || !valid_path(&ty.path)
                        || !valid_variant
                        || !signatures
                            .values()
                            .any(|signature| signature.parameters.contains(&value_type))
                    {
                        return Err(format!(
                            "statement {index}: invalid or unknown fieldless enum variant (requires IR v11)"
                        ));
                    }
                    Some((*result, value_type))
                }
                Statement::Construct {
                    result,
                    name,
                    fields,
                } => {
                    if self.schema_version < 2 || !valid_path(name) {
                        return Err(format!(
                            "statement {index}: struct construction requires IR v2 or newer and a valid type path"
                        ));
                    }
                    check_fields(&mut ownership, structs, name, fields, false, index)?;
                    Some((*result, ValueType::Struct(name.clone())))
                }
                Statement::ConstructGeneric { result, ty, fields } => {
                    if self.schema_version < 6 || !ty.valid_path() {
                        return Err(format!(
                            "statement {index}: generic struct construction requires IR v6 and a valid crate-root path"
                        ));
                    }
                    check_fields(
                        &mut ownership,
                        structs,
                        &ty.rust_path(),
                        fields,
                        true,
                        index,
                    )?;
                    Some((*result, ValueType::GenericStruct(ty.clone())))
                }
                Statement::Call {
                    function,
                    arguments,
                    result,
                } => {
                    if !valid_path(function) {
                        return Err(format!("statement {index}: invalid callable path"));
                    }
                    let signature = signatures
                        .get(function)
                        .ok_or_else(|| format!("statement {index}: unknown function {function}"))?;
                    self.check_arguments(&mut ownership, signature, arguments, structs, index)?;
                    self.call_result(signature, *result, structs, index)?
                }
                Statement::AssertResult {
                    function,
                    argument,
                    expected,
                } => {
                    if self.schema_version < 9 || !valid_path(function) {
                        return Err(format!(
                            "statement {index}: result assertions require IR v9 and a valid callable path"
                        ));
                    }
                    let signature = signatures
                        .get(function)
                        .filter(|signature| matches!(signature.output, Output::ResultStatus | Output::ResultDuration | Output::ResultCowStr) && signature.parameters == [ValueType::Str])
                        .ok_or_else(|| format!("statement {index}: {function} must accept a string and return a standard Result"))?;
                    if let ResultExpectation::Duration { nanoseconds, .. } = expected {
                        if self.schema_version < 10 || signature.output != Output::ResultDuration {
                            return Err(format!(
                                "statement {index}: duration assertions require IR v10 and Result<Duration, _>"
                            ));
                        }
                        if *nanoseconds >= 1_000_000_000 {
                            return Err(format!(
                                "statement {index}: duration nanoseconds must be less than 1000000000"
                            ));
                        }
                    }
                    self.check_arguments(&mut ownership, signature, &[*argument], structs, index)?;
                    None
                }
                Statement::AssertText {
                    function, argument, ..
                } => {
                    if self.schema_version < 13 || !valid_path(function) {
                        return Err(format!(
                            "statement {index}: text assertions require IR v13 and a valid callable path"
                        ));
                    }
                    let signature = signatures.get(function).filter(|signature| {
                        signature.output == Output::ResultCowStr && signature.parameters == [ValueType::Str]
                    }).ok_or_else(|| format!("statement {index}: {function} must accept a string and return Result<Cow<str>, _>"))?;
                    self.check_arguments(&mut ownership, signature, &[*argument], structs, index)?;
                    None
                }
                Statement::AssertBoardSequence {
                    constructor,
                    put,
                    get,
                    next_player,
                    steps,
                } => {
                    if self.schema_version < 16
                        || [constructor, put, get].iter().any(|path| !valid_path(path))
                    {
                        return Err(
                            "board sequences require IR v16 and valid callable paths".into()
                        );
                    }
                    let Some(Signature {
                        parameters,
                        output: Output::MoveConstructor { owner },
                    }) = signatures.get(constructor)
                    else {
                        return Err("unsupported board constructor".into());
                    };
                    let Some(Signature {
                        parameters: put_params,
                        output: Output::MoveMethod { owner: writer, .. },
                    }) = signatures.get(put)
                    else {
                        return Err("unsupported board write method".into());
                    };
                    let Some(Signature {
                        parameters: get_params,
                        output:
                            Output::BoardRead {
                                owner: reader,
                                player: read_player,
                            },
                    }) = signatures.get(get)
                    else {
                        return Err("unsupported board read method".into());
                    };
                    if owner != writer
                        || owner != reader
                        || !parameters.is_empty()
                        || !put_params.is_empty()
                        || !get_params.is_empty()
                    {
                        return Err("board constructor and methods do not share an owner".into());
                    }
                    if let Some(next_player) = next_player {
                        if self.schema_version < 17 || !valid_path(next_player) {
                            return Err(
                                "board player bindings require IR v17 and a valid method path"
                                    .into(),
                            );
                        }
                        let Some(Signature {
                            parameters,
                            output:
                                Output::BoardPlayer {
                                    owner: player_owner,
                                    player,
                                },
                        }) = signatures.get(next_player)
                        else {
                            return Err("unsupported next-player method".into());
                        };
                        if owner != player_owner
                            || !parameters.is_empty()
                            || read_player.as_ref() != Some(player)
                        {
                            return Err("board read and next-player methods must use the same player enum and owner".into());
                        }
                    }
                    validate_board_steps(steps, next_player.is_some())?;
                    None
                }
                Statement::AssertRepeatedMove {
                    constructor,
                    method,
                    check,
                } => {
                    if self.schema_version < 15 || !valid_path(constructor) || !valid_path(method) {
                        return Err("repeated moves require IR v15 and valid callable paths".into());
                    }
                    let Some(Signature {
                        parameters,
                        output: Output::MoveConstructor { owner },
                    }) = signatures.get(constructor)
                    else {
                        return Err("unsupported repeated-move constructor".into());
                    };
                    let Some(Signature {
                        parameters: method_parameters,
                        output:
                            Output::MoveMethod {
                                owner: receiver,
                                error,
                            },
                    }) = signatures.get(method)
                    else {
                        return Err("unsupported repeated-move method".into());
                    };
                    if owner != receiver || !parameters.is_empty() || !method_parameters.is_empty()
                    {
                        return Err(
                            "repeated-move constructor and method do not share an owner".into()
                        );
                    }
                    if check.row > 2 || check.column > 2 {
                        return Err("repeated-move coordinates must be within 0..=2".into());
                    }
                    if !valid_path(&error.path)
                        || !valid_path(&check.error_variant)
                        || check.error_variant.contains("::")
                        || !error.variants.contains(&check.error_variant)
                    {
                        return Err(format!(
                            "unknown repeated-move error variant {}",
                            check.error_variant
                        ));
                    }
                    None
                }
                Statement::AssertTextRoundTrip {
                    encode,
                    decode,
                    argument,
                } => {
                    if self.schema_version < 14 || !valid_path(encode) || !valid_path(decode) {
                        return Err(format!(
                            "statement {index}: text round trips require IR v14 and valid paths"
                        ));
                    }
                    let encoder = signatures.get(encode).filter(|signature| {
                        signature.output == Output::CowStr && signature.parameters == [ValueType::Str]
                    }).ok_or_else(|| format!("statement {index}: {encode} must accept a string literal and return Cow<str>"))?;
                    if !signatures.get(decode).is_some_and(|signature| {
                        signature.output == Output::ResultCowStr
                            && signature.parameters == [ValueType::Str]
                    }) {
                        return Err(format!(
                            "statement {index}: {decode} must accept a string slice and return Result<Cow<str>, _>"
                        ));
                    }
                    self.check_arguments(&mut ownership, encoder, &[*argument], structs, index)?;
                    None
                }
                Statement::AssertU8 {
                    function,
                    arguments,
                    ..
                } => {
                    if self.schema_version < 12 || !valid_path(function) {
                        return Err(format!(
                            "statement {index}: u8 assertions require IR v12 and a valid callable path"
                        ));
                    }
                    let signature = signatures
                        .get(function)
                        .filter(|signature| signature.output == Output::CheckableU8)
                        .ok_or_else(|| {
                            format!(
                                "statement {index}: {function} must have a checked u8 result type"
                            )
                        })?;
                    self.check_arguments(&mut ownership, signature, arguments, structs, index)?;
                    None
                }
                Statement::AssertEnum {
                    function,
                    arguments,
                    expected,
                } => {
                    if self.schema_version < 13 || !valid_path(function) {
                        return Err(format!(
                            "statement {index}: enum assertions require IR v13 and a valid callable path"
                        ));
                    }
                    let signature = signatures.get(function).ok_or("unknown enum method")?;
                    let [ValueType::UnitEnum(ty)] = signature.parameters.as_slice() else {
                        return Err(format!(
                            "statement {index}: expected one unit-enum receiver"
                        ));
                    };
                    if signature.output != Output::CheckableEnum
                        || !valid_path(&ty.path)
                        || !valid_path(expected)
                        || expected.contains("::")
                        || !ty.variants.contains(expected)
                    {
                        return Err(format!(
                            "statement {index}: {function} cannot return enum variant {expected}"
                        ));
                    }
                    self.check_arguments(&mut ownership, signature, arguments, structs, index)?;
                    None
                }
                Statement::GenericCall {
                    function,
                    type_argument,
                    arguments,
                    result,
                } => {
                    if self.schema_version < 5 || !valid_path(function) || function.contains("::") {
                        return Err(format!(
                            "statement {index}: generic calls require IR v5 and a valid crate-root path"
                        ));
                    }
                    let target = generics.get(function).ok_or_else(|| {
                        format!("statement {index}: unknown generic function {function}")
                    })?;
                    if target.type_argument != *type_argument {
                        return Err(format!(
                            "statement {index}: type argument is not approved by the compiler catalog"
                        ));
                    }
                    let scalars = |ty: &ValueType| matches!(ty, ValueType::I32 | ValueType::Bool);
                    if !target.signature.parameters.iter().all(scalars)
                        || !matches!(
                            &target.signature.output,
                            Output::Unit | Output::Value(ValueType::I32 | ValueType::Bool)
                        )
                    {
                        return Err(format!("statement {index}: unsupported generic signature"));
                    }
                    self.check_arguments(
                        &mut ownership,
                        &target.signature,
                        arguments,
                        structs,
                        index,
                    )?;
                    self.call_result(&target.signature, *result, structs, index)?
                }
                Statement::AssociatedCall {
                    function,
                    receiver,
                    arguments,
                    result,
                }
                | Statement::GenericAssociatedCall {
                    function,
                    receiver,
                    arguments,
                    result,
                    ..
                } => {
                    let (path, concrete) = if let Statement::GenericAssociatedCall {
                        owner, ..
                    } = statement
                    {
                        if self.schema_version < 7
                            || !owner.valid_path()
                            || !valid_path(function)
                            || function.contains("::")
                        {
                            return Err(format!(
                                "statement {index}: generic associated calls require IR v7 and a valid owner and method name"
                            ));
                        }
                        (Cow::Owned(owner.method_path(function)), Some(owner))
                    } else {
                        if self.schema_version < 3 || !valid_path(function) {
                            return Err(format!(
                                "statement {index}: associated calls require IR v3 or newer and a valid callable path"
                            ));
                        }
                        (Cow::Borrowed(function.as_str()), None)
                    };
                    let method = methods.get(path.as_ref()).ok_or_else(|| {
                        format!("statement {index}: unknown associated function {path}")
                    })?;
                    if method.generic_owner.as_ref() != concrete
                        || path.rsplit_once("::").map(|(owner, _)| owner)
                            != Some(method.owner.as_str())
                        || !structs.contains_key(&method.owner)
                    {
                        return Err(format!("statement {index}: invalid callable owner"));
                    }
                    let owner = match concrete {
                        Some(ty) => ValueType::GenericStruct(ty.clone()),
                        None => ValueType::Struct(method.owner.clone()),
                    };
                    match (method.receiver, receiver) {
                        (ReceiverMode::Static, None) => {}
                        (ReceiverMode::Static, Some(_)) | (_, None) => {
                            return Err(format!("statement {index}: invalid receiver presence"));
                        }
                        (ReceiverMode::Owned, Some(id)) => {
                            ownership.take(*id, &owner, structs, index)?;
                        }
                        (mode, Some(id)) => {
                            let access = if mode == ReceiverMode::Mutable {
                                Access::Mutable
                            } else {
                                Access::Shared
                            };
                            ownership.check(*id, &owner, access, index)?;
                            if arguments.contains(id) {
                                return Err(format!(
                                    "statement {index}: borrowed receiver cannot also be passed by value"
                                ));
                            }
                        }
                    }
                    self.check_arguments(
                        &mut ownership,
                        &method.signature,
                        arguments,
                        structs,
                        index,
                    )?;
                    self.call_result(&method.signature, *result, structs, index)?
                }
                Statement::BeginScope | Statement::EndScope | Statement::Borrow { .. } => {
                    if self.schema_version < 4 {
                        return Err(format!(
                            "statement {index}: borrows and scopes require IR v4"
                        ));
                    }
                    match *statement {
                        Statement::BeginScope => ownership.begin_scope(),
                        Statement::EndScope => ownership.end_scope(index)?,
                        Statement::Borrow {
                            result,
                            source,
                            mutable,
                        } => {
                            ownership.borrow(result, source, mutable, structs, index)?;
                        }
                        _ => unreachable!(),
                    }
                    None
                }
            };
            if let Some((id, ty)) = define {
                ownership.define(id, ty, None, index)?;
            }
        }
        ownership.finish()
    }

    fn check_arguments(
        &self,
        ownership: &mut Ownership,
        signature: &Signature,
        arguments: &[ValueId],
        structs: &Structs,
        index: usize,
    ) -> Result<(), String> {
        if arguments.len() != signature.parameters.len() {
            return Err(format!("statement {index}: wrong argument count"));
        }
        let mut exclusive = BTreeSet::new();
        for (&argument, expected) in arguments.iter().zip(&signature.parameters) {
            if let ValueType::Reference { mutable, .. } = expected {
                if self.schema_version < 4 {
                    return Err(format!(
                        "statement {index}: reference arguments require IR v4"
                    ));
                }
                let access = if *mutable {
                    Access::Mutable
                } else {
                    Access::Shared
                };
                ownership.check(argument, expected, access, index)?;
                if *mutable && !exclusive.insert(argument) {
                    return Err(format!(
                        "statement {index}: duplicate mutable reference argument"
                    ));
                }
            } else {
                ownership.take(argument, expected, structs, index)?;
            }
        }
        Ok(())
    }

    fn call_result(
        &self,
        signature: &Signature,
        result: Option<ValueId>,
        structs: &Structs,
        index: usize,
    ) -> Result<Option<(ValueId, ValueType)>, String> {
        if signature.output == Output::CheckableU8 && self.schema_version < 12 {
            return Err(format!(
                "statement {index}: a checkable u8 result requires IR v12"
            ));
        }
        if matches!(
            signature.output,
            Output::MoveConstructor { .. }
                | Output::MoveMethod { .. }
                | Output::BoardRead { .. }
                | Output::BoardPlayer { .. }
        ) {
            return Err("repeated-move calls are only supported inside their scenario".into());
        }
        if signature.output == Output::CowStr && self.schema_version < 14 {
            return Err(format!("statement {index}: a Cow encoder requires IR v14"));
        }
        if matches!(
            signature.output,
            Output::CheckableEnum | Output::ResultCowStr
        ) && self.schema_version < 13
        {
            return Err(format!(
                "statement {index}: a checkable enum or text result requires IR v13"
            ));
        }
        if matches!(signature.output, Output::Value(ValueType::Reference { .. })) {
            return Err(format!(
                "statement {index}: reference returns are not supported"
            ));
        }
        let Some(id) = result else { return Ok(None) };
        let Output::Value(ty) = &signature.output else {
            return Err(format!("statement {index}: return value cannot be bound"));
        };
        if *ty == ValueType::Str {
            return Err(format!(
                "statement {index}: string return value cannot be bound"
            ));
        }
        if let Some(name) = ty.owned_struct_key() {
            if self.schema_version < ty.construction_version()
                || !structs.contains_key(name.as_ref())
            {
                return Err(format!(
                    "statement {index}: unknown or unsupported result struct"
                ));
            }
        }
        Ok(Some((id, ty.clone())))
    }

    /// Rendering is only possible after validating against analyzed signatures.
    pub fn render_rust(&self, signatures: &Signatures) -> Result<String, String> {
        self.render_with_structs(signatures, &Structs::new())
    }

    pub fn render_with_structs(
        &self,
        signatures: &Signatures,
        structs: &Structs,
    ) -> Result<String, String> {
        self.render_with_methods(signatures, structs, &MethodSignatures::new())
    }

    pub fn render_with_methods(
        &self,
        signatures: &Signatures,
        structs: &Structs,
        methods: &MethodSignatures,
    ) -> Result<String, String> {
        self.render_with_catalogs(signatures, structs, methods, &GenericSignatures::new())
    }

    pub fn render_with_catalogs(
        &self,
        signatures: &Signatures,
        structs: &Structs,
        methods: &MethodSignatures,
        generics: &GenericSignatures,
    ) -> Result<String, String> {
        self.validate_with_catalogs(signatures, structs, methods, generics)?;
        let references: BTreeSet<_> = self
            .statements
            .iter()
            .filter_map(|statement| {
                if let Statement::Borrow { result, .. } = statement {
                    Some(*result)
                } else {
                    None
                }
            })
            .collect();
        let mutable: BTreeSet<_> = self
            .statements
            .iter()
            .filter_map(|statement| match statement {
                Statement::AssociatedCall {
                    function, receiver, ..
                } if methods[function].receiver == ReceiverMode::Mutable => *receiver,
                Statement::GenericAssociatedCall {
                    owner,
                    function,
                    receiver,
                    ..
                } if methods[&owner.method_path(function)].receiver == ReceiverMode::Mutable => {
                    *receiver
                }
                Statement::Borrow {
                    source,
                    mutable: true,
                    ..
                } if !references.contains(source) => Some(*source),
                _ => None,
            })
            .collect();
        let binding = |id: ValueId| {
            let qualifier = if mutable.contains(&id) { "mut " } else { "" };
            format!("{qualifier}value_{}", id.0)
        };
        let mut text = String::new();
        for statement in &self.statements {
            match statement {
                Statement::Literal { result, value } => {
                    let (ty, expression) = match value {
                        Literal::I32(value) => ("i32", format!("{value}_i32")),
                        Literal::Bool(value) => ("bool", value.to_string()),
                    };
                    text.push_str(&format!("let value_{}: {ty} = {expression};\n", result.0));
                }
                Statement::StringLiteral { result, value } => {
                    text.push_str(&format!("let value_{}: &str = {value:?};\n", result.0));
                }
                Statement::EnumVariant {
                    result,
                    ty,
                    variant,
                } => {
                    text.push_str(&format!(
                        "let value_{} = crate::{}::{};\n",
                        result.0, ty.path, ty.variants[*variant]
                    ));
                }
                Statement::AssertResult {
                    function,
                    argument,
                    expected,
                } => {
                    let input = argument.0;
                    match expected {
                        ResultExpectation::Ok | ResultExpectation::Err => {
                            let variant = if *expected == ResultExpectation::Ok {
                                "Ok"
                            } else {
                                "Err"
                            };
                            text.push_str(&format!(
                                "assert!(matches!(crate::{function}(value_{input}), ::core::result::Result::{variant}(_)), \"{function}: expected {variant}\");\n"
                            ));
                        }
                        ResultExpectation::Duration {
                            seconds,
                            nanoseconds,
                        } => {
                            text.push_str(&format!(
                                "assert_eq!(crate::{function}(value_{input}).ok(), ::core::option::Option::Some(::core::time::Duration::new({seconds}_u64, {nanoseconds}_u32)), \"{function}: unexpected duration\");\n"
                            ));
                        }
                    }
                }
                Statement::AssertText {
                    function,
                    argument,
                    expected,
                } => {
                    text.push_str(&format!(
                        "assert_eq!(crate::{function}(value_{}).ok().as_deref(), ::core::option::Option::Some({expected:?}), \"{function}: unexpected text result\");\n",
                        argument.0
                    ));
                }
                Statement::AssertBoardSequence {
                    constructor,
                    put,
                    get,
                    next_player,
                    steps,
                } => {
                    text.push_str(&format!("{{\nlet mut game = crate::{constructor}().ok().expect(\"game constructor must succeed\");\n"));
                    for step in steps {
                        match step {
                            BoardStep::Put { row, column } => text.push_str(&format!(
                                "assert!(crate::{put}(&mut game, {row}_usize, {column}_usize).is_ok(), \"board move must succeed\");\n"
                            )),
                            BoardStep::Read { row, column, occupied } => text.push_str(&format!(
                                "assert_eq!(crate::{get}(&game, {row}_usize, {column}_usize).is_some(), {occupied}, \"unexpected board occupancy\");\n"
                            )),
                            BoardStep::CapturePlayer { bind } => text.push_str(&format!(
                                "let board_player_{} = crate::{}(&game);\n", bind.0, next_player.as_deref().unwrap()
                            )),
                            BoardStep::ReadPlayer { row, column, player } => text.push_str(&format!(
                                "assert!(crate::{get}(&game, {row}_usize, {column}_usize).is_some_and(|played| ::core::mem::discriminant(&played) == ::core::mem::discriminant(&board_player_{})), \"unexpected player on board\");\n", player.0
                            )),
                            BoardStep::CheckPlayers { first, second, different } => text.push_str(&format!(
                                "assert_eq!(::core::mem::discriminant(&board_player_{}) != ::core::mem::discriminant(&board_player_{}), {different}, \"unexpected player alternation\");\n", first.0, second.0
                            )),
                            BoardStep::CheckTurn { player } => text.push_str(&format!(
                                "assert!(::core::mem::discriminant(&crate::{}(&game)) == ::core::mem::discriminant(&board_player_{}), \"unexpected next player\");\n", next_player.as_deref().unwrap(), player.0
                            )),
                        }
                    }
                    text.push_str("}\n");
                }
                Statement::AssertRepeatedMove {
                    constructor,
                    method,
                    check,
                } => {
                    let Output::MoveMethod { error, .. } = &signatures[method].output else {
                        unreachable!("validated repeated move");
                    };
                    let RepeatedMove {
                        row,
                        column,
                        error_variant,
                    } = check;
                    text.push_str(&format!(
                        "{{\nlet mut game = crate::{constructor}().ok().expect(\"game constructor must succeed\");\nassert!(crate::{method}(&mut game, {row}_usize, {column}_usize).is_ok(), \"first move must succeed\");\nassert!(matches!(crate::{method}(&mut game, {row}_usize, {column}_usize), ::core::result::Result::Err(crate::{}::{error_variant})), \"second move must be rejected with {error_variant}\");\n}}\n",
                        error.path
                    ));
                }
                Statement::AssertTextRoundTrip {
                    encode,
                    decode,
                    argument,
                } => {
                    let input = argument.0;
                    text.push_str(&format!(
                        "assert_eq!(crate::{decode}(crate::{encode}(value_{input}).as_ref()).ok().as_deref(), ::core::option::Option::Some(value_{input}), \"{encode} -> {decode}: unexpected round-trip result\");\n"
                    ));
                }
                Statement::AssertU8 {
                    function,
                    arguments,
                    expected,
                } => {
                    let arguments = arguments
                        .iter()
                        .map(|id| format!("value_{}", id.0))
                        .collect::<Vec<_>>()
                        .join(", ");
                    text.push_str(&format!(
                        "assert_eq!(crate::{function}({arguments}), {expected}_u8, \"{function}: unexpected u8 result\");\n"
                    ));
                }
                Statement::AssertEnum {
                    function,
                    arguments,
                    expected,
                } => {
                    let [ValueType::UnitEnum(ty)] = signatures[function].parameters.as_slice()
                    else {
                        unreachable!("validated enum receiver");
                    };
                    text.push_str(&format!(
                        "assert!(matches!(crate::{function}(value_{}), crate::{}::{expected}), \"{function}: expected {expected}\");\n",
                        arguments[0].0, ty.path
                    ));
                }
                Statement::Call {
                    function,
                    arguments,
                    result,
                }
                | Statement::AssociatedCall {
                    function,
                    arguments,
                    result,
                    ..
                }
                | Statement::GenericAssociatedCall {
                    function,
                    arguments,
                    result,
                    ..
                }
                | Statement::GenericCall {
                    function,
                    arguments,
                    result,
                    ..
                } => {
                    let destination = result.map(binding).unwrap_or_else(|| "_".into());
                    let mut args = Vec::new();
                    let path = match statement {
                        Statement::GenericAssociatedCall { owner, .. } => {
                            Cow::Owned(owner.method_path(function))
                        }
                        _ => Cow::Borrowed(function.as_str()),
                    };
                    let (signature, type_argument) =
                        if let Statement::AssociatedCall { receiver, .. }
                        | Statement::GenericAssociatedCall { receiver, .. } = statement
                        {
                            let method = &methods[path.as_ref()];
                            if let Some(id) = receiver {
                                let prefix = match method.receiver {
                                    ReceiverMode::Owned => "",
                                    ReceiverMode::Shared => "&",
                                    ReceiverMode::Mutable => "&mut ",
                                    ReceiverMode::Static => unreachable!("validated receiver"),
                                };
                                args.push(format!("{prefix}value_{}", id.0));
                            }
                            (&method.signature, None)
                        } else if let Statement::GenericCall {
                            type_argument: ty, ..
                        } = statement
                        {
                            (&generics[function].signature, Some(*ty))
                        } else {
                            (&signatures[function], None)
                        };
                    args.extend(arguments.iter().zip(&signature.parameters).map(|(id, ty)| {
                        let prefix = if matches!(ty, ValueType::Reference { mutable: true, .. }) {
                            "&mut *"
                        } else {
                            ""
                        };
                        format!("{prefix}value_{}", id.0)
                    }));
                    let arguments = args.join(", ");
                    let type_argument = type_argument
                        .map(|ty| format!("::<{}>", ty.rust_name()))
                        .unwrap_or_default();
                    text.push_str(&format!(
                        "let {destination} = crate::{path}{type_argument}({arguments});\n"
                    ));
                }
                Statement::Construct { result, fields, .. }
                | Statement::ConstructGeneric { result, fields, .. } => {
                    let name = match statement {
                        Statement::Construct { name, .. } => Cow::Borrowed(name.as_str()),
                        Statement::ConstructGeneric { ty, .. } => Cow::Owned(ty.rust_path()),
                        _ => unreachable!(),
                    };
                    let fields = fields
                        .iter()
                        .map(|field| format!("{}: value_{}", field.name, field.value.0))
                        .collect::<Vec<_>>()
                        .join(", ");
                    text.push_str(&format!(
                        "let {} = crate::{name} {{ {fields} }};\n",
                        binding(*result)
                    ));
                }
                Statement::BeginScope => text.push_str("{\n"),
                Statement::EndScope => text.push_str("}\n"),
                Statement::Borrow {
                    result,
                    source,
                    mutable,
                } => {
                    let access = if *mutable { "&mut " } else { "&" };
                    let deref = if references.contains(source) { "*" } else { "" };
                    text.push_str(&format!(
                        "let value_{} = {access}{deref}value_{};\n",
                        result.0, source.0
                    ));
                }
            }
        }
        Ok(text)
    }
}

fn check_fields(
    ownership: &mut Ownership,
    structs: &Structs,
    name: &str,
    fields: &[FieldValue],
    scalar_only: bool,
    index: usize,
) -> Result<(), String> {
    let definition = structs
        .get(name)
        .ok_or_else(|| format!("statement {index}: unknown struct {name}"))?;
    if fields.len() != definition.fields.len() {
        return Err(format!("statement {index}: wrong field count"));
    }
    let mut names = BTreeSet::new();
    for field in fields {
        if field.name.contains("::") || !valid_path(&field.name) || !names.insert(&field.name) {
            return Err(format!("statement {index}: invalid or duplicate field"));
        }
        let expected = definition
            .fields
            .iter()
            .find(|f| f.name == field.name)
            .ok_or_else(|| format!("statement {index}: unknown field {}", field.name))?;
        if scalar_only && !matches!(expected.ty, ValueType::I32 | ValueType::Bool) {
            return Err(format!(
                "statement {index}: unsupported generic struct field type"
            ));
        }
        ownership.take(field.value, &expected.ty, structs, index)?;
    }
    Ok(())
}

fn validate_board_steps(steps: &[BoardStep], with_players: bool) -> Result<(), String> {
    let (min_steps, max_steps, moves) = if with_players { (4, 12, 2) } else { (2, 4, 1) };
    if !(min_steps..=max_steps).contains(&steps.len()) {
        return Err(format!(
            "board sequences require {min_steps}..={max_steps} steps"
        ));
    }
    let mut writes = BTreeSet::new();
    let mut players = BTreeSet::new();
    for step in steps {
        if step
            .position()
            .is_some_and(|(row, column)| row > 2 || column > 2)
        {
            return Err("board coordinates must be within 0..=2".into());
        }
        match *step {
            BoardStep::Put { row, column } => {
                if !writes.insert((row, column)) {
                    return Err("board sequence moves must use different positions".into());
                }
            }
            BoardStep::Read { .. } => {}
            BoardStep::CapturePlayer { bind } if with_players && players.insert(bind) => {}
            BoardStep::ReadPlayer { player, .. } | BoardStep::CheckTurn { player }
                if players.contains(&player) => {}
            BoardStep::CheckPlayers { first, second, .. }
                if players.contains(&first) && players.contains(&second) => {}
            _ => return Err("invalid or unbound board player value".into()),
        }
    }
    if writes.len() != moves {
        return Err(format!("board sequences require {moves} successful moves"));
    }
    Ok(())
}

#[cfg(test)]
mod board_validation_tests {
    use super::*;

    #[test]
    fn player_checks_require_an_earlier_binding_and_distinct_moves() {
        let player = ValueId(0);
        let read = BoardStep::ReadPlayer {
            row: 0,
            column: 0,
            player,
        };
        let capture = BoardStep::CapturePlayer { bind: player };
        let first = BoardStep::Put { row: 0, column: 0 };
        let second = BoardStep::Put { row: 0, column: 1 };
        let error = validate_board_steps(
            &[first.clone(), read.clone(), capture.clone(), second.clone()],
            true,
        )
        .unwrap_err();
        assert!(error.contains("unbound"));
        let error = validate_board_steps(
            &[capture.clone(), first.clone(), read.clone(), first.clone()],
            true,
        )
        .unwrap_err();
        assert!(error.contains("different positions"));
        assert!(validate_board_steps(&[capture, first, read, second], true).is_ok());
    }
}

fn string_schema_version(function: &str, signatures: &Signatures, minimum: u32) -> u32 {
    match signatures.get(function).map(|signature| &signature.output) {
        Some(Output::ResultDuration) => 10,
        Some(Output::ResultCowStr) => 13,
        Some(Output::CowStr) => 14,
        _ => minimum,
    }
}

/// Syntactic ASCII path check; visibility still requires analyzed compiler facts.
pub fn valid_path(path: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
        "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
        "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait",
        "true", "type", "unsafe", "use", "where", "while", "abstract", "become", "box", "do",
        "final", "gen", "macro", "override", "priv", "try", "typeof", "unsized", "virtual",
        "yield",
    ];
    path.split("::").all(|part| {
        let raw = part.starts_with("r#");
        let name = part.strip_prefix("r#").unwrap_or(part);
        if name.is_empty()
            || name == "_"
            || (!raw && KEYWORDS.contains(&name))
            || (raw && ["crate", "self", "super", "Self"].contains(&name))
        {
            return false;
        }
        name.chars().enumerate().all(|(index, c)| {
            c == '_' || c.is_ascii_alphabetic() || (index > 0 && c.is_ascii_digit())
        })
    })
}
