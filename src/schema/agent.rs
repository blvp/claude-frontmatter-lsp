use super::{BodyVarDef, FieldDef, Schema};

pub const FIELDS: &[FieldDef] = &[];
pub const BODY_VARS: &[BodyVarDef] = &[];

pub const SCHEMA: Schema = Schema {
    name: "agent",
    fields: FIELDS,
    body_vars: BODY_VARS,
};
