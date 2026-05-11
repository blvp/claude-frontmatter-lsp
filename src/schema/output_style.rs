use super::{body_vars, BodyVarDef, FieldDef, Required, Schema, ValueKind};

pub const FIELDS: &[FieldDef] = &[
    FieldDef {
        name: "name",
        required: Required::Yes,
        value_kind: ValueKind::Slug { max_len: 64 },
        description_md: "Output-style name. Lowercase letters, numbers, and hyphens only.",
        default: None,
    },
    FieldDef {
        name: "description",
        required: Required::Recommended,
        value_kind: ValueKind::String,
        description_md: "What the output style does and when to use it.",
        default: None,
    },
];

pub const BODY_VARS: &[BodyVarDef] = body_vars::BUILTIN;

pub const SCHEMA: Schema = Schema {
    name: "output-style",
    fields: FIELDS,
    body_vars: BODY_VARS,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_name_and_description() {
        assert_eq!(SCHEMA.field("name").unwrap().required, Required::Yes);
        assert_eq!(
            SCHEMA.field("description").unwrap().required,
            Required::Recommended
        );
    }
}
